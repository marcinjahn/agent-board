use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use std::thread;

use board_core::config::{Config, PushSettings, StartSettings, TaskActivitySetting, UsageSettings};
use board_core::listen::ListenAddresses;
use board_desktop::placement::{PlacementError, SessionWatch, SpawnFailure, Stopped};
use board_desktop::terminal::shell_quote;
use board_session_host::error_file::ErrorReport;
use board_session_host::opening_mark::{self, Removal};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

use super::attach_watch::tests::Viewer;
use board_core::start_location::{CageMode, StartLocation};

use super::command::Given;
use super::*;
use crate::name_check::NameCheckSettings;

const LAUNCHER: &str = "/checkout/bin/agent-board";

fn short_timings() -> StartTimings {
    StartTimings {
        placement: Timings {
            request: Duration::from_secs(5),
            focus: Duration::from_millis(100),
            appear: Duration::from_millis(300),
            poll: Duration::from_millis(5),
        },
        settle: Duration::from_millis(30),
        ..StartTimings::default()
    }
}

/// A board server's state over temporary directories, with the stand-in programs its start
/// finds.
struct World {
    state: TempDir,
    runtime: TempDir,
    /// The server's own `PATH`, holding `systemctl` and `systemd-run`.
    server_bin: TempDir,
    /// The desktop's `PATH`, holding the terminal and `umbriel`.
    desktop_bin: TempDir,
    /// The directory sessions start in.
    work: TempDir,
}

impl World {
    fn new() -> Self {
        let work = tempfile::Builder::new().prefix("app").tempdir().unwrap();
        let world = Self {
            state: tempfile::tempdir().unwrap(),
            runtime: tempfile::tempdir().unwrap(),
            server_bin: tempfile::tempdir().unwrap(),
            desktop_bin: tempfile::tempdir().unwrap(),
            work,
        };
        world.server_program("claude-cage", "exit 99");
        world
    }

    fn sockets(&self) -> SocketDirectory {
        SocketDirectory::new(self.runtime.path().join("agent-board"))
    }

    fn config(&self) -> Config {
        Config {
            state_dir: self.state.path().to_owned(),
            projects_dir: self.state.path().join("projects"),
            port: 47433,
            deploy_owners: BTreeSet::new(),
            listen: ListenAddresses::default(),
            control_sockets: Some(self.sockets().path().to_owned()),
            search_path: Some(self.server_bin.path().as_os_str().to_owned()),
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(Some(self.state.path().join("private"))),
            usage: UsageSettings::defaults(),
            task_activity: TaskActivitySetting::default(),
            changes_deny: board_core::task_changes::DenyList::default(),
            tag_edge: true,
            deploy_follow: false,
        }
    }

    fn app(&self, adjust: impl FnOnce(&mut Config)) -> AppState {
        let mut config = self.config();
        adjust(&mut config);
        AppState::new(
            config,
            CancellationToken::new(),
            NameCheckSettings::default(),
        )
        .starting_with(Some(PathBuf::from(LAUNCHER)), short_timings())
    }

    /// A `systemctl` whose user manager has the desktop's `PATH` and `variables`.
    fn systemctl(&self, variables: &[&str]) {
        let mut lines = vec![format!("PATH={}", self.desktop_bin.path().display())];
        lines.extend(variables.iter().map(|variable| (*variable).to_owned()));
        let printed: Vec<String> = lines.iter().map(|line| shell_quote(line)).collect();
        self.server_program(
            "systemctl",
            &format!("printf '%s\\n' {}", printed.join(" ")),
        );
    }

    fn server_program(&self, name: &str, body: &str) {
        executable(self.server_bin.path(), name, body);
    }

    fn desktop_program(&self, name: &str) {
        executable(self.desktop_bin.path(), name, "exit 99");
    }

    fn directory(&self) -> String {
        canonical(self.work.path())
    }

    fn name(&self) -> SessionName {
        SessionNaming::from_directory(Path::new(&self.directory()))
            .candidates()
            .next()
            .unwrap()
    }

    fn request(&self, location: StartLocation, prompt: Option<&str>) -> StartRequest {
        StartRequest {
            directory: self.directory(),
            location,
            given: prompt.map_or(Given::Nothing, |prompt| Given::Prompt(prompt.to_owned())),
            window: None,
        }
    }

    fn request_opening(&self, window: Option<bool>) -> StartRequest {
        StartRequest {
            window,
            ..self.request(StartLocation::Host, None)
        }
    }
}

fn executable(directory: &Path, name: &str, body: &str) {
    let path = directory.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn canonical(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap()
        .into_os_string()
        .into_string()
        .unwrap()
}

/// What the fake placement was asked to open.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    command: String,
    session_output: Option<String>,
    /// Whether the launcher's error file was there when the placement was asked.
    error_file: bool,
}

type Open = dyn Fn(&mut dyn SessionWatch) -> Result<Opened, PlacementError> + Send + Sync;

/// A placement that records what it was asked to open and then does what the test says.
struct FakePlacement {
    error_file: PathBuf,
    asked: Arc<Mutex<Vec<Asked>>>,
    open: Box<Open>,
    /// What it answers when asked what kind of start a start made now would be.
    start_kind: Result<StartKind, WindowManagerFailure>,
}

impl Placement for FakePlacement {
    fn open(
        &self,
        opening: &Opening<'_>,
        watch: &mut dyn SessionWatch,
    ) -> Result<Opened, PlacementError> {
        self.asked.lock().unwrap().push(Asked {
            command: opening.command.to_owned(),
            session_output: opening.session_output.map(str::to_owned),
            error_file: self.error_file.exists(),
        });
        (self.open)(watch)
    }

    fn start_kind(&self, _: &UserEnvironment) -> Result<StartKind, WindowManagerFailure> {
        self.start_kind.clone()
    }
}

