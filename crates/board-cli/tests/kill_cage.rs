//! Ending sessions in a cage: the polite stage needs no `podman`, the forced stage removes the
//! session's container before it kills the wrapper, and every failure of the removal is reported.
//! `claude-cage` and `podman` are stand-ins; `podman` records its calls.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::{Child, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use board_session_host::Size;
use board_session_host::end::{EndError, EndTimings, Ended, Podman, end_session};
use board_session_host::socket_dir::SessionName;
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use rustix::termios::Termios;
use tempfile::TempDir;

use pty::{POLL, Running, Sandbox, Terminal, assert_same_settings, path_arg, report_dir};

const SIZE: Size = Size { cols: 80, rows: 24 };
const BRACKETED_PASTE_OFF: &[u8] = b"\x1b[?2004l";
/// What the real grace period of ending is, and so how long the command may take at most: the
/// grace period, the wait after the forced stage and some time to start and report.
const COMMAND_PATIENCE: Duration = Duration::from_secs(30);
/// The exit status of a launcher whose program was ended by SIGTERM, and by SIGKILL.
const ENDED_BY_SIGTERM: i32 = 143;
const ENDED_BY_SIGKILL: i32 = 137;

/// The container of the session, and one of another cage, as `podman ps` lists them.
const OURS: &str = "4ea9121ef132feaf46d5ecdfb946fe96226629532d194a93678d41ace4577e79";
const OTHERS: &str = "ceee7ec02869fd01d9b3aa17b000ba35ccb507a2ce03a924cca1b81bd8fa21ed";
/// The wrapper of the other cage, which is no process of the test's.
const OTHER_WRAPPER: u32 = 1;
/// The one argument that makes `podman container inspect` print a container's id and its
/// `AGENT_CAGE_HOST_PID` entry, and nothing else of its environment.
const INSPECT_FORMAT: &str = r#"{{.Id}} {{range .Config.Env}}{{if eq (index (split . "=") 0) "AGENT_CAGE_HOST_PID"}}{{.}}{{end}}{{end}}"#;
/// What the stand-in `podman` prints on standard error when it fails to remove a container.
const REMOVAL_FAILURE: &str = "Error: cannot remove container: permission denied";

/// Writes its process ID into the directory given as its first argument, turns bracketed paste on
/// and prints `READY`.
macro_rules! announce {
    () => {
        "#!/bin/sh\necho $$ >\"$1/pid\"\nprintf '\\033[?2004hREADY'\n"
    };
}

/// Ends on SIGTERM; its process ID is the one of the `sleep` it becomes.
const ENDS_ON_TERM: &str = concat!(announce!(), "exec sleep 300\n");
/// Ignores SIGTERM, so only the forced stage ends it.
const IGNORES_TERM: &str = concat!(announce!(), "trap '' TERM\nwhile :; do sleep 0.05; done\n");

/// What the stand-in `podman` answers to the lookup of the session's container.
#[derive(Clone, Copy)]
enum Lookup {
    /// The container of the session, and one of another cage.
    Finds,
    /// No container is running.
    FindsNothing,
}

/// What the stand-in `podman` does when asked to remove a container.
#[derive(Clone, Copy)]
enum Removal {
    /// Prints the container's id and succeeds.
    Succeeds,
    /// Prints nothing and succeeds, as for a container that is already gone.
    ContainerGone,
    Fails,
}

/// A `podman` that appends each call, its arguments separated by tabs, as a line of `calls` in
/// `reports`, and answers as scripted. A removal also records whether the session's wrapper still
/// runs at that moment, as the line `alive` or `gone`.
fn podman_stand_in(reports: &Path, lookup: Lookup, removal: Removal) -> String {
    let reports = path_arg(reports);
    let listing = match lookup {
        Lookup::Finds => format!("printf '%s\\n' {OTHERS} {OURS}"),
        Lookup::FindsNothing => ":".to_owned(),
    };
    let removal = match removal {
        Removal::Succeeds => "printf '%s\\n' \"$5\"",
        Removal::ContainerGone => ":",
        Removal::Fails => &format!("echo '{REMOVAL_FAILURE}' >&2; exit 125"),
    };
    format!(
        "#!/bin/sh\n\
         reports='{reports}'\n\
         wrapper=$(cat \"$reports/pid\")\n\
         IFS=$(printf '\\t')\n\
         printf '%s\\n' \"$*\" >>\"$reports/calls\"\n\
         case \"$1\" in\n\
           ps) {listing} ;;\n\
           container)\n\
             printf '%s\\n' '{OTHERS} AGENT_CAGE_HOST_PID={OTHER_WRAPPER}' \\\n\
               \"{OURS} AGENT_CAGE_HOST_PID=$wrapper\" ;;\n\
           rm)\n\
             if kill -0 \"$wrapper\" 2>/dev/null; then echo alive; else echo gone; fi \\\n\
               >>\"$reports/calls\"\n\
             {removal} ;;\n\
           *) echo \"unexpected call: $*\" >&2; exit 64 ;;\n\
         esac\n"
    )
}

