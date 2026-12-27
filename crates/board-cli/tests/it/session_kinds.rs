//! Session hosts and clients of builds that know other session kinds than this one, or none.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::process::Stdio;

use board_session_host::Size;
use board_session_host::protocol::{SessionLocation, ViewerInfo};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::pty::{
    FakeSessionHost, PATIENCE, Running, Sandbox, Terminal, kind_listed, launch_args, path_arg,
    report_dir, session_info_on_the_wire, wait_for_line, wait_until,
};

const SIZE: Size = Size { cols: 80, rows: 24 };
/// Prints `READY`, and exits 0 at the first signal to end, whose name it writes to `signal` in the
/// directory given as its first argument.
const REPORTS_ITS_SIGNAL: &str = "#!/bin/sh\n\
    trap 'echo TERM >\"$1/signal\"; exit 0' TERM\n\
    trap 'echo HUP >\"$1/signal\"; exit 0' HUP\n\
    printf READY\n\
    while [ -d \"$1\" ]; do sleep 0.05; done\n";

/// Session information as a client reads it that knows no kinds.
#[derive(Debug, PartialEq, Deserialize)]
struct InfoWithoutKind {
    name: String,
    location: SessionLocation,
    directory: String,
    program_pid: u32,
    session_host_pids: Vec<u32>,
    size: Size,
    viewers: Vec<ViewerInfo>,
    size_owner: Option<u64>,
    #[serde(default)]
    takes_deliveries: bool,
}

/// Runs a session whose session host tells its information as `reworded` makes it, and asserts
/// that `list` shows the session as `kind` and that `kill` ends its program with SIGTERM.
#[track_caller]
fn assert_listed_and_ended_with_sigterm(reworded: impl Fn(&mut Value), kind: &str) {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", REPORTS_ITS_SIGNAL);
    let reports = report_dir();
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("api", &[path_arg(reports.path())]));
    terminal.wait_for(b"READY");
    let mut info = session_info_on_the_wire(&sandbox, "api");
    reworded(&mut info);
    let host = FakeSessionHost::telling_in_place_of(&sandbox, "api", info);

    assert_eq!(kind_listed(&sandbox, "api"), kind);
    let killed = sandbox
        .command(["kill", "api"])
        .output()
        .expect("kill runs");

    assert_eq!(killed.status.code(), Some(0), "{killed:?}");
    wait_for_line(&reports.path().join("signal"), "TERM");
    assert_eq!(launcher.wait().code(), Some(0));
    host.stop();
}

#[test]
fn a_session_host_that_tells_no_kind_runs_a_claude_session() {
    assert_listed_and_ended_with_sigterm(
        |info| {
            let fields = info.as_object_mut().expect("the information is an object");
            assert_eq!(fields.remove("kind"), Some(json!("claude")));
        },
        "claude",
    );
}

#[test]
fn a_session_of_an_unknown_kind_is_listed_as_unknown_and_ended_as_a_claude_session_is() {
    assert_listed_and_ended_with_sigterm(|info| info["kind"] = json!("later"), "unknown");
}

#[test]
fn a_client_that_knows_no_kind_reads_the_information_of_either() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", REPORTS_ITS_SIGNAL);
    sandbox.stand_in("stand-in-shell", REPORTS_ITS_SIGNAL);
    let reports = report_dir();
    let program_args = [path_arg(reports.path())];
    let terminal = Terminal::new(SIZE);
    let _session = sandbox.start(&terminal, launch_args("api", &program_args));
    let mut launch_shell = sandbox.command(["launch-shell", "--name", "shell", "--"]);
    launch_shell
        .arg("stand-in-shell")
        .args(program_args)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _shell = Running::spawn(launch_shell);

    for (name, kind) in [("api", "claude"), ("shell", "shell")] {
        wait_until(
            || sandbox.socket_path(name).exists(),
            PATIENCE,
            "the session host to answer",
        );
        let info = session_info_on_the_wire(&sandbox, name);

        assert_eq!(info["kind"], kind);
        let read: InfoWithoutKind = serde_json::from_value(info).expect("the information is read");
        assert_eq!(read.name, name);
    }
}