impl World {
    /// What a start needs, with a fake placement that does `open`, and the record of what it was
    /// asked.
    fn prepared(
        &self,
        open: impl Fn(&mut dyn SessionWatch) -> Result<Opened, PlacementError> + Send + Sync + 'static,
    ) -> (Prepared, Arc<Mutex<Vec<Asked>>>) {
        let (prepared, asked) = self.prepared_answering(Ok(StartKind::Ordinary), open);
        (Prepared::WithWindow(prepared), asked)
    }

    /// Like [`Self::prepared`], with the placement answering `start_kind` to the question of what
    /// a start would be.
    fn prepared_answering(
        &self,
        start_kind: Result<StartKind, WindowManagerFailure>,
        open: impl Fn(&mut dyn SessionWatch) -> Result<Opened, PlacementError> + Send + Sync + 'static,
    ) -> (WithWindow, Arc<Mutex<Vec<Asked>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let placement = FakePlacement {
            error_file: self.sockets().error_path(&self.name()),
            asked: Arc::clone(&asked),
            open: Box::new(open),
            start_kind,
        };
        (self.prepared_placing(Box::new(placement)), asked)
    }

    /// What a start with a window needs, with `placement` to open it.
    fn prepared_placing(&self, placement: Box<dyn Placement>) -> WithWindow {
        let sockets = self.sockets();
        sockets.ensure().unwrap();
        WithWindow {
            window_manager: WindowManager::Plain,
            launcher: PathBuf::from(LAUNCHER),
            sockets,
            environment: UserEnvironment::default(),
            terminal: TerminalCommand::new("term -e"),
            placement,
        }
    }

    fn start(
        &self,
        open: impl Fn(&mut dyn SessionWatch) -> Result<Opened, PlacementError> + Send + Sync + 'static,
    ) -> Result<Started, StartFailure> {
        self.start_within(short_timings(), open)
    }

    fn start_within(
        &self,
        timings: StartTimings,
        open: impl Fn(&mut dyn SessionWatch) -> Result<Opened, PlacementError> + Send + Sync + 'static,
    ) -> Result<Started, StartFailure> {
        let (prepared, _) = self.prepared(open);
        run(
            &self
                .app(|_| {})
                .starting_with(Some(PathBuf::from(LAUNCHER)), timings),
            &prepared,
            &self.request(StartLocation::Cage(CageMode::Auto), None),
            |_| {},
        )
    }

    fn report(&self, report: &ErrorReport) {
        error_file::write(&self.sockets(), report).unwrap();
    }

    fn failed(&self, reason: &str) {
        self.report(&ErrorReport::failed(&self.name(), reason));
    }
}

/// The title the board shows for the session that was started.
const TITLE: &str = "Fix the build";

fn on_new_workspace() -> Placed {
    Placed::OnNewWorkspace {
        output: "DP-3".to_owned(),
        workspace: "4".to_owned(),
    }
}

#[test]
fn a_start_opens_the_launcher_named_after_the_directory() {
    let world = World::new();
    let app = world.app(|config| config.start.session_output = Some("DP-3".to_owned()));
    let (prepared, asked) = world.prepared(|_| Ok(on_new_workspace().into()));

    let started = run(
        &app,
        &prepared,
        &world.request(StartLocation::Host, Some("go on")),
        |_| {},
    )
    .unwrap();

    assert_eq!(started.name, world.name());
    assert_eq!(started.window, Some(on_new_workspace().into()));
    assert_eq!(started.warning(TITLE), None);
    assert_eq!(started.window_notice(), None);
    assert_eq!(
        *asked.lock().unwrap(),
        [Asked {
            command: format!(
                "term -e '{LAUNCHER}' 'launch' '--host' '--name' '{}' '--cwd' '{}' '--' '--' \
                 'go on'",
                world.name(),
                world.directory()
            ),
            session_output: Some("DP-3".to_owned()),
            error_file: false,
        }]
    );
}

#[test]
fn a_cage_start_gives_its_mode() {
    let world = World::new();
    let (prepared, asked) = world.prepared(|_| Ok(Placed::Unplaced.into()));

    run(
        &world.app(|_| {}),
        &prepared,
        &world.request(StartLocation::Cage(CageMode::Plan), None),
        |_| {},
    )
    .unwrap();

    let command = asked.lock().unwrap()[0].command.clone();
    assert!(
        command.ends_with(&format!(
            "'--cwd' '{}' '--' '--mode' 'plan' '--mount-cwd'",
            world.directory()
        )),
        "{command}"
    );
}

#[test]
fn a_name_another_session_holds_is_passed_over() {
    let world = World::new();
    let (prepared, _) = world.prepared(|_| Ok(Placed::Unplaced.into()));
    let _held = world.sockets().claim(&world.name()).unwrap();

    let started = run(
        &world.app(|_| {}),
        &prepared,
        &world.request(StartLocation::Host, None),
        |_| {},
    )
    .unwrap();

    assert_eq!(started.name.as_str(), format!("{}-2", world.name()));
}

#[test]
fn a_stale_error_file_is_removed_before_the_spawn() {
    let world = World::new();
    let (prepared, asked) = world.prepared(|_| Ok(Placed::Unplaced.into()));
    world.failed("an earlier start failed");

    run(
        &world.app(|_| {}),
        &prepared,
        &world.request(StartLocation::Host, None),
        |_| {},
    )
    .unwrap();

    assert!(!asked.lock().unwrap()[0].error_file);
}

