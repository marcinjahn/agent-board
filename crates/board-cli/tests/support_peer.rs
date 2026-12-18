//! The peers and stand-ins of the session-host test support, against the real binary.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::time::Duration;

use board_session_host::Size;
use board_session_host::protocol::{Message, ProtocolError, Role, SessionLocation, ViewerKind};
use pty::{
    ANSWER_PREFIX, ConnectError, FakeSessionHost, Frame, PATIENCE, Peer, RawClient, Running,
    SCREEN_DRAWN, SCREEN_TITLE, SCREEN_WORDS, Sandbox, Terminal, chatty_stand_in, frame_type,
    launch_args, query_stand_in, report_dir, screen_stand_in, size_stand_in, wait_for_line,
    wait_until,
};
use serde_json::json;

const SIZE: Size = Size { cols: 80, rows: 24 };
/// Prints `READY`, then runs until it is ended.
const READY_THEN_SLEEP: &str = "#!/bin/sh\nprintf READY\nexec sleep 30\n";

/// Runs the `claude` stand-in `script` as session `name`, once it has printed `READY`.
fn launch(sandbox: &Sandbox, name: &str, script: &str) -> (Terminal, Running) {
    sandbox.stand_in("claude", script);
    let terminal = Terminal::new(SIZE);
    let launcher = sandbox.start(&terminal, launch_args(name, &[]));
    terminal.wait_for(b"READY");
    (terminal, launcher)
}

fn assert_session_information_comes_first(role: Role) {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "first", READY_THEN_SLEEP);

    let info = Peer::connect(&sandbox, "first", role).info();

    assert_eq!(info.name, "first");
    assert_eq!(info.location, SessionLocation::Host);
    assert_eq!(info.size, SIZE);
    assert!(info.program_pid > 0);
    assert_eq!(info.viewers.len(), 1);
    assert_eq!(info.viewers[0].id, 0);
    assert_eq!(info.viewers[0].kind, ViewerKind::Desktop);
    assert!(info.viewers[0].launching);
}

#[test]
fn a_desktop_viewer_gets_the_session_information_first() {
    assert_session_information_comes_first(Role::DesktopViewer);
}

#[test]
fn a_server_gets_the_session_information_first() {
    assert_session_information_comes_first(Role::Server);
}

#[test]
fn a_listing_gets_the_session_information_first() {
    assert_session_information_comes_first(Role::Listing);
}

#[test]
fn a_detach_client_gets_the_session_information_first() {
    assert_session_information_comes_first(Role::Detach);
}

#[test]
fn a_server_that_joins_becomes_a_browser_viewer_that_gets_the_session_size() {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "browser", READY_THEN_SLEEP);
    let mut server = Peer::connect(&sandbox, "browser", Role::Server);
    server.info();

    server.join();

    let size = server.wait_for(|message| matches!(message, Message::Size(_)), PATIENCE);
    assert_eq!(size, Message::Size(SIZE));
}

#[test]
fn a_refused_peer_is_told_why_and_the_connection_closes() {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "refused", READY_THEN_SLEEP);
    let mut peer = Peer::connect(&sandbox, "refused", Role::Unknown);

    let messages = peer.wait_for_close();

    assert!(
        messages.contains(&Message::Refused {
            reason: "unknown role".to_owned()
        }),
        "{messages:?}"
    );
}

#[test]
fn a_raw_client_writes_and_reads_frames_of_any_type() {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "raw", READY_THEN_SLEEP);
    let mut client = RawClient::connect(&sandbox, "raw");

    client.write_frame(60_000, b"from a later version");
    client.write_hello(&[1, 9], "listing");

    let hello = client.read_frame_of_type(frame_type::HELLO);
    assert_eq!(
        hello.json(),
        json!({ "versions": [1], "role": "session-host" })
    );
    let info = client.read_frame_of_type(frame_type::SESSION_INFO);
    assert_eq!(info.json()["name"], "raw");
    assert_eq!(client.wait_for_close(), Vec::<Frame>::new());
}

#[test]
fn a_fake_session_host_answers_with_the_versions_it_was_given() {
    let sandbox = Sandbox::new();
    let fake = FakeSessionHost::start(&sandbox, "other", &[7, 9]);

    let error = Peer::try_connect(&sandbox, "other", Role::Listing)
        .err()
        .expect("no common version");

    assert!(
        matches!(
            &error,
            ConnectError::Handshake(ProtocolError::NoCommonVersion { theirs, .. })
                if theirs == &[7, 9]
        ),
        "{error:?}"
    );
    fake.stop();
}

