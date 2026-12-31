//! Starting a session from the page: what a start needs, checked before anything is spawned, and
//! the start itself, from the session's name to its window, if it gets one, and its first seconds.

mod attach_watch;
pub(crate) mod command;
pub(crate) mod ending;
mod failure;
pub(crate) mod id;
mod pending_opening;
mod request;
mod watch;
mod window_failure;
mod window_outcome;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use board_core::config::{DEPLOY_HUB_DIRECTORY, StartSettings, WindowManager};
use board_core::start_location::StartLocation;
use board_desktop::placement::plain::PlainPlacement;
use board_desktop::placement::umbriel::UmbrielPlacement;
use board_desktop::placement::{
    FallbackReason, Opened, Opening, OutputFallback, Placed, Placement, PlacementError,
    SessionWatch, SpawnFailure, StartKind, Timings, WindowManagerFailure,
};
use board_desktop::terminal::{TerminalCommand, shell_quote};
use board_desktop::transient_unit::TransientUnits;
use board_desktop::user_manager::{UserEnvironment, UserManagerError, find_program_in};
use board_session_host::error_file;
use board_session_host::opening_mark::OpeningWord;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::{ClaimError, SessionName, SessionNaming, SocketDirectory};

use self::attach_watch::{ATTACH, AttachWatch, OPENING};
use self::command::launcher_words;
pub(crate) use self::failure::StartFailure;
use self::id::random_number;
use self::pending_opening::PendingOpening;
pub(crate) use self::request::{ResumedStartRequest, StartRequest, canonical_directory};
use self::watch::LauncherWatch;
pub(crate) use self::window_failure::WindowFailure;
pub(crate) use self::window_outcome::WindowOutcome;
use crate::starting::HostIdentity;
use crate::state::AppState;

const UMBRIEL_SOCKET: &str = "UMBRIEL_SOCKET";

/// What the user manager calls the unit of a session without a window.
const UNIT_DESCRIPTION: &str = "Agent board: session without a window";

const NO_SYSTEMD_RUN: &str = "systemd-run is not on the board server's PATH";

/// Why a start that the server watches failed when it was given up without a reason of its own.
pub(crate) const NOT_FINISHED: &str = "the board server did not finish the start";

/// What the start information tells the user about a screens-off start.
pub(crate) const START_NOTICE: &str = "the monitors are powered off, so the session's window will \
    get no workspace of its own; it will appear on the workspace a monitor shows when the \
    monitors come on";

/// The waits of a start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartTimings {
    /// The waits of the placement.
    pub placement: Timings,
    /// How long a session that came up is still watched for ending at once.
    pub settle: Duration,
    /// The waits for the session of a resumed start to register.
    pub registration: RegistrationWaits,
    /// How long a deploy hub has from its start to its declaration.
    pub hub_declaration: Duration,
}

impl Default for StartTimings {
    fn default() -> Self {
        Self {
            placement: Timings::default(),
            settle: Duration::from_secs(2),
            registration: RegistrationWaits::default(),
            hub_declaration: Duration::from_secs(180),
        }
    }
}

/// The waits for the session of a resumed start to register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistrationWaits {
    /// How long to wait between two questions to its session host.
    pub ask_every: Duration,
    /// How long it has when its session host has no identity by which to ask for it, and how long a
    /// session that has registered has to be live where no session host can be asked at all.
    pub unwatched: Duration,
}

impl Default for RegistrationWaits {
    fn default() -> Self {
        Self {
            ask_every: Duration::from_secs(2),
            unwatched: Duration::from_secs(120),
        }
    }
}

/// What a start needs, found before anything is spawned.
pub(crate) enum Prepared {
    WithWindow(WithWindow),
    WithoutWindow(WithoutWindow),
}

impl Prepared {
    fn launcher(&self) -> &Path {
        match self {
            Self::WithWindow(prepared) => &prepared.launcher,
            Self::WithoutWindow(prepared) => &prepared.launcher,
        }
    }

    const fn sockets(&self) -> &SocketDirectory {
        match self {
            Self::WithWindow(prepared) => &prepared.sockets,
            Self::WithoutWindow(prepared) => &prepared.sockets,
        }
    }
}