#[test]
fn a_window_elsewhere_is_a_warning() {
    let world = World::new();

    let started = world
        .start(|_| {
            Ok(Placed::Elsewhere {
                output: "eDP-1".to_owned(),
                workspace: "2".to_owned(),
            }
            .into())
        })
        .unwrap();

    assert_eq!(
        started.warning(TITLE).as_deref(),
        Some(
            "the session Fix the build runs, but its window opened on workspace 2 of eDP-1, not \
             on a new workspace; it was left there"
        )
    );
    assert_eq!(
        started.window_notice().as_deref(),
        Some(
            "This session's window opened on workspace 2 of eDP-1, not on a new workspace; it was \
             left there"
        )
    );
}

#[test]
fn a_fallback_from_the_session_output_is_a_warning_naming_both_outputs() {
    let world = World::new();

    let started = world
        .start(|_| {
            Ok(Opened {
                placed: on_new_workspace(),
                fallback: Some(OutputFallback {
                    configured: "DP-4".to_owned(),
                    reason: FallbackReason::NotConnected,
                    used: "DP-3".to_owned(),
                    used_identity: Some("XY Electronics XY BRIGHTVUE 000000000000".to_owned()),
                }),
            })
        })
        .unwrap();

    assert_eq!(
        started.warning(TITLE).as_deref(),
        Some(
            "the session output DP-4 is not connected, so the window opened on DP-3 \
             (XY Electronics XY BRIGHTVUE 000000000000)"
        )
    );
    assert_eq!(
        started.window_notice().as_deref(),
        Some(
            "This session's window opened on DP-3 (XY Electronics XY BRIGHTVUE 000000000000), \
             because the session output DP-4 is not connected"
        )
    );
}

#[test]
fn a_powered_off_session_output_is_a_warning_naming_both_outputs() {
    let world = World::new();

    let started = world
        .start(|_| {
            Ok(Opened {
                placed: on_new_workspace(),
                fallback: Some(OutputFallback {
                    configured: "DP-3".to_owned(),
                    reason: FallbackReason::PoweredOff,
                    used: "eDP-1".to_owned(),
                    used_identity: Some("Panora Group Limited 0x1A2B Unknown".to_owned()),
                }),
            })
        })
        .unwrap();

    assert_eq!(
        started.warning(TITLE).as_deref(),
        Some(
            "the session output DP-3 is powered off, so the window opened on eDP-1 \
             (Panora Group Limited 0x1A2B Unknown)"
        )
    );
    assert_eq!(
        started.window_notice().as_deref(),
        Some(
            "This session's window opened on eDP-1 (Panora Group Limited 0x1A2B Unknown), because \
             the session output DP-3 is powered off"
        )
    );
}

#[test]
fn a_waiting_window_is_a_warning() {
    let world = World::new();

    let started = world.start(|_| Ok(Placed::Waiting.into())).unwrap();

    assert_eq!(started.window, Some(Placed::Waiting.into()));
    assert_eq!(
        started.warning(TITLE).as_deref(),
        Some(
            "the session Fix the build runs, but the monitors are powered off, so its window has \
             no workspace of its own; it will appear on the workspace a monitor shows when the \
             monitors come on"
        )
    );
    assert_eq!(
        started.window_notice().as_deref(),
        Some(
            "This session's window has no workspace of its own, because the monitors are powered \
             off; it will appear on the workspace a monitor shows when the monitors come on"
        )
    );
}

#[test]
fn a_fallback_to_an_output_without_an_identity_names_its_connector_only() {
    let started = Started {
        name: "app".parse().unwrap(),
        window: Some(Opened {
            placed: Placed::Unplaced,
            fallback: Some(OutputFallback {
                configured: "XY Electronics XY BRIGHTVUE 000000000000".to_owned(),
                reason: FallbackReason::NotConnected,
                used: "eDP-1".to_owned(),
                used_identity: None,
            }),
        }),
        identity: None,
    };

    assert_eq!(
        started.warning(TITLE).as_deref(),
        Some(
            "the session output XY Electronics XY BRIGHTVUE 000000000000 is not connected, so \
             the window opened on eDP-1"
        )
    );
}

#[test]
fn a_fallback_and_a_window_elsewhere_are_one_warning_fallback_first() {
    let started = Started {
        name: "app".parse().unwrap(),
        window: Some(Opened {
            placed: Placed::Elsewhere {
                output: "eDP-1".to_owned(),
                workspace: "2".to_owned(),
            },
            fallback: Some(OutputFallback {
                configured: "DP-4".to_owned(),
                reason: FallbackReason::NotConnected,
                used: "eDP-1".to_owned(),
                used_identity: None,
            }),
        }),
        identity: None,
    };

    assert_eq!(
        started.warning(TITLE).as_deref(),
        Some(
            "the session output DP-4 is not connected, so the window opened on eDP-1; the \
             session Fix the build runs, but its window opened on workspace 2 of eDP-1, not on a \
             new workspace; it was left there"
        )
    );
    assert_eq!(
        started.window_notice().as_deref(),
        Some(
            "This session's window opened on eDP-1, because the session output DP-4 is not \
             connected; This session's window opened on workspace 2 of eDP-1, not on a new \
             workspace; it was left there"
        )
    );
}

#[test]
fn a_failed_placement_gives_its_message() {
    let world = World::new();

    let failure = world
        .start(|_| {
            Err(PlacementError::NoFocus {
                output: "DP-3".to_owned(),
            })
        })
        .unwrap_err();

    assert_eq!(failure, StartFailure::NoFocus("DP-3".to_owned()));
}

#[test]
fn a_timeout_names_the_wait_in_use() {
    let world = World::new();

    let window = world
        .start(|_| Err(PlacementError::WindowTimeout))
        .unwrap_err();
    let session = world
        .start(|_| Err(PlacementError::SessionTimeout))
        .unwrap_err();

    assert_eq!(
        window.to_string(),
        "the session's window did not appear within 0.3 seconds"
    );
    assert_eq!(
        session.to_string(),
        "the session's control socket did not appear within 0.3 seconds"
    );
}

