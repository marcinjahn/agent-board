//! The check that no session runs, against stand-in session hosts in each state `list` shows.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::os::unix::net::UnixListener;

use board_cli::running_sessions::{SessionsNotEnded, require_none};
use board_session_host::Size;
use board_session_host::protocol::{SessionInfo, SessionKind, SessionLocation};
use board_session_host::socket_dir::SessionName;

use crate::pty::{FakeSessionHost, Sandbox};

/// What the check says about `sandbox`'s only session, named `api`, without the parts every
/// refusal has.
#[track_caller]
fn state_in_the_refusal(sandbox: &Sandbox) -> String {
    let refusal = require_none(&sandbox.socket_directory())
        .expect_err("a session runs")
        .to_string();
    refusal
        .strip_prefix("sessions or shells are still running, so nothing was changed:\n  api: ")
        .and_then(|rest| {
            rest.strip_suffix(
                "\nEnd each with `agent-board kill <name>`; one that does not answer with \
                 `agent-board kill --force <name>`.",
            )
        })
        .unwrap_or_else(|| panic!("an unexpected refusal: {refusal}"))
        .to_owned()
}

/// A session host of `sandbox` that says it runs a `kind` in `/work/api`.
fn running(sandbox: &Sandbox, kind: SessionKind) -> FakeSessionHost {
    FakeSessionHost::answering_listings(
        sandbox,
        SessionInfo {
            name: "api".to_owned(),
            kind,
            location: SessionLocation::Host,
            directory: "/work/api".to_owned(),
            program_pid: 1,
            session_host_pids: Vec::new(),
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: false,
            resumed_start: None,
        },
    )
}

#[test]
fn a_running_session_refuses() {
    let sandbox = Sandbox::new();
    let _session = running(&sandbox, SessionKind::Claude);

    assert_eq!(
        state_in_the_refusal(&sandbox),
        "Claude session running in /work/api"
    );
}

#[test]
fn a_running_shell_refuses_and_is_named_as_one() {
    let sandbox = Sandbox::new();
    let _shell = running(&sandbox, SessionKind::Shell);

    assert_eq!(state_in_the_refusal(&sandbox), "shell running in /work/api");
}

#[test]
fn a_session_of_no_common_protocol_version_refuses() {
    let sandbox = Sandbox::new();
    let _session = FakeSessionHost::start(&sandbox, "api", &[0]);

    let state = state_in_the_refusal(&sandbox);

    assert!(state.starts_with("cannot be reached: "), "{state}");
}

#[test]
fn a_session_host_that_cannot_be_read_refuses() {
    let sandbox = Sandbox::new();
    let _session = FakeSessionHost::start(&sandbox, "api", &[1]);

    let state = state_in_the_refusal(&sandbox);

    assert!(state.starts_with("cannot be read: "), "{state}");
}

#[test]
fn a_silent_session_host_refuses() {
    let sandbox = Sandbox::new();
    let directory = sandbox.socket_directory();
    directory.ensure().expect("the socket directory");
    let name: SessionName = "api".parse().expect("a valid name");
    let claim = directory.claim(&name).expect("the name is free");
    let _never_accepts = UnixListener::bind(directory.socket_path(&name)).expect("a socket");

    assert_eq!(state_in_the_refusal(&sandbox), "not answering");

    claim.release().expect("the name is given up");
}

#[test]
fn a_leftover_of_a_dead_session_host_does_not_refuse() {
    let sandbox = Sandbox::new();
    let directory = sandbox.socket_directory();
    directory.ensure().expect("the socket directory");
    drop(UnixListener::bind(sandbox.socket_path("api")).expect("a socket"));

    require_none(&directory).expect("no session runs");
}

#[test]
fn a_missing_socket_directory_holds_no_session() {
    let sandbox = Sandbox::new();

    require_none(&sandbox.socket_directory()).expect("no session runs");

    assert!(!sandbox.socket_dir().exists());
}

#[test]
fn a_socket_directory_that_cannot_be_read_refuses_with_the_reason() {
    let sandbox = Sandbox::new();
    fs::write(sandbox.socket_dir(), "").expect("a file where the directory belongs");

    let error = require_none(&sandbox.socket_directory()).expect_err("nothing can be told");

    assert!(matches!(error, SessionsNotEnded::Unknown(_)), "{error}");
    let refusal = error.to_string();
    assert!(
        refusal.starts_with("cannot tell whether sessions are running, so nothing was changed: "),
        "{refusal}"
    );
}