#[test]
fn a_fake_session_host_holds_its_name_until_it_is_stopped() {
    let sandbox = Sandbox::new();
    let directory = sandbox.socket_directory();
    let name = "held".parse().expect("a session name");
    let fake = FakeSessionHost::start(&sandbox, "held", &[7]);

    assert!(
        !directory
            .remove_if_leftover(&name)
            .expect("the name's state")
    );
    assert!(sandbox.socket_path("held").exists());
    fake.stop();

    assert!(!sandbox.socket_path("held").exists());
    assert!(directory.claim(&name).is_ok());
}

#[test]
fn a_fake_session_host_that_shares_a_version_lets_a_peer_through_and_then_closes() {
    let sandbox = Sandbox::new();
    let _fake = FakeSessionHost::start(&sandbox, "shared", &[1, 2]);

    let mut peer = Peer::connect(&sandbox, "shared", Role::Listing);

    assert_eq!(peer.wait_for_close(), Vec::<Message>::new());
}

#[test]
fn the_query_stand_in_reports_each_answer_its_terminal_gives() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("answers");
    let (terminal, mut launcher) = launch(&sandbox, "query", &query_stand_in(&report));
    terminal.wait_for(b"READY\x1b[c");

    terminal.write(b"\x1b[?62;c");
    wait_for_line(&report, &format!("{ANSWER_PREFIX}1b5b3f36323b63"));
    terminal.write(b"again\r");
    terminal.wait_for(b"READY\x1b[c\x1b[c");
    terminal.write(b"\x1b[?1;2c");
    wait_for_line(&report, &format!("{ANSWER_PREFIX}1b5b3f313b3263"));
    terminal.write(b"quit\r");

    assert_eq!(launcher.wait().code(), Some(0));
}

#[test]
fn the_screen_stand_in_draws_its_screen_and_reports_what_it_is_sent() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    sandbox.stand_in("claude", &screen_stand_in(&report));
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("screen", &[]));

    let shown = terminal.wait_for(SCREEN_DRAWN.as_bytes());

    for sequence in ["\x1b[?1049h", "\x1b[?2004h", "\x1b[?1002h", "\x1b[?1006h"] {
        assert!(pty::contains(&shown, sequence.as_bytes()), "{sequence:?}");
    }
    assert!(pty::contains(
        &shown,
        format!("\x1b]2;{SCREEN_TITLE}\x07").as_bytes()
    ));
    for (row, column, text) in SCREEN_WORDS {
        assert!(
            pty::contains(&shown, format!("\x1b[{row};{column}H{text}").as_bytes()),
            "{text}"
        );
    }
    let typed = b"\x1b[200~pasted\x1b[201~ and quit";
    terminal.write(typed);
    assert_eq!(launcher.wait().code(), Some(0));
    assert_eq!(fs::read(&report).expect("the report"), typed);
}

#[test]
fn the_size_stand_in_reports_each_size_it_is_told_about() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("sizes");
    let (terminal, _launcher) = launch(&sandbox, "sizes", &size_stand_in(&report));

    terminal.set_size(Size {
        cols: 120,
        rows: 40,
    });

    wait_for_line(&report, "40 120");
}

#[test]
fn the_chatty_stand_in_streams_when_told_to_and_a_peer_that_stops_reading_gets_it_later() {
    const LINES: usize = 200;
    const LINE: usize = 1024;
    let sandbox = Sandbox::new();
    let (terminal, mut launcher) = launch(&sandbox, "chatty", &chatty_stand_in(LINE, LINES));
    let mut browser = Peer::connect(&sandbox, "chatty", Role::Server);
    browser.join();
    browser.wait_for(
        |message| matches!(message, Message::Responder { .. }),
        PATIENCE,
    );

    browser.stop_reading();
    terminal.write(b"go\n");
    terminal.wait_for(b"DONE");
    assert!(browser.next(Duration::from_millis(300)).is_none());
    browser.resume_reading();

    let output = browser.wait_for_output(b"DONE");
    assert!(output.len() >= LINES * LINE, "{} bytes", output.len());
    terminal.write(b"\n");
    assert_eq!(launcher.wait().code(), Some(0));
    browser.wait_for(
        |message| matches!(message, Message::Exit { exit_code: 0 }),
        PATIENCE,
    );
    wait_until(
        || !sandbox.socket_path("chatty").exists(),
        PATIENCE,
        "the control socket to be removed",
    );
}