/// What a start in a terminal window needs.
pub(crate) struct WithWindow {
    window_manager: WindowManager,
    launcher: PathBuf,
    sockets: SocketDirectory,
    environment: UserEnvironment,
    terminal: TerminalCommand,
    placement: Box<dyn Placement>,
}

/// What a start without a window needs, which is nothing of a desktop.
pub(crate) struct WithoutWindow {
    launcher: PathBuf,
    sockets: SocketDirectory,
    units: TransientUnits,
}

impl WithWindow {
    /// The window-manager integration that opens the session's window.
    pub const fn window_manager(&self) -> WindowManager {
        self.window_manager
    }

    /// What a start made now would be, as the placement answers it. Only queries are sent.
    pub fn start_kind(&self) -> Result<StartKind, StartFailure> {
        self.placement
            .start_kind(&self.environment)
            .map_err(StartFailure::WindowManager)
    }

    /// Opens a terminal window that runs `words`, on the monitor that is set, and waits until
    /// `watch` finds what runs in it.
    fn open(
        &self,
        words: &[String],
        settings: &StartSettings,
        watch: &mut dyn SessionWatch,
    ) -> Result<Opened, PlacementError> {
        let opening = Opening {
            command: &self.terminal.line(words),
            session_output: settings.session_output.as_deref(),
            environment: &self.environment,
        };
        self.placement.open(&opening, watch)
    }
}

/// A session that was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Started {
    pub name: SessionName,
    /// Its window, `None` for a session that was started without one.
    pub window: Option<Opened>,
    /// The identity of its session host, `None` when that did not report its own process id or, for
    /// a start with an id, did not tell that.
    pub identity: Option<HostIdentity>,
}

impl Started {
    /// What the user is told of the session, which the board shows as `title`, when its window
    /// did not open where it should.
    pub fn warning(&self, title: &str) -> Option<String> {
        let window = self.window.as_ref()?;
        let fallback = window.fallback.as_ref().map(|fallback| {
            format!(
                "the session output {} is {}, so the window opened on {}",
                fallback.configured,
                state_of(fallback),
                used_output(fallback)
            )
        });
        let placed = match &window.placed {
            Placed::Elsewhere { output, workspace } => Some(left_elsewhere(
                &format!("the session {title} runs, but its window"),
                output,
                workspace,
            )),
            Placed::Waiting => Some(format!(
                "the session {title} runs, but the monitors are powered off, so its window has no \
                 workspace of its own; {ON_A_LIT_MONITOR}"
            )),
            Placed::OnNewWorkspace { .. } | Placed::Unplaced => None,
        };
        joined_if_any(fallback, placed)
    }

    /// What [`Self::warning`] tells, for the session's own page, where it needs no name.
    pub fn window_notice(&self) -> Option<String> {
        let window = self.window.as_ref()?;
        let fallback = window
            .fallback
            .as_ref()
            .map(|fallback| fallback_notice(ITS_WINDOW, fallback));
        let placed = match &window.placed {
            Placed::Elsewhere { output, workspace } => {
                Some(left_elsewhere(ITS_WINDOW, output, workspace))
            }
            Placed::Waiting => Some(format!(
                "{ITS_WINDOW} has no workspace of its own, because the monitors are powered off; \
                 {ON_A_LIT_MONITOR}"
            )),
            Placed::OnNewWorkspace { .. } | Placed::Unplaced => None,
        };
        joined_if_any(fallback, placed)
    }
}

/// What a session's own page calls the window the session was started in.
const ITS_WINDOW: &str = "This session's window";

/// Where a waiting window goes.
const ON_A_LIT_MONITOR: &str =
    "it will appear on the workspace a monitor shows when the monitors come on";

/// That `window` is not on the session output, and why.
fn fallback_notice(window: &str, fallback: &OutputFallback) -> String {
    format!(
        "{window} opened on {}, because the session output {} is {}",
        used_output(fallback),
        fallback.configured,
        state_of(fallback)
    )
}

/// That `window` got no workspace of its own on a lit monitor.
fn left_elsewhere(window: &str, output: &str, workspace: &str) -> String {
    format!(
        "{window} opened on workspace {workspace} of {output}, not on a new workspace; it was left \
         there"
    )
}

/// The output a window opened on instead of the session output, with its identity if it has one.
fn used_output(fallback: &OutputFallback) -> String {
    match &fallback.used_identity {
        Some(identity) => format!("{} ({identity})", fallback.used),
        None => fallback.used.clone(),
    }
}