#[test]
fn the_launcher_s_report_wins_over_a_timeout() {
    let world = World::new();
    let error_file = world.sockets().error_path(&world.name());
    let sockets = world.sockets();
    let name = world.name();

    let failure = world
        .start(move |_| {
            error_file::write(&sockets, &ErrorReport::ended(&name, 1, b"cannot start\r\n"))
                .unwrap();
            Err(PlacementError::SessionTimeout)
        })
        .unwrap_err();

    assert_eq!(
        failure,
        StartFailure::Ended {
            exit_code: 1,
            output: "cannot start\n".to_owned()
        }
    );
    assert!(!error_file.exists());
}

#[test]
fn the_watch_stops_at_the_launcher_s_report_and_gives_its_reason() {
    let world = World::new();
    let sockets = world.sockets();
    let name = world.name();

    let failure = world
        .start(move |watch| {
            assert_eq!(watch.window_ancestry(), Ok(None));
            error_file::write(&sockets, &ErrorReport::failed(&name, "podman is missing")).unwrap();
            assert_eq!(watch.window_ancestry(), Err(Stopped));
            Err(PlacementError::Stopped)
        })
        .unwrap_err();

    assert_eq!(
        failure.to_string(),
        "the launcher failed: podman is missing"
    );
}

#[test]
fn a_session_that_ends_at_once_fails_the_start() {
    let world = World::new();
    let sockets = world.sockets();
    let name = world.name();
    // The start stops waiting as soon as it sees the end, so only a missed end takes this long.
    let timings = StartTimings {
        settle: Duration::from_secs(10),
        ..short_timings()
    };

    let failure = world
        .start_within(timings, move |_| {
            let (sockets, name) = (sockets.clone(), name.clone());
            // The program ends just after the placement found the session up.
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(10));
                error_file::write(&sockets, &ErrorReport::ended(&name, 0, b"bye")).unwrap();
            });
            Ok(Placed::Unplaced.into())
        })
        .unwrap_err();

    assert_eq!(
        failure,
        StartFailure::Ended {
            exit_code: 0,
            output: "bye".to_owned()
        }
    );
}

// without a window

/// A server on a machine without a desktop: `systemd-run` does `body`, and nothing else is found.
fn headless_world(body: &str) -> World {
    let world = World::new();
    world.server_program("systemd-run", body);
    world
}

/// Starts a session without a window, with the launcher leaving `report` if there is one.
fn start_without_window(world: &World, report: Option<&ErrorReport>) -> StartFailure {
    let app = world.app(|_| {});
    let request = world.request_opening(Some(false));
    let prepared = prepare(&app, &request).unwrap();

    run(&app, &prepared, &request, |_| {
        if let Some(report) = report {
            world.report(report);
        }
    })
    .unwrap_err()
}

#[test]
fn the_request_decides_about_the_window_and_otherwise_the_setting() {
    let world = World::new();
    for (asked, setting, opens) in [
        (None, true, true),
        (None, false, false),
        (Some(true), true, true),
        (Some(true), false, true),
        (Some(false), true, false),
        (Some(false), false, false),
    ] {
        let settings = StartSettings {
            open_window: setting,
            ..StartSettings::defaults(None)
        };

        assert_eq!(
            opens_window(&world.request_opening(asked), &settings),
            opens,
            "{asked:?} with the setting {setting}"
        );
    }
}

#[test]
fn a_start_without_a_window_is_prepared_without_a_desktop() {
    let world = headless_world("exit 0");
    let off = world.app(|config| config.start.open_window = false);

    assert!(matches!(
        prepare(&off, &world.request_opening(None)),
        Ok(Prepared::WithoutWindow(_))
    ));
    assert_eq!(
        prepare(&off, &world.request_opening(Some(true)))
            .err()
            .map(|failure| failure.to_string())
            .as_deref(),
        Some("no desktop session is reachable: systemctl is not on the board server's PATH")
    );
    assert!(!world.sockets().path().exists());
}

#[test]
fn a_cage_session_needs_claude_cage_and_a_host_session_does_not() {
    let world = headless_world("exit 0");
    let app = world.app(|config| config.start.open_window = false);
    let cage = world.request(StartLocation::Cage(CageMode::Auto), None);
    let refusal = |request: &StartRequest| {
        prepare(&app, request)
            .err()
            .map(|failure| failure.to_string())
    };

    assert_eq!(refusal(&cage), None);
    assert_eq!(
        startable_locations(&app),
        [SessionLocation::Cage, SessionLocation::Host]
    );

    fs::remove_file(world.server_bin.path().join("claude-cage")).unwrap();

    assert_eq!(
        refusal(&cage).as_deref(),
        Some("a cage session needs claude-cage of agent-cage, which is not on PATH")
    );
    assert_eq!(refusal(&world.request(StartLocation::Host, None)), None);
    assert_eq!(startable_locations(&app), [SessionLocation::Host]);
}

#[test]
fn a_start_without_a_window_needs_the_launcher_systemd_run_and_the_sockets() {
    let world = headless_world("exit 0");
    let failure = |app: &AppState| {
        prepare_without_window(app)
            .err()
            .map(|failure| failure.to_string())
    };

    assert_eq!(failure(&world.app(|_| {})), None);
    assert_eq!(
        failure(&world.app(|_| {}).starting_with(None, short_timings())).as_deref(),
        Some("the board server does not know where its launcher is")
    );
    assert_eq!(
        failure(&world.app(|config| config.search_path = None)).as_deref(),
        Some("the session could not be started: systemd-run is not on the board server's PATH")
    );
    assert_eq!(
        failure(&world.app(|config| config.control_sockets = None)).as_deref(),
        Some("the board server has no control-socket directory")
    );
}

