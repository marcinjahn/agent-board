#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;

use crate::common::Harness;
use crate::session_events::{Hosted, linked};
use axum::http::StatusCode;
use board_core::json::to_file_text;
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
        (
            json!({"hostPid": 12, "cwd": "/work", "again": "yes"}),
            "again must be true or false",
        ),
    ] {
        let reply = board.post("/api/sessions/s/registration", &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(reply.error(), message, "{body}");
    }
    assert!(!board.path("boards/s.json").exists());
}

/// Writes a linked board of session `sid` whose title keeps it when it loses the link.
fn write_titled(hosted: &Hosted, sid: &str) {
    let board = linked(&json!({"title": sid, "archived": false}), &json!({}));
    hosted.board.write_board(sid, &board);
}

/// The outcome of every report in the event log, and whether it was a repeated one.
fn outcomes(board: &Harness) -> Vec<(Value, Value)> {
    board
        .events()
        .iter()
        .filter(|entry| entry["event"] == "registration")
        .map(|entry| (entry["outcome"].clone(), entry["again"].clone()))
        .collect()
}

#[tokio::test]
async fn a_repeated_report_changes_nothing_once_another_board_holds_the_link() {
    let hosted = Hosted::new();
    write_titled(&hosted, "old");
    hosted.register("new").await;
    let before = (
        board_text(&hosted.board, "old"),
        board_text(&hosted.board, "new"),
    );

    let reply = hosted.report_again("old").await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json(), json!({"controllable": false}));
    let after = (
        board_text(&hosted.board, "old"),
        board_text(&hosted.board, "new"),
    );
    assert_eq!(after, before);
    let mut last = hosted.board.events().pop().expect("an entry");
    last.as_object_mut().expect("an entry").remove("at");
    assert_eq!(
        last,
        json!({
            "event": "registration",
            "session": "old",
            "pid": own_pid(),
            "again": true,
            "name": "work",
            "location": "cage",
            "program_pid": own_pid(),
            "outcome": "superseded",
        })
    );
    let shown = hosted.board.get("/api/board").await.json();
    assert_eq!(shown["moved"], json!({"old": "new"}));
}

#[tokio::test]
async fn a_registration_takes_the_link_that_a_repeated_report_of_the_old_id_took_before_it() {
    let hosted = Hosted::new();
    let mut unlinked = linked(&json!({"title": "old", "archived": false}), &json!({}));
    unlinked.as_object_mut().expect("an object").remove("link");
    hosted.board.write_board("old", &unlinked);
    let reply = hosted.report_again("old").await;
    assert_eq!(reply.json(), json!({"controllable": true}));
    assert_eq!(hosted.board.read_board("old")["link"]["name"], "work");

    hosted.register("new").await;

    assert_eq!(hosted.board.read_board("old").get("link"), None);
    assert_eq!(hosted.board.read_board("new")["link"]["name"], "work");
    assert_eq!(
        outcomes(&hosted.board),
        [
            (json!("linked"), json!(true)),
            (json!("linked"), Value::Null)
        ]
    );
}

#[tokio::test]
async fn a_repeated_report_with_the_link_the_board_has_saves_and_releases_nothing() {
    let hosted = Hosted::new();
    hosted.register("s").await;
    // Written by hand in another layout, which any save would undo.
    let stored = format!("{}\n\n", hosted.board.read_board("s"));
    hosted.board.write_board_text("s", &stored);

    let reply = hosted.report_again("s").await;

    assert_eq!(reply.json(), json!({"controllable": true}));
    assert_eq!(board_text(&hosted.board, "s"), stored);
    let last = hosted.board.events().pop().expect("an entry");
    assert_eq!(last["outcome"], "linked");
    assert_eq!(last.get("released"), None);
}

#[tokio::test]
async fn a_late_registration_report_and_the_repeated_one_at_once_end_as_one_does() {
    let state = |hosted: &Hosted| {
        let mut board = hosted.board.read_board("s");
        // Counted from the clock.
        board.as_object_mut().expect("a board").remove("seq");
        board
    };
    let one = Hosted::new();
    one.register("s").await;

    for _ in 0..20 {
        let hosted = Hosted::new();
        let ((), again) = tokio::join!(hosted.register("s"), hosted.report_again("s"));

        assert_eq!(again.json(), json!({"controllable": true}));
        assert_eq!(state(&hosted), state(&one));
        let shown = hosted.board.get("/api/board").await.json();
        assert_eq!(shown["moved"], json!({}));
        assert!(
            outcomes(&hosted.board)
                .iter()
                .all(|(outcome, _)| outcome == "linked")
        );
    }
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