/// A cage session on a launching terminal of its own, whose program has said `READY`.
struct Launched {
    name: String,
    terminal: Terminal,
    launcher: Running,
    reports: TempDir,
    settings: Termios,
}

fn launch(sandbox: &Sandbox, name: &str, program: &str) -> Launched {
    sandbox.stand_in("claude-cage", program);
    let reports = report_dir();
    let terminal = Terminal::new(SIZE);
    let settings = terminal.termios();
    let launcher = sandbox.start(
        &terminal,
        [
            "launch",
            "--name",
            name,
            "--cage",
            "--",
            path_arg(reports.path()),
        ],
    );
    terminal.wait_for(b"READY");
    Launched {
        name: name.to_owned(),
        terminal,
        launcher,
        reports,
        settings,
    }
}

impl Launched {
    /// The process ID the wrapper wrote down.
    fn wrapper(&self) -> Pid {
        let pid = fs::read_to_string(self.reports.path().join("pid")).expect("the wrapper's pid");
        Pid::from_raw(pid.trim().parse().expect("a process ID")).expect("a process ID above 0")
    }

    fn session_name(&self) -> SessionName {
        self.name.parse().expect("a session name")
    }

    /// Makes `podman` the recording stand-in. The wrapper's pid is read when `podman` runs, so
    /// this works once the session is up.
    fn replace_podman(&self, sandbox: &Sandbox, lookup: Lookup, removal: Removal) {
        sandbox.stand_in(
            "podman",
            &podman_stand_in(self.reports.path(), lookup, removal),
        );
    }

    /// The calls `podman` recorded, one entry per line.
    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.reports.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Waits for the launcher, which exits with `status`, and checks that it left its terminal
    /// as it found it.
    fn assert_left_with(&mut self, status: i32) {
        assert_eq!(
            self.launcher.wait().code(),
            Some(status),
            "the launcher of {}",
            self.name
        );
        assert_same_settings(&self.settings, &self.terminal.termios());
        self.terminal.wait_for(BRACKETED_PASTE_OFF);
    }

    /// Checks that nothing has ended the session: it is listed, its launcher and its wrapper run.
    fn assert_running(&mut self, sandbox: &Sandbox) {
        assert!(
            self.launcher.try_wait().is_none(),
            "the launcher of {} has ended",
            self.name
        );
        assert!(
            is_alive(self.wrapper()),
            "the wrapper of {} has ended",
            self.name
        );
        assert!(
            listed(sandbox)
                .lines()
                .any(|line| line.split_whitespace().next() == Some(&self.name)),
            "{} is not listed",
            self.name
        );
    }

    /// Ends a session the test left running, by the wrapper's own pid.
    fn end_by_pid(&mut self, sandbox: &Sandbox) {
        kill_process(self.wrapper(), Signal::KILL).expect("the wrapper is killed");
        self.assert_left_with(ENDED_BY_SIGKILL);
        assert!(!sandbox.socket_path(&self.name).exists());
    }
}

/// Whether process `pid` exists, which sends it no signal.
fn is_alive(pid: Pid) -> bool {
    test_kill_process(pid).is_ok()
}

fn listed(sandbox: &Sandbox) -> String {
    let output = sandbox.command(["list"]).output().expect("list runs");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8 on standard output")
}

/// The `PATH` of the sandbox, which `kill` finds `podman` on.
fn search_path(sandbox: &Sandbox) -> OsString {
    sandbox
        .env()
        .into_iter()
        .find_map(|(name, value)| (name == "PATH").then_some(value))
        .expect("the sandbox has a PATH")
}

/// Ends `session` with a grace period of 300 ms, the way the command does otherwise.
fn end_quickly(
    sandbox: &Sandbox,
    session: &Launched,
    podman: Option<&Podman>,
) -> Result<Ended, EndError> {
    let timings = EndTimings {
        grace: Duration::from_millis(300),
        after_force: Duration::from_secs(5),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(end_session(
            &sandbox.socket_directory(),
            &session.session_name(),
            timings,
            podman,
        ))
}

/// The `kill` command run on `name`, which must end in time.
fn kill(sandbox: &Sandbox, name: &str) -> Output {
    let mut command = sandbox.command(["kill", name]);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut kill: Child = command.spawn().expect("kill starts");
    let deadline = Instant::now() + COMMAND_PATIENCE;
    while kill.try_wait().expect("kill's status").is_none() {
        if Instant::now() >= deadline {
            kill.kill().expect("a command that took too long is killed");
            panic!("kill did not end in {COMMAND_PATIENCE:?}");
        }
        thread::sleep(POLL);
    }
    kill.wait_with_output().expect("kill's output")
}

fn call(arguments: &[&str]) -> String {
    arguments.join("\t")
}

/// The lookup, the removal of the session's container only, and the wrapper still alive when the
/// removal was asked for.
fn lookup_and_removal() -> Vec<String> {
    vec![
        call(&["ps", "--no-trunc", "--format", "{{.ID}}"]),
        call(&[
            "container",
            "inspect",
            "--format",
            INSPECT_FORMAT,
            OTHERS,
            OURS,
        ]),
        call(&["rm", "--force", "--time", "0", OURS]),
        "alive".to_owned(),
    ]
}

#[test]
fn a_cage_session_that_ends_on_sigterm_is_ended_without_podman() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "polite", ENDS_ON_TERM);

    let output = kill(&sandbox, "polite");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "session polite ended\n"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    session.assert_left_with(ENDED_BY_SIGTERM);
    assert!(!sandbox.socket_path("polite").exists());
    assert!(
        !sandbox.a_default_stand_in_ran(),
        "the polite stage ran podman"
    );
}

