//! Starting a session from the page: what a start needs, checked before anything is spawned, and
//! the start itself, from the session's name to its window and its first seconds.

pub(crate) mod command;
mod failure;
mod request;
mod watch;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use board_core::config::WindowManager;
use board_desktop::placement::plain::PlainPlacement;
use board_desktop::placement::umbriel::UmbrielPlacement;
use board_desktop::placement::{
    FallbackReason, Opened, Opening, OutputFallback, Placed, Placement, PlacementError,
    SpawnFailure, StartKind, Timings, WindowManagerFailure,
};
use board_desktop::terminal::TerminalCommand;
use board_desktop::user_manager::{UserEnvironment, UserManagerError, find_program_in};
use board_session_host::error_file;
use board_session_host::socket_dir::{ClaimError, SessionName, SessionNaming, SocketDirectory};

use self::command::launcher_words;
pub(crate) use self::failure::StartFailure;
pub(crate) use self::request::{ResumedStartRequest, StartRequest};
use self::watch::LauncherWatch;
use crate::starting::HostIdentity;
use crate::state::AppState;

const UMBRIEL_SOCKET: &str = "UMBRIEL_SOCKET";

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
}

impl Default for StartTimings {
    fn default() -> Self {
        Self {
            placement: Timings::default(),
            settle: Duration::from_secs(2),
            registration: RegistrationWaits::default(),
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
pub(crate) struct Prepared {
    window_manager: WindowManager,
    launcher: PathBuf,
    sockets: SocketDirectory,
    environment: UserEnvironment,
    terminal: TerminalCommand,
    placement: Box<dyn Placement>,
}

impl Prepared {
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
}

/// A session that was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Started {
    pub name: SessionName,
    pub placed: Placed,
    /// The session output that could not be used, and the output used instead.
    pub fallback: Option<OutputFallback>,
    /// The identity of its session host, `None` when that did not report its own process id or, for
    /// a resumed start, did not tell the id of the start.
    pub identity: Option<HostIdentity>,
}

impl Started {
    /// What the user is told of the session, which the board shows as `title`, when its window
    /// did not open where it should.
    pub fn warning(&self, title: &str) -> Option<String> {
        let fallback = self.fallback.as_ref().map(|fallback| {
            format!(
                "the session output {} is {}, so the window opened on {}",
                fallback.configured,
                state_of(fallback),
                used_output(fallback)
            )
        });
        let placed = match &self.placed {
            Placed::Elsewhere { output, workspace } => Some(format!(
                "the session {title} runs, but its window opened on workspace {workspace} of \
                 {output}, not on a new workspace; it was left there"
            )),
            Placed::Waiting => Some(format!(
                "the session {title} runs, but the monitors are powered off, so its window has no \
                 workspace of its own; it will appear on the workspace a monitor shows when the \
                 monitors come on"
            )),
            Placed::OnNewWorkspace { .. } | Placed::Unplaced => None,
        };
        joined(fallback, placed)
    }

    /// What [`Self::warning`] tells, for the session's own page, where it needs no name.
    pub fn window_notice(&self) -> Option<String> {
        let fallback = self.fallback.as_ref().map(|fallback| {
            format!(
                "This session's window opened on {}, because the session output {} is {}",
                used_output(fallback),
                fallback.configured,
                state_of(fallback)
            )
        });
        let placed = match &self.placed {
            Placed::Elsewhere { output, workspace } => Some(format!(
                "This session's window opened on workspace {workspace} of {output}, not on a new \
                 workspace; it was left there"
            )),
            Placed::Waiting => Some(
                "This session's window has no workspace of its own, because the monitors are \
                 powered off; it will appear on the workspace a monitor shows when the monitors \
                 come on"
                    .to_owned(),
            ),
            Placed::OnNewWorkspace { .. } | Placed::Unplaced => None,
        };
        joined(fallback, placed)
    }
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

fn joined(fallback: Option<String>, placed: Option<String>) -> Option<String> {
    let sentences: Vec<String> = fallback.into_iter().chain(placed).collect();
    (!sentences.is_empty()).then(|| sentences.join("; "))
}

/// Checks, in this order, that the server knows its launcher, that the user manager can be asked
/// for its environment and has a desktop session, that the window-manager integration and the
/// terminal's program can be found, and that there is a control-socket directory. Nothing is
/// started or changed.
pub(crate) fn prepare(app: &AppState) -> Result<Prepared, StartFailure> {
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
    let sockets = app
        .config
        .control_sockets
        .clone()
        .map(SocketDirectory::new)
        .ok_or(StartFailure::NoControlSockets)?;
    Ok(Prepared {
        window_manager,
        launcher,
        sockets,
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
                StartFailure::Spawn(SpawnFailure::Program(
                    "systemd-run is not on the board server's PATH".to_owned(),
                ))
            })?;
            Box::new(PlainPlacement::new(systemd_run, timings))
        }
    };
    Ok((window_manager, placement))
}

fn find_on_server_path(app: &AppState, program: &str) -> Option<PathBuf> {
    find_program_in(app.config.search_path.as_deref()?, program)
}

/// Starts the session `request` asks for: names it, has the placement open the launcher in a
/// terminal window, and watches the session for its first seconds. A report the launcher left
/// explains a failure better than the placement can, so it wins.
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
    let name = claim_name(&prepared.sockets, Path::new(&request.directory))?;
    error_file::remove(&prepared.sockets, &name)
        .map_err(|error| StartFailure::ControlSockets(error.to_string()))?;
    named(&name);
    let words = launcher_words(
        &prepared.launcher,
        &name,
        &request.directory,
        request.location,
        &request.given,
        settings,
    );
    let command = prepared.terminal.line(&words);
    let opening = Opening {
        command: &command,
        session_output: settings.session_output.as_deref(),
        environment: &prepared.environment,
    };
    let mut watch = LauncherWatch::new(&prepared.sockets, &name, request.given.resumed_start());
    let opened = open(prepared, &opening, &mut watch).map_err(|error| {
        watch
            .take_failure()
            .unwrap_or_else(|| StartFailure::of_placement(error, timings.placement.appear))
    })?;
    settle(&watch, timings)?;
    let identity = watch.identity();
    Ok(Started {
        name,
        placed: opened.placed,
        fallback: opened.fallback,
        identity,
    })
}

/// Starts the launcher, and is the one place that decides whether it gets a window: every start
/// does.
fn open(
    prepared: &Prepared,
    opening: &Opening<'_>,
    watch: &mut LauncherWatch<'_>,
) -> Result<Opened, PlacementError> {
    prepared.placement.open(opening, watch)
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