/// What kept the session output from being used.
const fn state_of(fallback: &OutputFallback) -> &'static str {
    match fallback.reason {
        FallbackReason::NotConnected => "not connected",
        FallbackReason::PoweredOff => "powered off",
    }
}

fn joined_if_any(fallback: Option<String>, placed: Option<String>) -> Option<String> {
    match placed {
        Some(placed) => Some(joined(fallback, placed)),
        None => fallback,
    }
}

fn joined(fallback: Option<String>, placed: String) -> String {
    match fallback {
        Some(fallback) => format!("{fallback}; {placed}"),
        None => placed,
    }
}

/// Whether the session `request` asks for opens in a window: as the request says, and as the
/// setting says when it does not. This is the one place that decides it, for every start.
fn opens_window(request: &StartRequest, settings: &StartSettings) -> bool {
    request.window.unwrap_or(settings.open_window)
}

/// Checks what the start `request` asks for needs, with a window or without one. Nothing is started
/// or changed.
pub(crate) fn prepare(app: &AppState, request: &StartRequest) -> Result<Prepared, StartFailure> {
    let prepared = if opens_window(request, &app.config.start) {
        prepare_with_window(app).map(Prepared::WithWindow)
    } else {
        prepare_without_window(app).map(Prepared::WithoutWindow)
    }?;
    check_installed(app, request.location)?;
    Ok(prepared)
}

/// Where a session can be started on this machine, the one the page offers first at the front.
pub(crate) fn startable_locations(app: &AppState) -> &'static [SessionLocation] {
    if is_installed(app, SessionLocation::Cage) {
        &[SessionLocation::Cage, SessionLocation::Host]
    } else {
        &[SessionLocation::Host]
    }
}

/// Whether the program of `location` is there, where the server's `PATH` is the one that the
/// sessions it starts inherit from the user manager.
fn is_installed(app: &AppState, location: SessionLocation) -> bool {
    find_on_server_path(app, location.program()).is_some()
}

/// Refuses a location whose program the user installs separately and has not.
fn check_installed(app: &AppState, location: StartLocation) -> Result<(), StartFailure> {
    let cage = matches!(location, StartLocation::Cage(_));
    if cage && !is_installed(app, SessionLocation::Cage) {
        return Err(StartFailure::NoCageProgram);
    }
    Ok(())
}

/// Checks, in this order, that the server knows its launcher, that `systemd-run` can be found, and
/// that there is a control-socket directory. No desktop is needed or asked for. Nothing is started
/// or changed.
pub(crate) fn prepare_without_window(app: &AppState) -> Result<WithoutWindow, StartFailure> {
    let launcher = app.launcher.clone().ok_or(StartFailure::NoLauncher)?;
    let systemd_run = find_on_server_path(app, "systemd-run")
        .ok_or_else(|| StartFailure::Unit(NO_SYSTEMD_RUN.to_owned()))?;
    Ok(WithoutWindow {
        launcher,
        sockets: control_sockets(app)?,
        units: TransientUnits::new(systemd_run, app.start_timings.placement),
    })
}

/// What is missing for a deploy hub to be started, `None` when nothing is. A desktop is not asked
/// for, which takes a while: a start that needs one says so itself.
pub(crate) fn what_a_hub_misses(app: &AppState) -> Option<String> {
    let settings = &app.config.start.deploy_hub;
    let Some(directory) = &settings.directory else {
        return Some(format!("{DEPLOY_HUB_DIRECTORY} is not set"));
    };
    if let Err(unusable) = canonical_directory(directory) {
        return Some(unusable.to_string());
    }
    let missing = if settings.open_window {
        match &app.launcher {
            Some(_) => control_sockets(app).err(),
            None => Some(StartFailure::NoLauncher),
        }
    } else {
        prepare_without_window(app).err()
    };
    missing
        .or_else(|| check_installed(app, settings.location).err())
        .map(|failure| failure.to_string())
}

fn control_sockets(app: &AppState) -> Result<SocketDirectory, StartFailure> {
    app.config
        .control_sockets
        .clone()
        .map(SocketDirectory::new)
        .ok_or(StartFailure::NoControlSockets)
}

