//! Ending a session from the page, end to end: a real board server, real session hosts running
//! stand-in programs, and a client of the terminal WebSocket in the place of the page. The
//! endpoint ends a session as `session-board kill` does, so a session in a cage has its container
//! removed first, with a stand-in `podman` that records its calls.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::Duration;

use pty::{
    ControlView, LinkedWorld, Location, Lookup, PATIENCE, Removal, Running, Terminal, ViewFrame,
    lookup_and_removal, path_arg, podman_stand_in, report_dir, wait_until,
};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use tempfile::TempDir;

/// The exit status of a launcher whose program was ended by SIGTERM, and by SIGKILL.
const ENDED_BY_SIGTERM: i32 = 143;
const ENDED_BY_SIGKILL: i32 = 137;
/// How long an ending that waits out the grace period may take: the grace period, the wait after
/// the forced stage and some time to start and report.
const FORCED_ENDING: Duration = Duration::from_secs(30);
/// The session id of the session in a cage.
const CAGE_SID: &str = "5e1f0a2c-9b7d-4c3e-8a6f-0d1e2f3a4b5c";

/// Ends on SIGTERM, but only after a second, so a request is answered while the session is still
/// there. The trap is set before `READY`, so a program that said it is ready is ready to be ended.
const SLOW_TO_END: &str =
    "#!/bin/sh\ntrap 'sleep 1; exit 143' TERM\nprintf READY\nwhile :; do sleep 0.05; done\n";
/// What `claude-cage` does in a launched session: it writes its process ID into the directory
/// given as its first argument, reports the session as Claude Code's hook does inside a cage whose
/// wrapper it is, given the session id and the binary to report with, and then ignores SIGTERM, so
/// only the forced stage ends it. The report runs in a process tree of its own, so no `claude` is
/// above it and the lifeline follows `CLAUDE_PID`, this stand-in.
const STUBBORN_IN_CAGE: &str = "#!/bin/sh\n\
    dir=$1\n\
    sid=$2\n\
    binary=$3\n\
    trap '' TERM\n\
    echo $$ >\"$dir/pid\"\n\
    printf '{\"session_id\": \"%s\", \"cwd\": \"%s\"}' \"$sid\" \"$(pwd)\" >\"$dir/input\"\n\
    CLAUDE_PID=$$ AGENT_CAGE=1 AGENT_CAGE_HOST_PID=$$ setsid -f sh -c \
      '\"$1\" register <\"$2/input\" >/dev/null 2>&1; : >\"$2/registered\"' sh \"$binary\" \"$dir\"\n\
    i=0\n\
    while [ ! -e \"$dir/registered\" ] && [ \"$i\" -lt 200 ]; do sleep 0.05; i=$((i + 1)); done\n\
    printf READY\n\
    while :; do sleep 0.05; done\n";

/// The programs the board's launcher script needs, which the server's `PATH` must still find.
const LAUNCHER_TOOLS: [&str; 2] = ["dirname", "readlink"];
/// Where the launcher's tools are, none of which is a `podman`'s place in these tests.
const TOOL_DIRECTORIES: [&str; 2] = ["/usr/bin", "/bin"];

/// A directory with the launcher's tools and no `podman`, to be the server's whole `PATH`.
fn path_without_podman() -> TempDir {
    let directory = TempDir::new().expect("a directory for the tools");
    for tool in LAUNCHER_TOOLS {
        let found = TOOL_DIRECTORIES
            .iter()
            .map(|directory| Path::new(directory).join(tool))
            .find(|candidate| candidate.is_file())
            .unwrap_or_else(|| panic!("the system has no {tool}"));
        symlink(found, directory.path().join(tool)).expect("a link to the tool");
    }
    directory
}

fn ending_path(sid: &str) -> String {
    format!("/api/sessions/{sid}/ending")
}

/// Asks the board to end session `sid`, as the page does.
fn request_ending(world: &LinkedWorld, sid: &str) -> Option<(u16, Value)> {
    world
        .board
        .http("POST", &ending_path(sid), Some(&json!({})))
}

/// What the page is shown of the ending of session `sid`.
fn shown_ending(world: &LinkedWorld, sid: &str) -> Value {
    world.board.page_session(sid)["ending"].clone()
}

/// The `end_requested` events once there are `count` of them, without their times.
fn end_requests(world: &LinkedWorld, count: usize, timeout: Duration) -> Vec<Value> {
    world
        .board
        .wait_for_events("end_requested", count, timeout)
        .into_iter()
        .map(|mut event| {
            event
                .as_object_mut()
                .expect("an event is an object")
                .remove("at");
            event
        })
        .collect()
}

/// A session in a cage, linked to the board, whose program ignores SIGTERM.
struct CageSession {
    name: &'static str,
    reports: TempDir,
    /// The terminal the session was launched on, which stays attached to it.
    _terminal: Terminal,
    launcher: Running,
}

impl CageSession {
    /// Launches the session, and returns once the board shows it controllable and live.
    fn start(world: &LinkedWorld, name: &'static str) -> Self {
        world.sandbox.stand_in("claude-cage", STUBBORN_IN_CAGE);
        let reports = report_dir();
        let binary = world.board.entry();
        let (terminal, launcher) = world.start(
            name,
            Location::Cage,
            reports.path(),
            &[path_arg(reports.path()), CAGE_SID, path_arg(&binary)],
            true,
        );
        wait_until(
            || world.is_controllable_and_live(CAGE_SID),
            PATIENCE,
            "the session in the cage to be controllable and live",
        );
        Self {
            name,
            reports,
            _terminal: terminal,
            launcher,
        }
    }

