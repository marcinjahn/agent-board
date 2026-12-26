//! The edges of a starting session, end to end: what stops a session host the board started from
//! being one, what does not, and who may ask for it by its name.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};

use crate::common::Board;
use crate::pty::{
    ASKED_SESSION_ID, Asking, ControlView, FakeSessionHost, PATIENCE, Peer, QUESTION,
};
use crate::pty::{Spawning, Starting, WindowOpening, board_state, ending_by_name, host_request};
use crate::pty::{terminal_by_name, wait_until};
use board_session_host::protocol::Role;
use serde_json::{Value, json};

/// Asserts that the terminal and the ending by `name` answer as paths the board does not serve.
fn assert_nothing_by_name(board: &Board, name: &str) {
    let opened = ControlView::try_connect_path(board.port, &terminal_by_name(name))
        .err()
        .expect("the name has no terminal");
    let ended = board.http("POST", &ending_by_name(name), Some(&json!({})));

    assert_eq!(
        (opened.status, opened.json()),
        (
            404,
            json!({"error": format!("nothing at GET /api/start/{name}/terminal")})
        )
    );
    assert_eq!(
        ended,
        Some((
            404,
            json!({"error": format!("nothing at POST /api/start/{name}/ending")})
        ))
    );
}

/// Takes the lifeline of session `sid`, which makes it live for as long as the file is held.
fn hold_lifeline(board: &Board, sid: &str) -> File {
    let lifelines = board.state_file("lifelines");
    fs::create_dir_all(&lifelines).expect("the lifelines directory");
    let lifeline = File::create(lifelines.join(sid)).expect("the lifeline");
    lifeline.lock().expect("nobody holds the lifeline");
    lifeline
}