#[test]
fn a_session_without_a_window_that_does_not_come_up_is_told_without_naming_one() {
    assert_eq!(
        start_without_window(&headless_world("exit 0"), None).to_string(),
        "the session did not come up within 0.3 seconds"
    );
    assert_eq!(
        start_without_window(
            &headless_world("echo 'Failed to connect to bus' >&2\nexit 1"),
            None
        )
        .to_string(),
        "the session could not be started: Failed to connect to bus"
    );
}

#[test]
fn the_launcher_s_report_explains_a_failed_start_without_a_window() {
    for body in ["exit 0", "exit 1"] {
        let world = headless_world(body);
        let report = ErrorReport::failed(&world.name(), "podman is missing");

        assert_eq!(
            start_without_window(&world, Some(&report)).to_string(),
            "the launcher failed: podman is missing"
        );
    }
}

#[test]
fn a_session_without_a_window_has_no_warning_and_no_notice() {
    let started = Started {
        name: "app".parse().unwrap(),
        window: None,
        identity: None,
    };

    assert_eq!(started.warning(TITLE), None);
    assert_eq!(started.window_notice(), None);
}

// a window for a running session

#[test]
fn a_window_for_a_running_session_attaches_to_it_on_the_session_output() {
    let world = World::new();
    let app = world.app(|config| {
        config.start.session_output = Some("DP-3".to_owned());
        config.start.open_window = false;
    });
    let (prepared, asked) =
        world.prepared_answering(Ok(StartKind::Ordinary), |_| Ok(on_new_workspace().into()));

    attach_in_window(&app, &prepared, &world.name()).unwrap();
    attach_in_window(&app, &prepared, &world.name()).unwrap();

    let before = format!("term -e '{LAUNCHER}' 'attach' '--opening' '");
    let after = format!("' '{}'", world.name());
    let words: Vec<String> = asked
        .lock()
        .unwrap()
        .iter()
        .map(|asked| {
            assert_eq!(asked.session_output.as_deref(), Some("DP-3"));
            asked
                .command
                .strip_prefix(&before)
                .and_then(|rest| rest.strip_suffix(&after))
                .unwrap_or_else(|| panic!("{}", asked.command))
                .to_owned()
        })
        .collect();
    assert_eq!(words.len(), 2);
    assert!(
        words
            .iter()
            .all(|word| word.len() == 32 && word.bytes().all(|byte| byte.is_ascii_hexdigit())),
        "{words:?}"
    );
    assert_ne!(words[0], words[1]);
}

/// The binary that [`LAUNCHER`] replaces itself with.
const BINARY: &str = "/checkout/.bin/agent-board";

/// Asks for a window for the session of `world` while a process runs that was called as `binary`
/// with `words` and uses the control sockets in the runtime directory `runtime`, and again once it
/// ended. Returns, for each request, what it says and how often the placement was asked by then.
fn asked_during_and_after(
    world: &World,
    binary: &str,
    words: &[&str],
    runtime: &Path,
) -> [(String, usize); 2] {
    let app = world.app(|_| {});
    let (prepared, asked) =
        world.prepared_answering(Ok(StartKind::Ordinary), |_| Ok(on_new_workspace().into()));
    let ask = || {
        let outcome = attach_unless_open(&app, &prepared, &world.name()).unwrap();
        let outcome = serde_json::to_value(outcome).unwrap();
        let says = outcome["says"].as_str().unwrap().to_owned();
        (says, asked.lock().unwrap().len())
    };
    let directory = tempfile::tempdir().unwrap();
    let environment = [
        ("AGENT_BOARD_RUNTIME_DIR", runtime),
        ("HOME", directory.path()),
    ];
    let process = Viewer::running(binary, words, &environment, &directory);
    let during = ask();
    drop(process);
    [during, ask()]
}

const OPENED: &str = "A window opened on workspace 4 of DP-3";

#[test]
fn no_second_window_opens_while_the_one_of_an_earlier_opening_is_open() {
    let world = World::new();
    let name = world.name();

    let answers = asked_during_and_after(
        &world,
        BINARY,
        &[ATTACH, OPENING, "0ddba115", name.as_str()],
        world.runtime.path(),
    );

    assert_eq!(
        answers,
        [
            (
                "A window the board opened for this session is still open on the desktop; no other \
                 was opened"
                    .to_owned(),
                0
            ),
            (OPENED.to_owned(), 1),
        ]
    );
}

#[test]
fn a_terminal_attached_by_hand_or_of_another_board_does_not_hold_a_window_back() {
    let elsewhere = tempfile::tempdir().unwrap();
    for case in ["by hand", "another binary", "other control sockets"] {
        let world = World::new();
        let name = world.name();
        let by_hand = [ATTACH, name.as_str()];
        let of_an_opening = [ATTACH, OPENING, "0ddba115", name.as_str()];
        let own = world.runtime.path();
        let (binary, words, runtime): (_, &[&str], _) = match case {
            "by hand" => (BINARY, &by_hand, own),
            "another binary" => ("/other/.bin/agent-board", &of_an_opening, own),
            _ => (BINARY, &of_an_opening, elsewhere.path()),
        };

        assert_eq!(
            asked_during_and_after(&world, binary, words, runtime),
            [(OPENED.to_owned(), 1), (OPENED.to_owned(), 2)],
            "{case}"
        );
    }
}

/// What the terminal of `opening` would run after the launcher, none of whose words holds a space.
fn viewer_words<'a>(opening: &Opening<'a>) -> Vec<&'a str> {
    opening
        .command
        .split(' ')
        .skip_while(|word| !word.contains(LAUNCHER))
        .skip(1)
        .map(|word| word.trim_matches('\''))
        .collect()
}