/// Checks, in this order, that the server knows its launcher, that the user manager can be asked
/// for its environment and has a desktop session, that the window-manager integration and the
/// terminal's program can be found, and that there is a control-socket directory. Nothing is
/// started or changed.
pub(crate) fn prepare_with_window(app: &AppState) -> Result<WithWindow, StartFailure> {
    let settings = &app.config.start;
    let timings = app.start_timings.placement;
    let launcher = app.launcher.clone().ok_or(StartFailure::NoLauncher)?;
    let systemctl = find_on_server_path(app, "systemctl")
        .ok_or_else(|| StartFailure::NoDesktop(UserManagerError::SystemctlMissing.to_string()))?;
    let environment = UserEnvironment::read(&systemctl, timings.request)
        .map_err(|error| StartFailure::NoDesktop(error.to_string()))?;
    if !environment.has_display() {
        return Err(StartFailure::NoDesktop(
            "the user manager's environment has neither WAYLAND_DISPLAY nor DISPLAY".to_owned(),
        ));
    }
    let (window_manager, placement) = placement(app, &environment)?;
    let terminal = TerminalCommand::new(settings.terminal.clone());
    let program = terminal.program().unwrap_or_default();
    if environment.find_program(program).is_none() {
        return Err(StartFailure::NoTerminal(program.to_owned()));
    }
    Ok(WithWindow {
        window_manager,
        launcher,
        sockets: control_sockets(app)?,
        environment,
        terminal,
        placement,
    })
}

/// The window-manager integration, the configured one or umbriel when the user manager's
/// environment has its socket and plain otherwise, with its placement.
fn placement(
    app: &AppState,
    environment: &UserEnvironment,
) -> Result<(WindowManager, Box<dyn Placement>), StartFailure> {
    let timings = app.start_timings.placement;
    let has_umbriel_socket = environment
        .get(UMBRIEL_SOCKET)
        .is_some_and(|value| !value.is_empty());
    let window_manager = app
        .config
        .start
        .window_manager
        .unwrap_or(if has_umbriel_socket {
            WindowManager::Umbriel
        } else {
            WindowManager::Plain
        });
    let placement: Box<dyn Placement> = match window_manager {
        WindowManager::Umbriel => {
            if !has_umbriel_socket {
                return Err(StartFailure::WindowManager(
                    WindowManagerFailure::Unreachable(format!(
                        "{UMBRIEL_SOCKET} is not set in the user manager's environment"
                    )),
                ));
            }
            let umbriel = environment.find_program("umbriel").ok_or_else(|| {
                StartFailure::WindowManager(WindowManagerFailure::Unreachable(
                    "umbriel is not on the desktop's PATH".to_owned(),
                ))
            })?;
            Box::new(UmbrielPlacement::new(umbriel, timings))
        }
        WindowManager::Plain => {
            let systemd_run = find_on_server_path(app, "systemd-run").ok_or_else(|| {
                StartFailure::Spawn(SpawnFailure::Program(NO_SYSTEMD_RUN.to_owned()))
            })?;
            Box::new(PlainPlacement::new(systemd_run, timings))
        }
    };
    Ok((window_manager, placement))
}

fn find_on_server_path(app: &AppState, program: &str) -> Option<PathBuf> {
    find_program_in(app.config.search_path.as_deref()?, program)
}

/// Starts the session `request` asks for, the way it was `prepared`: names it, starts the launcher,
/// and watches the session for its first seconds. A report the launcher left explains a failure
/// better than whatever started it can, so it wins.
///
/// `named` is told the name before the launcher is started, as the session may register under it
/// while this still watches.
pub(crate) fn run(
    app: &AppState,
    prepared: &Prepared,
    request: &StartRequest,
    named: impl FnOnce(&SessionName),
) -> Result<Started, StartFailure> {
    let settings = &app.config.start;
    let timings = app.start_timings;
    let sockets = prepared.sockets();
    let name = claim_name(sockets, Path::new(&request.directory))?;
    error_file::remove(sockets, &name)
        .map_err(|error| StartFailure::ControlSockets(error.to_string()))?;
    named(&name);
    let words = launcher_words(
        prepared.launcher(),
        &name,
        &request.directory,
        request.location,
        &request.given,
        matches!(prepared, Prepared::WithWindow(_)),
        settings,
    );
    let mut watch = LauncherWatch::new(sockets, &name, request.given.start_id());
    let window = open(prepared, &words, app, &mut watch)
        .map_err(|failure| watch.take_failure().unwrap_or(failure))?;
    settle(&watch, timings)?;
    let identity = watch.identity();
    Ok(Started {
        name,
        window,
        identity,
    })
}