fn session_of(board_state: &Value, sid: &str) -> Value {
    board_state["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|session| session["id"] == sid)
        .cloned()
        .unwrap_or_else(|| panic!("no session {sid} in {board_state}"))
}

#[test]
fn a_registration_report_ends_the_start_only_once_the_sessions_lifeline_is_held() {
    let asking = Asking::start();
    let sandbox = &asking.starting.desktop.sandbox;
    let info = Peer::connect(sandbox, &asking.name, Role::Listing).info();

    // The report alone, without the lifeline that the session's hook starts after it.
    asking.board().api(
        "POST",
        &format!("sessions/{ASKED_SESSION_ID}/registration"),
        Some(&json!({"hostPid": info.program_pid, "cwd": asking.directory})),
    );

    let board = board_state(asking.board());
    assert_eq!(session_of(&board, ASKED_SESSION_ID)["live"], false);
    assert_eq!(board["starting"], asking.listed_as_starting());
    assert_eq!(asking.lookup()["sid"], Value::Null);
    asking.open_by_name();

    let _lifeline = hold_lifeline(asking.board(), ASKED_SESSION_ID);

    assert_eq!(board_state(asking.board())["starting"], json!([]));
    let refused =
        ControlView::try_connect_path(asking.board().port, &terminal_by_name(&asking.name))
            .err()
            .expect("a registered session has no terminal by name");
    assert_eq!(
        (refused.status, refused.json()),
        (
            409,
            json!({"error": "this session has registered", "sid": ASKED_SESSION_ID})
        )
    );
}

#[test]
fn a_session_launched_at_the_desk_under_the_name_of_an_ended_start_is_not_reached_by_name() {
    let asking = Asking::start();
    asking.open_by_name().send_input(b"n");
    asking.wait_until_the_session_host_is_gone();

    // Nothing has asked for the board since, so the start is still remembered.
    let (terminal, mut launcher) = asking
        .starting
        .launch_at_desk(&asking.name, asking.directory.as_ref());
    terminal.wait_for(QUESTION.as_bytes());

    assert_eq!(board_state(asking.board())["starting"], json!([]));
    assert_nothing_by_name(asking.board(), &asking.name);
    terminal.write(b"z");
    terminal.wait_for(b"heard:7a");
    assert_eq!(asking.keys(), "7a\n");
    assert_eq!(launcher.try_wait(), None);
}

#[test]
fn a_start_that_fails_after_its_wait_is_not_remembered_though_its_session_host_runs() {
    let starting = Starting::new(&[]);
    starting.ask_before_registering(ASKED_SESSION_ID);
    starting.desktop.next_spawn(Spawning {
        window: WindowOpening::Never,
        ..Spawning::default()
    });
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start_slowly(&host_request(&directory));

    assert_eq!(
        reply,
        (
            503,
            json!({"error": "the session's window did not appear within 15 seconds"})
        )
    );
    wait_until(
        || starting.keys_record().exists(),
        PATIENCE,
        "the program to run",
    );
    assert_eq!(board_state(&starting.board)["starting"], json!([]));
    assert_nothing_by_name(&starting.board, "harbor-app");
    assert!(starting.desktop.sandbox.socket_path("harbor-app").exists());
}

#[test]
fn a_restarted_server_has_forgotten_the_start_and_leaves_its_session_host_running() {
    let asking = Asking::start();
    let mut view = asking.open_by_name();

    asking.board().api("POST", "shutdown", None);

    assert_eq!(view.wait_for_close(), Some(1001));
    asking.board().stop_serving();
    asking.board().start_serving();
    assert_eq!(board_state(asking.board())["starting"], json!([]));
    assert_nothing_by_name(asking.board(), &asking.name);
    let listed = asking
        .starting
        .desktop
        .sandbox
        .command(["list"])
        .output()
        .expect("list runs");
    assert!(
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .any(|line| line.split_whitespace().next() == Some(asking.name.as_str())),
        "{listed:?}"
    );
    assert_eq!(asking.keys(), "");
}

#[test]
fn a_starting_session_whose_session_host_drops_the_connection_is_unavailable() {
    let asking = Asking::start();
    let sandbox = &asking.starting.desktop.sandbox;
    let info = Peer::connect(sandbox, &asking.name, Role::Listing).info();
    let killed = sandbox
        .command(["kill", &asking.name])
        .output()
        .expect("kill runs");
    assert!(killed.status.success(), "{killed:?}");
    asking.wait_until_the_session_host_is_gone();
    // It announces the identity that was started, so the start is still a starting session.
    let _host = FakeSessionHost::answering_listings(sandbox, info);

    let refused =
        ControlView::try_connect_path(asking.board().port, &terminal_by_name(&asking.name))
            .err()
            .expect("the session host takes no connection");

    assert_eq!(
        (refused.status, refused.json()),
        (503, json!({"error": "the session does not answer"}))
    );
    assert_eq!(
        board_state(asking.board())["starting"],
        asking.listed_as_starting()
    );
}

#[test]
fn a_name_that_is_invalid_or_was_never_started_has_nothing_by_name() {
    let board = Board::serving();

    for name in ["..", &"a".repeat(65), "harbor"] {
        assert_nothing_by_name(&board, name);
    }
}

#[test]
fn only_a_page_of_the_board_itself_reaches_a_starting_session_by_name() {
    let asking = Asking::start();
    let port = asking.board().port;
    let path = terminal_by_name(&asking.name);
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let foreign_host = format!("harbor.example:{port}");

    let refused = |host: &str, origin: Option<&str>| {
        let refused = ControlView::try_connect_at(port, &path, host, origin)
            .err()
            .expect("the terminal is refused");
        (refused.status, refused.json())
    };
    let wrong_host = json!({"error": "open the board at http://127.0.0.1"});
    let wrong_origin = json!({"error": "this page may not open the terminal"});

    assert_eq!(
        refused(&foreign_host, Some(&origin)),
        (403, wrong_host.clone())
    );
    assert_eq!(refused(&host, None), (403, wrong_origin.clone()));
    assert_eq!(
        refused(&host, Some("http://harbor.example")),
        (403, wrong_origin)
    );
    assert_eq!(
        asking
            .board()
            .http_raw("GET", &path, &[("Origin", &origin)], ""),
        Some((400, json!({"error": "expected a WebSocket upgrade"})))
    );
    assert_eq!(
        asking.board().http_raw(
            "POST",
            &ending_by_name(&asking.name),
            &[
                ("Host", &foreign_host),
                ("Content-Type", "application/json")
            ],
            "{}"
        ),
        Some((403, wrong_host))
    );
    // Nothing was ended: the session still answers its own page.
    asking.open_by_name();
}