/// The `plain` placement, during whose wait terminals attach to the session: one the user attaches
/// by hand, one of another opening, and the one it is asked to open, if that one comes.
struct PlainAmongOthers {
    plain: PlainPlacement,
    name: SessionName,
    its_own_comes: bool,
    directory: TempDir,
    attached: Mutex<Vec<Viewer>>,
}

impl Placement for PlainAmongOthers {
    fn open(
        &self,
        opening: &Opening<'_>,
        watch: &mut dyn SessionWatch,
    ) -> Result<Opened, PlacementError> {
        let name = self.name.as_str();
        let mut attached = self.attached.lock().unwrap();
        attached.push(Viewer::with_words(&[ATTACH, name], &self.directory));
        attached.push(Viewer::with_words(
            &[ATTACH, OPENING, "0ddba115", name],
            &self.directory,
        ));
        if self.its_own_comes {
            attached.push(Viewer::with_words(&viewer_words(opening), &self.directory));
        }
        self.plain.open(opening, watch)
    }

    fn start_kind(&self, environment: &UserEnvironment) -> Result<StartKind, WindowManagerFailure> {
        self.plain.start_kind(environment)
    }
}

#[test]
fn a_terminal_that_attaches_by_itself_is_not_taken_for_the_window() {
    const NOT_OPENED: &str =
        "the window did not open: no terminal attached to the session within 0.3 seconds";
    for (its_own_comes, failure) in [(false, Some(NOT_OPENED)), (true, None)] {
        let world = World::new();
        world.server_program("systemd-run", "exit 0");
        let prepared = world.prepared_placing(Box::new(PlainAmongOthers {
            plain: PlainPlacement::new(
                world.server_bin.path().join("systemd-run"),
                short_timings().placement,
            ),
            name: world.name(),
            its_own_comes,
            directory: tempfile::tempdir().unwrap(),
            attached: Mutex::default(),
        }));

        let opened = attach_in_window(&world.app(|_| {}), &prepared, &world.name());

        assert_eq!(
            opened.err().map(|failure| failure.to_string()).as_deref(),
            failure,
            "its own comes: {its_own_comes}"
        );
    }
}

#[test]
fn a_window_for_a_running_session_fails_in_words_of_the_window() {
    let world = World::new();
    let (prepared, _) = world.prepared_answering(Ok(StartKind::Ordinary), |_| {
        Err(PlacementError::SessionTimeout)
    });

    let failure = attach_in_window(&world.app(|_| {}), &prepared, &world.name()).unwrap_err();

    assert_eq!(
        failure.to_string(),
        "the window did not open: no terminal attached to the session within 0.3 seconds"
    );
}

/// What becomes of the opening mark while the placement works.
#[derive(Debug, Clone, Copy)]
enum Mark {
    Stays,
    IsTaken,
    /// Its directory takes no change until the test allows it again.
    CannotBeRemoved,
}

/// A placement whose terminal comes up as the test says before it answers.
struct ComingUp {
    sockets: SocketDirectory,
    mark: Mark,
    viewer_runs: bool,
    /// What it answers the one time it is asked.
    answer: Mutex<Option<Result<Opened, PlacementError>>>,
    directory: TempDir,
    attached: Mutex<Option<Viewer>>,
    /// The word of the opening it was asked for.
    opening: Arc<Mutex<Option<OpeningWord>>>,
}

impl Placement for ComingUp {
    fn open(
        &self,
        opening: &Opening<'_>,
        _: &mut dyn SessionWatch,
    ) -> Result<Opened, PlacementError> {
        let words = viewer_words(opening);
        let word: OpeningWord = words[2].parse().unwrap();
        *self.opening.lock().unwrap() = Some(word.clone());
        if self.viewer_runs {
            *self.attached.lock().unwrap() = Some(Viewer::with_words(&words, &self.directory));
        }
        match self.mark {
            Mark::Stays => {}
            Mark::IsTaken => {
                assert_eq!(
                    opening_mark::remove(&self.sockets, &word).unwrap(),
                    Removal::Removed
                );
            }
            Mark::CannotBeRemoved => allow_changes(&self.sockets, false),
        }
        self.answer.lock().unwrap().take().unwrap()
    }

    fn start_kind(&self, _: &UserEnvironment) -> Result<StartKind, WindowManagerFailure> {
        Ok(StartKind::Ordinary)
    }
}

fn allow_changes(sockets: &SocketDirectory, allowed: bool) {
    let mode = if allowed { 0o700 } else { 0o500 };
    fs::set_permissions(sockets.path(), fs::Permissions::from_mode(mode)).unwrap();
}

/// Opens a window with a placement that answers with `answer`. Returns what came of it, and what a
/// terminal of the opening that comes up afterwards finds of the mark.
fn opened_with(
    mark: Mark,
    viewer_runs: bool,
    answer: Result<Opened, PlacementError>,
) -> (Result<serde_json::Value, String>, Removal) {
    let world = World::new();
    let used = Arc::default();
    let prepared = world.prepared_placing(Box::new(ComingUp {
        sockets: world.sockets(),
        mark,
        viewer_runs,
        answer: Mutex::new(Some(answer)),
        directory: tempfile::tempdir().unwrap(),
        attached: Mutex::default(),
        opening: Arc::clone(&used),
    }));

    let outcome = attach_in_window(&world.app(|_| {}), &prepared, &world.name());

    allow_changes(&world.sockets(), true);
    let opening = used.lock().unwrap().take().unwrap();
    (
        outcome
            .map(|outcome| serde_json::to_value(outcome).unwrap())
            .map_err(|failure| failure.to_string()),
        opening_mark::remove(&world.sockets(), &opening).unwrap(),
    )
}