    /// Makes `podman` the recording stand-in, which answers as asked.
    fn install_podman(&self, world: &LinkedWorld, lookup: Lookup, removal: Removal) {
        world.sandbox.stand_in(
            "podman",
            &podman_stand_in(self.reports.path(), lookup, removal),
        );
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.reports.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Checks that nothing has ended the session: its socket is there and its launcher runs.
    fn assert_running(&mut self, world: &LinkedWorld) {
        assert!(
            world.sandbox.socket_path(self.name).exists(),
            "the session {} is gone",
            self.name
        );
        assert!(
            self.launcher.try_wait().is_none(),
            "the launcher of {} has ended",
            self.name
        );
    }

    /// Ends a session the test left running, by the pid of its program only.
    fn end_by_pid(&mut self) {
        let pid = fs::read_to_string(self.reports.path().join("pid")).expect("the program's pid");
        let pid =
            Pid::from_raw(pid.trim().parse().expect("a process ID")).expect("a process ID above 0");
        kill_process(pid, Signal::KILL).expect("the program is killed");
        assert_eq!(self.launcher.wait().code(), Some(ENDED_BY_SIGKILL));
    }
}

#[test]
fn the_page_ends_a_host_session_as_kill_does_and_answers_before_it_is_gone() {
    let world = LinkedWorld::new();
    let mut session = world.launch("slow", SLOW_TO_END, &[]);
    session.terminal.wait_for(b"READY");
    let mut view = ControlView::connect(world.board.port, &session.sid);
    view.wait_for(|frame| frame.is("responder"));

    let reply = request_ending(&world, &session.sid);

    assert_eq!(reply, Some((200, json!({"ending": {"state": "ending"}}))));
    assert!(
        world.sandbox.socket_path("slow").exists(),
        "the session was gone when the board answered"
    );
    let ended = view.wait_for(|frame| frame.is("ended"));
    assert_eq!(
        ended,
        ViewFrame::Json(json!({"type": "ended", "exitCode": ENDED_BY_SIGTERM}))
    );
    assert_eq!(session.launcher.wait().code(), Some(ENDED_BY_SIGTERM));
    assert!(!world.sandbox.socket_path("slow").exists());
    assert_eq!(
        end_requests(&world, 1, PATIENCE),
        [json!({
            "event": "end_requested",
            "session": session.sid,
            "name": "slow",
            "remote": "127.0.0.1",
            "outcome": "ended",
        })]
    );
}

#[test]
fn the_board_poll_shows_the_session_ending_while_it_ends() {
    let world = LinkedWorld::new();
    let mut session = world.launch("slow", SLOW_TO_END, &[]);
    session.terminal.wait_for(b"READY");
    assert_eq!(shown_ending(&world, &session.sid), Value::Null);

    request_ending(&world, &session.sid);

    assert_eq!(
        shown_ending(&world, &session.sid),
        json!({"state": "ending"})
    );
    assert_eq!(session.launcher.wait().code(), Some(ENDED_BY_SIGTERM));
    wait_until(
        || shown_ending(&world, &session.sid) == json!({"state": "ended"}),
        PATIENCE,
        "the poll to show the session as ended",
    );
}

#[test]
fn a_cage_session_that_ignores_the_polite_stage_has_its_container_removed_before_it_is_killed() {
    let world = LinkedWorld::new();
    let mut session = CageSession::start(&world, "stubborn");
    session.install_podman(&world, Lookup::Finds, Removal::Succeeds);

    let reply = request_ending(&world, CAGE_SID);

    assert_eq!(reply, Some((200, json!({"ending": {"state": "ending"}}))));
    let events = end_requests(&world, 1, FORCED_ENDING);
    assert_eq!(
        events,
        [json!({
            "event": "end_requested",
            "session": CAGE_SID,
            "name": "stubborn",
            "remote": "127.0.0.1",
            "outcome": "killed",
        })]
    );
    assert_eq!(session.calls(), lookup_and_removal());
    assert_eq!(session.launcher.wait().code(), Some(ENDED_BY_SIGKILL));
    assert!(!world.sandbox.socket_path("stubborn").exists());
}

#[test]
fn a_cage_session_cannot_be_forced_without_podman_on_the_servers_path() {
    let no_podman = path_without_podman();
    let world = LinkedWorld::with_env(&[("PATH", path_arg(no_podman.path()))]);
    let mut session = CageSession::start(&world, "stuck");
    let reason = "cannot remove the container of session stuck, so it was left running: podman \
                  was not found on the board server's PATH; end it with session-board kill stuck \
                  in a terminal on the host";

    let reply = request_ending(&world, CAGE_SID);

    assert_eq!(reply, Some((200, json!({"ending": {"state": "ending"}}))));
    wait_until(
        || shown_ending(&world, CAGE_SID) == json!({"state": "failed", "reason": reason}),
        FORCED_ENDING,
        "the poll to show the ending as failed",
    );
    session.assert_running(&world);
    assert_eq!(
        end_requests(&world, 1, PATIENCE),
        [json!({
            "event": "end_requested",
            "session": CAGE_SID,
            "name": "stuck",
            "remote": "127.0.0.1",
            "outcome": "failed",
            "error": reason,
        })]
    );
    assert!(
        world
            .board
            .server_log()
            .contains("cannot end session stuck"),
        "the failure was not logged: {}",
        world.board.server_log()
    );
    assert!(!world.sandbox.a_default_stand_in_ran(), "podman was run");

    session.end_by_pid();
}
