//! The waiting summary as the server answers it.

use std::fs;

use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use crate::common::Harness;
use crate::pause::live;

const WAITING: &str = "/api/waiting";

/// A board with one item of each kind that counts, and a report the user has read.
fn board_with_items() -> Value {
    json!({
        "version": 1,
        "seq": 5,
        "session": {"updatedAt": "2025-12-15T07:00:00.000Z"},
        "items": {
            "format": {"kind": "decision", "status": "open", "title": "Which format?", "seq": 1},
            "backup": {"kind": "action", "status": "open", "title": "Make a backup", "seq": 2},
            "result": {"kind": "report", "status": "open", "title": "What changed", "seq": 3},
            "older": {"kind": "report", "status": "done", "title": "What was there", "seq": 4},
        },
        "deliveries": {},
    })
}

async fn summary(board: &Harness) -> Value {
    let reply = board.get(WAITING).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    reply.json()
}

#[tokio::test]
async fn an_empty_board_has_nothing_waiting() {
    let board = Harness::new();

    assert_eq!(
        summary(&board).await,
        json!({"version": 1, "total": 0, "groups": []})
    );
}

#[tokio::test]
async fn a_session_is_counted_as_the_answer_of_the_board_has_its_items() {
    let board = Harness::new();
    let _lifeline = live(&board, "s");
    board.write_board("s", &board_with_items());
    board.write_board("ended", &board_with_items());

    let answered = board.get("/api/board").await.json();
    let session = answered["sessions"]
        .as_array()
        .expect("sessions")
        .iter()
        .find(|session| session["id"] == "s")
        .expect("the session");
    let open = session["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter(|item| item["status"] == "open")
        .count();

    assert_eq!(open, 3);
    assert!(session.get("displayedTitle").is_none(), "{session}");
    assert_eq!(
        summary(&board).await,
        json!({
            "version": 1,
            "total": open,
            "groups": [{
                "key": "waiting",
                "title": "Waiting for you",
                "sessions": [{
                    "id": "s",
                    "title": "Untitled session",
                    "state": "2 need you, 1 to read",
                    "count": open,
                }],
            }],
        })
    );
}

#[tokio::test]
async fn an_unreadable_board_is_listed_after_a_good_one_and_hides_nothing() {
    let board = Harness::new();
    let _lifelines = [live(&board, "broken"), live(&board, "s")];
    board.write_board_text("broken", "{ not json");
    board.write_board_text("broken-ended", "{ not json");
    board.write_board("s", &board_with_items());

    let summary = summary(&board).await;

    assert_eq!(summary["total"], 3);
    let sessions = summary["groups"][0]["sessions"]
        .as_array()
        .expect("sessions");
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0]["id"], "s");
    assert_eq!(
        sessions[1],
        json!({
            "id": "broken",
            "title": "Unreadable board",
            "state": "This board could not be read",
            "count": 0,
        })
    );
}

#[tokio::test]
async fn a_silenced_session_keeps_its_count_and_is_in_no_total() {
    let board = Harness::new();
    let _lifeline = live(&board, "s");
    let mut silenced = board_with_items();
    silenced["session"]["silenced"] = json!({"since": "2025-12-15T07:00:00.000Z"});
    board.write_board("s", &silenced);

    let summary = summary(&board).await;

    assert_eq!(summary["total"], 0);
    let session = &summary["groups"][0]["sessions"][0];
    assert_eq!(session["count"], 3);
    assert_eq!(session["silenced"], true);
}

#[tokio::test]
async fn another_method_is_answered_as_for_the_other_routes() {
    let board = Harness::new();

    for method in [Method::POST, Method::PATCH] {
        let request = board
            .request(method.clone(), WAITING)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .expect("request");
        let reply = board.send(request).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{method}");
    }
}

#[tokio::test]
async fn reading_it_changes_neither_the_boards_nor_their_answer() {
    let board = Harness::new();
    let _lifeline = live(&board, "s");
    board.write_board("s", &board_with_items());
    let file = board.path("boards/s.json");
    let stored = fs::read(&file).expect("a board file");
    let answered = board.get("/api/board").await.json();
    let events = board.events();

    let first = summary(&board).await;
    let second = summary(&board).await;

    assert_eq!(first, second);
    assert_eq!(fs::read(&file).expect("a board file"), stored);
    assert_eq!(board.get("/api/board").await.json(), answered);
    assert_eq!(board.events(), events);
}