#[test]
fn a_window_that_did_not_open_is_a_failure_and_leaves_no_mark() {
    for (mark, viewer_runs) in [
        (Mark::Stays, false),
        // It came up as the mark was withdrawn, and so attaches to nothing.
        (Mark::Stays, true),
        (Mark::IsTaken, false),
    ] {
        assert_eq!(
            opened_with(mark, viewer_runs, Err(PlacementError::WindowTimeout)),
            (
                Err("the window did not open within 0.3 seconds".to_owned()),
                Removal::NotThere
            ),
            "{mark:?}, viewer runs: {viewer_runs}"
        );
    }
}

#[test]
fn a_mark_that_cannot_be_withdrawn_leaves_the_viewer_to_tell_whether_a_window_opened() {
    let answer = |viewer_runs| {
        let failure = Err(PlacementError::WindowTimeout);
        opened_with(Mark::CannotBeRemoved, viewer_runs, failure).0
    };

    assert_eq!(answer(true).unwrap()["outcome"], "opened");
    assert_eq!(
        answer(false).unwrap_err(),
        "the window did not open within 0.3 seconds"
    );
}

#[test]
fn a_window_that_was_not_found_beside_its_viewer_opened_and_says_why_its_place_is_not_known() {
    let output = || "DP-3".to_owned();
    let no_answer = || WindowManagerFailure::NotAnswering("umbriel is stuck".to_owned());
    let failures = [
        (
            PlacementError::WindowTimeout,
            "its window was not found within 0.3 seconds",
        ),
        (
            PlacementError::SessionTimeout,
            "its terminal attached only as the wait ended",
        ),
        (
            PlacementError::Stopped,
            "its terminal attached only as the wait ended",
        ),
        (
            PlacementError::WindowManager(no_answer()),
            "the window manager does not answer: umbriel is stuck",
        ),
        (
            PlacementError::Spawn(SpawnFailure::WindowManager(no_answer())),
            "the request to start it was not answered properly: the window manager does not \
             answer: umbriel is stuck",
        ),
        (
            PlacementError::Spawn(SpawnFailure::Program("systemd-run failed".to_owned())),
            "the request to start it was not answered properly: systemd-run failed",
        ),
        (
            PlacementError::NoOutput,
            "the window manager reports no output that has focus",
        ),
        (
            PlacementError::NoEmptyWorkspace { output: output() },
            "the output DP-3 has no empty workspace at its end",
        ),
        (
            PlacementError::NoFocus { output: output() },
            "the window manager did not move the focus to the new workspace on DP-3",
        ),
    ];

    for (failure, why) in failures {
        let (outcome, _) = opened_with(Mark::IsTaken, true, Err(failure));

        assert_eq!(
            outcome,
            Ok(serde_json::json!({
                "outcome": "opened",
                "says": format!(
                    "A window opened on the desktop, but the board could not tell where: {why}"
                ),
            }))
        );
    }
}

#[test]
fn a_window_that_opened_leaves_the_mark_to_its_viewer() {
    let (outcome, mark) = opened_with(Mark::Stays, true, Ok(on_new_workspace().into()));

    assert_eq!(outcome.unwrap()["says"], OPENED);
    assert_eq!(mark, Removal::Removed);
}

#[test]
fn no_terminal_is_asked_for_when_the_opening_mark_cannot_be_left() {
    let world = World::new();
    let (prepared, asked) =
        world.prepared_answering(Ok(StartKind::Ordinary), |_| Ok(on_new_workspace().into()));
    allow_changes(&world.sockets(), false);

    let failure = attach_in_window(&world.app(|_| {}), &prepared, &world.name());

    allow_changes(&world.sockets(), true);
    let failure = failure.unwrap_err().to_string();
    assert!(
        failure.starts_with("the window did not open: its opening mark could not be left: "),
        "{failure}"
    );
    assert!(asked.lock().unwrap().is_empty());
}