#[test]
fn the_forced_stage_removes_the_container_of_the_session_before_it_kills() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "stubborn", IGNORES_TERM);
    session.replace_podman(&sandbox, Lookup::Finds, Removal::Succeeds);
    let search_path = search_path(&sandbox);
    let podman = Podman::find(Some(&search_path)).expect("the stand-in podman is found");

    let result = end_quickly(&sandbox, &session, Some(&podman));

    assert!(matches!(result, Ok(Ended::ByForce)), "{result:?}");
    assert_eq!(session.calls(), lookup_and_removal());
    session.assert_left_with(ENDED_BY_SIGKILL);
    assert!(!sandbox.socket_path("stubborn").exists());
}

#[test]
fn kill_finds_podman_on_its_path_and_removes_the_container_before_it_kills() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "stubborn", IGNORES_TERM);
    session.replace_podman(&sandbox, Lookup::Finds, Removal::Succeeds);

    let output = kill(&sandbox, "stubborn");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "session stubborn ended; it was killed after 10 seconds\n"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(session.calls(), lookup_and_removal());
    session.assert_left_with(ENDED_BY_SIGKILL);
    assert!(!sandbox.socket_path("stubborn").exists());
}

#[test]
fn a_container_that_cannot_be_removed_leaves_the_session_running_and_says_why() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "stuck", IGNORES_TERM);
    session.replace_podman(&sandbox, Lookup::Finds, Removal::Fails);
    let search_path = search_path(&sandbox);
    let podman = Podman::find(Some(&search_path)).expect("the stand-in podman is found");

    let result = end_quickly(&sandbox, &session, Some(&podman));

    let Err(EndError::ContainerNotRemoved { name, reason }) = result else {
        panic!("expected the container not to be removed, got {result:?}");
    };
    assert_eq!(name, session.session_name());
    assert!(
        reason.contains(REMOVAL_FAILURE),
        "the reason does not say why: {reason:?}"
    );
    assert_eq!(session.calls(), lookup_and_removal());
    session.assert_running(&sandbox);

    session.end_by_pid(&sandbox);
}

#[test]
fn a_container_that_is_already_gone_does_not_stop_the_forced_stage() {
    for (lookup, removal, calls) in [
        (
            Lookup::FindsNothing,
            Removal::Succeeds,
            vec![call(&["ps", "--no-trunc", "--format", "{{.ID}}"])],
        ),
        (Lookup::Finds, Removal::ContainerGone, lookup_and_removal()),
    ] {
        let sandbox = Sandbox::new();
        let mut session = launch(&sandbox, "vanished", IGNORES_TERM);
        session.replace_podman(&sandbox, lookup, removal);
        let search_path = search_path(&sandbox);
        let podman = Podman::find(Some(&search_path)).expect("the stand-in podman is found");

        let result = end_quickly(&sandbox, &session, Some(&podman));

        assert!(matches!(result, Ok(Ended::ByForce)), "{result:?}");
        assert_eq!(session.calls(), calls);
        session.assert_left_with(ENDED_BY_SIGKILL);
        assert!(!sandbox.socket_path("vanished").exists());
    }
}

#[test]
fn without_podman_the_forced_stage_leaves_the_session_running_and_says_so() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "unreachable", IGNORES_TERM);

    let result = end_quickly(&sandbox, &session, None);

    let Err(EndError::ContainerNotRemoved { name, reason }) = result else {
        panic!("expected the container not to be removed, got {result:?}");
    };
    assert_eq!(name, session.session_name());
    assert!(
        reason.contains("podman was not found on PATH"),
        "the reason does not say podman is missing: {reason:?}"
    );
    session.assert_running(&sandbox);
    assert!(!sandbox.a_default_stand_in_ran(), "podman was run");

    session.end_by_pid(&sandbox);
}
