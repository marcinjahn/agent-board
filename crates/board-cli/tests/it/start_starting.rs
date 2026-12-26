//! A starting session, end to end: a real board server, a real session host started through the
//! stand-in desktop, and a stand-in for Claude Code that asks a question before it reports itself.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use crate::common::Board;
use crate::pty::{
    self, ASKED_SESSION_ID, Asking, ControlView, PATIENCE, board_state, ending_by_name,
};
use crate::pty::{terminal_by_name, wait_for_line};
use serde_json::json;

/// How often the page is made to poll in a test that waits for nothing to happen.
const POLLS: usize = 5;
const POLL_INTERVAL: Duration = Duration::from_millis(200);
/// Past the 5 seconds a session host waits before it hands over the size of a page that has gone.
const AFTER_THE_HAND_OVER_WAIT: Duration = Duration::from_millis(6500);

/// Reads what the page is sent for `duration`, which also keeps its connection alive.
fn read_for(view: &mut ControlView, duration: Duration) {
    let deadline = Instant::now() + duration;
    while view
        .next(deadline.saturating_duration_since(Instant::now()))
        .is_some()
    {}
}

#[test]
fn a_starting_session_is_answered_over_its_terminal_by_name_and_followed_once_it_registers() {
    let asking = Asking::start();
    let board = board_state(asking.board());
    assert_eq!(board["starting"], asking.listed_as_starting());
    assert_eq!(board["sessions"], json!([]));

    let mut view = asking.open_by_name();
    for _ in 0..POLLS {
        assert_eq!(
            board_state(asking.board())["starting"],
            asking.listed_as_starting()
        );
        assert_eq!(
            asking.lookup(),
            json!({"sid": null, "directory": null, "running": true})
        );
        thread::sleep(POLL_INTERVAL);
    }
    assert_eq!(asking.keys(), "", "something was sent to the program");

    view.send_input(b"y");
    view.wait_for_bytes(b"REGISTERED");
    asking.wait_until_live();

    assert_eq!(asking.keys(), "79\n");
    assert_eq!(board_state(asking.board())["starting"], json!([]));
    assert_eq!(
        asking.lookup(),
        json!({"sid": ASKED_SESSION_ID, "directory": asking.directory, "running": true})
    );
    view.send_input(b"z");
    view.wait_for_bytes(b"heard:7a");

    let refused =
        ControlView::try_connect_path(asking.board().port, &terminal_by_name(&asking.name))
            .err()
            .expect("a registered session has no terminal by name");
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert_eq!(
        refused.json(),
        json!({"error": "this session has registered", "sid": ASKED_SESSION_ID})
    );
}

#[test]
fn a_program_that_ends_before_it_registers_ends_its_terminal_by_name() {
    let asking = Asking::start();
    let mut view = asking.open_by_name();

    view.send_input(b"n");

    let ended = view.wait_for(|frame| frame.is("ended"));
    assert_eq!(
        ended,
        pty::ViewFrame::Json(json!({"type": "ended", "exitCode": 3}))
    );
    asking.wait_until_the_session_host_is_gone();
    assert_eq!(board_state(asking.board())["starting"], json!([]));
    assert_eq!(asking.lookup()["running"], false);
}

#[test]
fn a_starting_session_is_ended_by_its_name() {
    let asking = Asking::start();

    let reply = asking
        .board()
        .http("POST", &ending_by_name(&asking.name), Some(&json!({})))
        .expect("the board answers");

    assert_eq!(reply, (200, json!({"ending": {"state": "ending"}})));
    asking.wait_until_the_session_host_is_gone();
    assert_eq!(board_state(asking.board())["starting"], json!([]));
    let mut events = asking.board().wait_for_events("end_requested", 1, PATIENCE);
    for event in &mut events {
        event
            .as_object_mut()
            .expect("an event is an object")
            .remove("at");
    }
    assert_eq!(
        events,
        [json!({
            "event": "end_requested",
            "name": asking.name,
            "remote": "127.0.0.1",
            "outcome": "ended",
        })]
    );
}

#[test]
fn replacing_the_terminal_by_name_with_the_one_by_sid_leaves_the_size_alone() {
    let asking = Asking::start();
    let sizes = asking.starting.sizes_record();
    let mut by_name = asking.open_by_name();
    by_name.send_fit(71, 19);
    by_name.wait_for(|frame| frame.is_responder(true));
    wait_for_line(&sizes, "19 71");
    by_name.send_input(b"y");
    by_name.wait_for_bytes(b"REGISTERED");
    asking.wait_until_live();

    let mut by_sid = ControlView::connect(asking.board().port, ASKED_SESSION_ID);
    by_sid.send_fit(71, 19);
    by_sid.wait_for(|frame| frame.is_responder(true));
    by_name.close();
    read_for(&mut by_sid, AFTER_THE_HAND_OVER_WAIT);

    assert_eq!(
        fs::read_to_string(&sizes).expect("the record of the sizes"),
        "19 71\n"
    );
    // The program still reports a change, so the record above is not silent for want of one.
    by_sid.send_fit(75, 21);
    wait_for_line(&sizes, "21 75");
}

#[test]
fn an_invalid_name_is_a_bad_request_to_look_up_and_an_unknown_path_to_open_or_end() {
    let board = Board::serving();
    let name = "-harbor";

    let lookup = board.http("GET", &format!("/api/start/{name}"), None);
    let opened = ControlView::try_connect_path(board.port, &terminal_by_name(name))
        .err()
        .expect("an invalid name has no terminal");
    let ended = board.http("POST", &ending_by_name(name), Some(&json!({})));

    assert_eq!(
        lookup,
        Some((
            400,
            json!({"error": "a session name cannot start with '.' or '-'"})
        ))
    );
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
