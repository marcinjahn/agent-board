#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;

use axum::http::StatusCode;
use board_core::json::to_file_text;
use common::Harness;
use serde_json::{Value, json};

/// The process id of this test, which runs under no session host.
fn own_pid() -> u32 {
    std::process::id()
}

fn report() -> Value {
    json!({"hostPid": own_pid(), "cwd": "/home/user/code/api"})
}

fn linked_board() -> Value {
    json!({
        "version": 1,
        "seq": 3,
        "session": {"title": "Work", "archived": false},
        "link": {"name": "api", "programPid": 48211, "location": "host", "cwd": "/home/user/code/api"},
        "items": {"todo": {"kind": "action", "status": "open", "title": "T", "seq": 2}},
        "deliveries": {},
        "extra": {"kept": true},
    })
}

fn board_text(board: &Harness, sid: &str) -> String {
    fs::read_to_string(board.path(&format!("boards/{sid}.json"))).expect("board file")
}

#[tokio::test]
async fn without_a_control_socket_directory_a_report_is_not_controllable_and_creates_no_board() {
    let board = Harness::new();
    let reply = board
        .post("/api/sessions/unknown/registration", &report())
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json(), json!({"controllable": false}));
    assert!(!board.path("boards/unknown.json").exists());
}

#[tokio::test]
async fn with_no_session_host_listening_a_report_is_not_controllable_and_creates_no_board() {
    let sockets = tempfile::tempdir().expect("a control-socket directory");
    let path = sockets.path().to_owned();
    let board = Harness::with_config(|config| config.control_sockets = Some(path));
    let reply = board
        .post("/api/sessions/unknown/registration", &report())
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json(), json!({"controllable": false}));
    assert!(!board.path("boards/unknown.json").exists());
}

#[tokio::test]
async fn a_report_with_a_bad_body_is_a_400() {
    let board = Harness::new();
    for (body, message) in [
        (
            json!({"cwd": "/work"}),
            "hostPid must be a positive whole number",
        ),
        (
            json!({"hostPid": 0, "cwd": "/work"}),
            "hostPid must be a positive whole number",
        ),
        (
            json!({"hostPid": "12", "cwd": "/work"}),
            "hostPid must be a positive whole number",
        ),
        (json!({"hostPid": 12}), "cwd must be a non-empty string"),
        (
            json!({"hostPid": 12, "cwd": ""}),
            "cwd must be a non-empty string",
        ),
    ] {
        let reply = board.post("/api/sessions/s/registration", &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(reply.error(), message, "{body}");
    }
    assert!(!board.path("boards/s.json").exists());
}

#[tokio::test]
async fn a_report_outside_every_session_host_removes_only_the_link() {
    let board = Harness::new();
    board.write_board("s", &linked_board());
    let reply = board.post("/api/sessions/s/registration", &report()).await;
    assert_eq!(reply.json(), json!({"controllable": false}));

    let written = board.read_board("s");
    let seq = written["seq"].as_i64().expect("a numbered board");
    assert!(seq > 3, "{seq}");
    let mut expected = linked_board();
    let fields = expected.as_object_mut().expect("an object");
    fields.shift_remove("link");
    fields.insert("seq".to_owned(), seq.into());
    assert_eq!(board_text(&board, "s"), to_file_text(&expected));
}

#[tokio::test]
async fn a_report_outside_every_session_host_leaves_an_unlinked_board_as_it_was() {
    let board = Harness::new();
    let mut unlinked = linked_board();
    unlinked
        .as_object_mut()
        .expect("an object")
        .shift_remove("link");
    board.write_board("s", &unlinked);
    let before = board_text(&board, "s");
    let reply = board.post("/api/sessions/s/registration", &report()).await;
    assert_eq!(reply.json(), json!({"controllable": false}));
    assert_eq!(board_text(&board, "s"), before);
}

#[tokio::test]
async fn a_report_for_an_invalid_session_id_is_a_404() {
    let board = Harness::new();
    let reply = board
        .post("/api/sessions/s%20x/registration", &report())
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(
        reply.error(),
        "nothing at POST /api/sessions/s%20x/registration"
    );
}