#[test]
fn an_opening_that_panics_leaves_no_mark() {
    let world = World::new();
    let (prepared, _) = world.prepared_answering(Ok(StartKind::Ordinary), |_| panic!("a defect"));
    let app = world.app(|_| {});

    let opening = panic::catch_unwind(AssertUnwindSafe(|| {
        attach_in_window(&app, &prepared, &world.name())
    }));

    assert!(opening.is_err());
    let left: Vec<_> = fs::read_dir(world.sockets().path()).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_window_that_cannot_be_prepared_fails_as_a_start_with_one_does() {
    let world = ready_world(&[]);

    let failure = open_window(&world.app(|_| {}), &world.name()).unwrap_err();

    assert_eq!(failure.to_string(), prepare_failure(&world, |_| {}));
}

// start kind

#[test]
fn the_start_kind_is_the_placements_answer() {
    let world = World::new();
    for kind in [StartKind::Ordinary, StartKind::ScreensOff] {
        let (prepared, asked) = world.prepared_answering(Ok(kind), |_| Ok(Placed::Unplaced.into()));

        assert_eq!(prepared.start_kind(), Ok(kind));
        assert!(asked.lock().unwrap().is_empty());
    }
}

#[test]
fn a_start_kind_the_window_manager_could_not_give_is_a_window_manager_failure() {
    let world = World::new();
    let failure = WindowManagerFailure::Unreachable("no socket".to_owned());
    let (prepared, _) =
        world.prepared_answering(Err(failure.clone()), |_| Ok(Placed::Unplaced.into()));

    assert_eq!(
        prepared.start_kind(),
        Err(StartFailure::WindowManager(failure))
    );
}

// prepare

fn prepare_failure(world: &World, adjust: impl FnOnce(&mut Config)) -> String {
    match prepare_with_window(&world.app(adjust)) {
        Ok(_) => panic!("prepare succeeded"),
        Err(failure) => failure.to_string(),
    }
}

/// A desktop where everything a start needs is found.
fn ready_world(variables: &[&str]) -> World {
    let world = World::new();
    world.systemctl(variables);
    world.server_program("systemd-run", "exit 99");
    world.desktop_program("alacritty");
    world.desktop_program("umbriel");
    world
}

#[test]
fn prepare_finds_everything_through_either_integration() {
    for variables in [
        &["WAYLAND_DISPLAY=wayland-0"][..],
        &["DISPLAY=:0", "UMBRIEL_SOCKET=/run/user/1000/umbriel.sock"],
    ] {
        let world = ready_world(variables);

        assert!(
            prepare_with_window(&world.app(|_| {})).is_ok(),
            "{variables:?}"
        );
    }
}

#[test]
fn prepare_knows_the_integration_it_found() {
    let plain = ready_world(&["WAYLAND_DISPLAY=wayland-0"]);
    let umbriel = ready_world(&["DISPLAY=:0", "UMBRIEL_SOCKET=/run/umbriel.sock"]);

    assert_eq!(
        prepare_with_window(&plain.app(|_| {}))
            .unwrap()
            .window_manager(),
        WindowManager::Plain
    );
    assert_eq!(
        prepare_with_window(&umbriel.app(|_| {}))
            .unwrap()
            .window_manager(),
        WindowManager::Umbriel
    );
}

#[test]
fn prepare_needs_the_launcher() {
    let world = ready_world(&["DISPLAY=:0"]);
    let app = AppState::new(
        world.config(),
        CancellationToken::new(),
        NameCheckSettings::default(),
    );

    assert_eq!(
        prepare_with_window(&app)
            .err()
            .map(|failure| failure.to_string())
            .as_deref(),
        Some("the board server does not know where its launcher is")
    );
}

#[test]
fn prepare_needs_systemctl_on_the_server_s_path() {
    let world = ready_world(&["DISPLAY=:0"]);

    assert_eq!(
        prepare_failure(&world, |config| config.search_path = None),
        "no desktop session is reachable: systemctl is not on the board server's PATH"
    );
    fs::remove_file(world.server_bin.path().join("systemctl")).unwrap();
    assert_eq!(
        prepare_failure(&world, |_| {}),
        "no desktop session is reachable: systemctl is not on the board server's PATH"
    );
}

#[test]
fn prepare_reports_a_user_manager_that_fails() {
    let world = ready_world(&[]);
    world.server_program("systemctl", "echo 'Failed to connect to bus' >&2\nexit 1");

    assert_eq!(
        prepare_failure(&world, |_| {}),
        "no desktop session is reachable: systemctl --user show-environment failed: Failed to \
         connect to bus"
    );
}

#[test]
fn prepare_needs_a_display() {
    let world = ready_world(&["WAYLAND_DISPLAY=", "UMBRIEL_SOCKET=/run/umbriel.sock"]);

    assert_eq!(
        prepare_failure(&world, |_| {}),
        "no desktop session is reachable: the user manager's environment has neither \
         WAYLAND_DISPLAY nor DISPLAY"
    );
}

#[test]
fn umbriel_needs_its_socket() {
    let world = ready_world(&["WAYLAND_DISPLAY=wayland-0"]);

    assert_eq!(
        prepare_failure(&world, |config| {
            config.start.window_manager = Some(WindowManager::Umbriel);
        }),
        "the window manager cannot be reached: UMBRIEL_SOCKET is not set in the user manager's \
         environment"
    );
}

#[test]
fn umbriel_is_chosen_by_its_socket_and_looked_up_on_the_desktop_s_path() {
    let world = ready_world(&[
        "WAYLAND_DISPLAY=wayland-0",
        "UMBRIEL_SOCKET=/run/umbriel.sock",
    ]);
    fs::remove_file(world.desktop_bin.path().join("umbriel")).unwrap();
    // On the server's own PATH it does not count.
    world.server_program("umbriel", "exit 99");

    assert_eq!(
        prepare_failure(&world, |_| {}),
        "the window manager cannot be reached: umbriel is not on the desktop's PATH"
    );
}

#[test]
fn plain_is_chosen_without_an_umbriel_socket_and_needs_systemd_run() {
    let world = ready_world(&["WAYLAND_DISPLAY=wayland-0"]);
    fs::remove_file(world.server_bin.path().join("systemd-run")).unwrap();

    assert_eq!(
        prepare_failure(&world, |_| {}),
        "the terminal could not be started: systemd-run is not on the board server's PATH"
    );
}

#[test]
fn plain_can_be_chosen_with_an_umbriel_socket() {
    let world = ready_world(&[
        "WAYLAND_DISPLAY=wayland-0",
        "UMBRIEL_SOCKET=/run/umbriel.sock",
    ]);
    fs::remove_file(world.server_bin.path().join("systemd-run")).unwrap();

    assert_eq!(
        prepare_failure(&world, |config| {
            config.start.window_manager = Some(WindowManager::Plain);
        }),
        "the terminal could not be started: systemd-run is not on the board server's PATH"
    );
}

#[test]
fn prepare_needs_the_terminal_on_the_desktop_s_path() {
    let world = ready_world(&["WAYLAND_DISPLAY=wayland-0"]);
    world.server_program("foot", "exit 99");

    assert_eq!(
        prepare_failure(&world, |config| config.start.terminal =
            "foot --app-id x".to_owned()),
        "the terminal's program foot is not on the desktop's PATH"
    );
}

#[test]
fn prepare_needs_a_control_socket_directory() {
    let world = ready_world(&["WAYLAND_DISPLAY=wayland-0"]);

    assert_eq!(
        prepare_failure(&world, |config| config.control_sockets = None),
        "the board server has no control-socket directory"
    );
}

#[test]
fn prepare_changes_nothing() {
    let world = ready_world(&["WAYLAND_DISPLAY=wayland-0"]);

    prepare_with_window(&world.app(|_| {})).unwrap();

    assert!(!world.sockets().path().exists());
}
