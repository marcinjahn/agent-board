use crate::common::{Harness, capture_logs, logged};
use axum::http::StatusCode;
use board_server::StartTimings;
use serde_json::json;

fn empty_board() -> serde_json::Value {
    json!({"version": 1, "seq": 1, "session": {}, "items": {}, "deliveries": {}})
}

fn lines_with(needle: &str) -> usize {
    logged()
        .lines()
        .filter(|line| line.contains(needle))
        .count()
}

#[tokio::test]
async fn the_board_lists_every_session_in_order_of_file_name() {
    let board = Harness::new();
    board.write_board("b", &empty_board());
    board.write_board("a", &empty_board());
    let reply = board.get("/api/board").await;
    assert_eq!(reply.status, StatusCode::OK);
    let body = reply.json();
    let ids: Vec<_> = body["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|session| session["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(body["unreadable"], json!([]));
}

#[tokio::test]
async fn an_empty_state_directory_has_an_empty_board() {
    let board = Harness::new();
    let reply = board.get("/api/board").await;
    assert_eq!(
        reply.text(),
        concat!(
            r#"{"sessions": [], "unreadable": [], "moved": {}, "starting": [], "#,
            r#""images": {"maxBytes": 5242880, "#,
            r#""types": ["image/png", "image/jpeg", "image/gif", "image/webp"]}, "#,
            r#""command": "agent-board"}"#,
        )
    );
}

#[tokio::test]
async fn the_command_is_the_name_of_the_program_without_a_launcher() {
    let board = Harness::new();
    let body = board.get("/api/board").await.json();
    assert_eq!(body["command"], "agent-board");
}

#[tokio::test]
async fn the_command_is_the_path_of_the_launcher() {
    let board = Harness::with_start(|_| {}, "/opt/a board/agent-board", StartTimings::default());
    let body = board.get("/api/board").await.json();
    assert_eq!(body["command"], "/opt/a board/agent-board");
}

#[tokio::test]
async fn a_board_with_nothing_moved_has_no_moves() {
    let board = Harness::new();
    board.write_board("a", &empty_board());
    let body = board.get("/api/board").await.json();
    assert_eq!(body["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(body["moved"], json!({}));
}

#[tokio::test]
async fn an_unreadable_board_is_listed_apart_and_logged_once_however_often_it_is_read() {
    capture_logs();
    let board = Harness::new();
    board.write_board("good", &empty_board());
    board.write_board_text("broken", "{ not json");
    board.write_board("odd", &json!({"version": 1, "session": 3, "items": {}}));
    let file = board.path("boards/broken.json");
    let marker = format!("cannot read {}", file.display());

    for _ in 0..3 {
        let reply = board.get("/api/board").await;
        assert_eq!(reply.status, StatusCode::OK);
        let body = reply.json();
        assert_eq!(body["sessions"].as_array().unwrap().len(), 1);
        assert_eq!(body["sessions"][0]["id"], "good");
        let unreadable = body["unreadable"].as_array().unwrap();
        assert_eq!(unreadable.len(), 2);
        assert_eq!(unreadable[0]["id"], "broken");
        assert!(
            unreadable[0]["error"]
                .as_str()
                .unwrap()
                .starts_with("key must be a string"),
            "{}",
            unreadable[0]["error"]
        );
        assert_eq!(unreadable[0]["live"], false);
        assert_eq!(unreadable[1]["id"], "odd");
        assert_eq!(unreadable[1]["error"], "it holds no board of a session");
    }
    assert_eq!(lines_with(&marker), 1);
    assert_eq!(
        lines_with(&format!(
            "cannot read {}",
            board.path("boards/odd.json").display()
        )),
        1
    );

    // The same board read again after it was read well is logged anew, as one that changed its
    // reason is.
    board.write_board("broken", &empty_board());
    assert_eq!(
        board.get("/api/board").await.json()["unreadable"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    board.write_board_text("broken", "{ not json");
    board.get("/api/board").await;
    assert_eq!(lines_with(&marker), 2);
}

#[tokio::test]
async fn a_session_whose_board_cannot_be_read_is_a_500_with_the_reason() {
    capture_logs();
    let board = Harness::new();
    board.write_board(
        "odd",
        &json!({"version": 1, "session": {}, "items": {"x": 1}}),
    );
    let reply = board.get("/api/sessions/odd").await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        reply.error(),
        "the board of session odd could not be read: it holds no board of a session"
    );
    let patch = board
        .patch("/api/sessions/odd/items/i", &json!({"title": "x"}))
        .await;
    assert_eq!(patch.status, StatusCode::INTERNAL_SERVER_ERROR);
    let marker = format!(
        "cannot read {}: it holds no board of a session",
        board.path("boards/odd.json").display()
    );
    assert_eq!(lines_with(&marker), 1);
}

#[tokio::test]
async fn a_board_whose_hand_back_cannot_be_told_is_listed_apart_and_a_request_about_it_fails() {
    capture_logs();
    let board = Harness::new();
    board.write_board("good", &empty_board());
    let mut odd = empty_board();
    odd["items"]["merge"] = json!({"kind": "action", "status": "open", "user": "not an object"});
    board.write_board("unknown-hand-back", &odd);

    for _ in 0..2 {
        let body = board.get("/api/board").await.json();
        assert_eq!(body["sessions"].as_array().unwrap().len(), 1);
        assert_eq!(body["sessions"][0]["id"], "good");
        assert_eq!(
            body["unreadable"],
            json!([{
                "id": "unknown-hand-back",
                "error": "item merge holds a `user` that is no object",
                "live": false,
            }])
        );
    }
    assert_eq!(
        lines_with("cannot show the board of session unknown-hand-back"),
        1
    );

    let reply = board.get("/api/sessions/unknown-hand-back").await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        reply.error(),
        "the board server failed on GET /api/sessions/unknown-hand-back; see its log"
    );
}

#[tokio::test]
async fn the_board_leaves_out_the_body_of_a_finished_report_and_its_session_keeps_it() {
    let board = Harness::new();
    let mut sessions = empty_board();
    let item = |kind: &str, status: &str| {
        json!({"kind": kind, "status": status, "title": "T", "body": "Text", "seq": 1})
    };
    sessions["items"] = json!({
        "open": item("report", "open"),
        "done": item("report", "done"),
        "dropped": item("report", "dropped"),
        "note": item("note", "done"),
    });
    board.write_board("s", &sessions);
    let with_body = |session: &serde_json::Value| -> Vec<String> {
        let mut ids: Vec<_> = session["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["body"] == "Text")
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort();
        ids
    };

    let polled = board.get("/api/board").await.json();
    let session = board.get("/api/sessions/s").await.json();

    assert_eq!(polled["sessions"][0]["items"].as_array().unwrap().len(), 4);
    assert_eq!(with_body(&polled["sessions"][0]), ["note", "open"]);
    assert_eq!(with_body(&session), ["done", "dropped", "note", "open"]);
}