/// Starts the launcher the way the start was prepared, which [`opens_window`] decided: in a
/// terminal window, which is returned, or in a unit of its own, whatever placement is configured.
fn open(
    prepared: &Prepared,
    words: &[String],
    app: &AppState,
    watch: &mut LauncherWatch<'_>,
) -> Result<Option<Opened>, StartFailure> {
    let appear = app.start_timings.placement.appear;
    match prepared {
        Prepared::WithWindow(prepared) => prepared
            .open(words, &app.config.start, watch)
            .map(Some)
            .map_err(|error| StartFailure::of_placement(error, appear)),
        Prepared::WithoutWindow(prepared) => {
            let quoted: Vec<String> = words.iter().map(|word| shell_quote(word)).collect();
            prepared
                .units
                .start_session(UNIT_DESCRIPTION, &quoted.join(" "), watch)
                .map(|()| None)
                .map_err(|error| StartFailure::of_unit(error, appear))
        }
    }
}

/// Opens a terminal window that attaches to the session `name`, which runs already, and returns once
/// it did, unless one that was opened so is still open. The setting that starts sessions without a
/// window plays no part.
pub(crate) fn open_window(
    app: &AppState,
    name: &SessionName,
) -> Result<WindowOutcome, WindowFailure> {
    let prepared = prepare_with_window(app)?;
    attach_unless_open(app, &prepared, name)
}

/// Opens no second window beside one that this board opened for the session, which is known by what
/// runs at this moment: nothing remembers the windows that were opened.
fn attach_unless_open(
    app: &AppState,
    prepared: &WithWindow,
    name: &SessionName,
) -> Result<WindowOutcome, WindowFailure> {
    if attach_watch::has_window(&prepared.launcher, &prepared.sockets, name) {
        return Ok(WindowOutcome::already_open());
    }
    attach_in_window(app, prepared, name)
}

/// Opens a window whose terminal can attach only until this returns a failure: a terminal that comes
/// up after that ends with nothing attached.
fn attach_in_window(
    app: &AppState,
    prepared: &WithWindow,
    name: &SessionName,
) -> Result<WindowOutcome, WindowFailure> {
    let word = OpeningWord::from(random_number().map_err(WindowFailure::Word)?);
    let words = [
        prepared.launcher.to_string_lossy().into_owned(),
        ATTACH.to_owned(),
        OPENING.to_owned(),
        word.to_string(),
        name.to_string(),
    ];
    let mut watch = AttachWatch::new(&prepared.launcher, name, word.to_string());
    let pending = PendingOpening::begin(&prepared.sockets, word).map_err(WindowFailure::Mark)?;
    match prepared.open(&words, &app.config.start, &mut watch) {
        Ok(opened) => {
            pending.succeeded();
            Ok(opened.into())
        }
        Err(error) => pending.failed(error, &watch, app.start_timings.placement.appear),
    }
}

/// The first name for `directory` that no session holds.
fn claim_name(sockets: &SocketDirectory, directory: &Path) -> Result<SessionName, StartFailure> {
    sockets
        .ensure()
        .map_err(|error| StartFailure::ControlSockets(error.to_string()))?;
    for name in SessionNaming::from_directory(directory).candidates() {
        match sockets.claim_without_waiting(&name) {
            // The launcher claims the name for itself; the claim only shows it is free now.
            Ok(_claim) => return Ok(name),
            Err(ClaimError::Taken(_)) => {}
            Err(error @ ClaimError::Io { .. }) => {
                return Err(StartFailure::ControlSockets(error.to_string()));
            }
        }
    }
    Err(StartFailure::NoName)
}

/// Watches the launcher's error file for the settle period, for a program that ended at once.
fn settle(watch: &LauncherWatch<'_>, timings: StartTimings) -> Result<(), StartFailure> {
    let deadline = Instant::now() + timings.settle;
    loop {
        if let Some(failure) = watch.reported() {
            return Err(failure);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        thread::sleep(timings.placement.poll.min(remaining));
    }
}
