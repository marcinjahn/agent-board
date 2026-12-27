use crate::common::Harness;
use axum::http::StatusCode;
use serde_json::{Value, json};

/// A board whose view is `EXPECTED_VIEW`, written byte for byte as Python's `json.dumps` writes it.
fn board_with_non_ascii_text() -> Value {
    json!({
        "version": 1,
        "seq": 7,
        "session": {
            "title": "Za\u{17c}\u{f3}\u{142}\u{107} g\u{119}\u{15b}l\u{105} ja\u{17a}\u{144} \u{2603} \u{1f600}",
            "archived": false,
            "updatedAt": "2026-12-15T10:00:00Z",
        },
        "items": {
            "pick": {
                "kind": "decision",
                "status": "open",
                "title": "Wyb\u{f3}r: caf\u{e9} \u{2615} \u{1f600}",
                "options": [{"label": "Tak", "detail": "\u{17c}e tak"}, {"label": "Nie"}],
                "seq": 5,
                "updatedAt": "2026-12-15T10:00:00Z",
                "user": {"answer": "Tak, \u{17c}\u{f3}\u{142}w", "at": "2026-12-15T10:00:00Z", "seq": 6},
            },
            "todo": {
                "kind": "action",
                "status": "open",
                "title": "Zr\u{f3}b to \"teraz\"\n\u{e9}",
                "seq": 4,
                "progress": 1.5,
            },
        },
        "deliveries": {},
    })
}

const EXPECTED_VIEW: &str = r#"{"archived": false, "updatedAt": "2026-12-15T10:00:00Z", "id": "s1", "needsYou": 1, "live": false, "controllable": false, "items": [{"kind": "decision", "status": "open", "title": "Wyb\u00f3r: caf\u00e9 \u2615 \ud83d\ude00", "options": [{"label": "Tak", "detail": "\u017ce tak"}, {"label": "Nie"}], "seq": 5, "updatedAt": "2026-12-15T10:00:00Z", "user": {"answer": "Tak, \u017c\u00f3\u0142w", "at": "2026-12-15T10:00:00Z", "seq": 6}, "id": "pick", "pending": true}, {"kind": "action", "status": "open", "title": "Zr\u00f3b to \"teraz\"\n\u00e9", "seq": 4, "progress": 1.5, "id": "todo"}]}"#;

fn plain_board() -> Value {
    json!({"version": 1, "seq": 3, "session": {"title": "S"}, "items": {}, "deliveries": {}})
}

#[tokio::test]
async fn a_session_is_answered_as_pythons_json_dumps_wrote_it() {
    let board = Harness::new();
    board.write_board("s1", &board_with_non_ascii_text());
    let reply = board.get("/api/sessions/s1").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.text(), EXPECTED_VIEW);
    assert_eq!(reply.headers["content-type"], "application/json");

    let polled = board.get("/api/board").await;
    let sessions = format!(r#"{{"sessions": [{EXPECTED_VIEW}], "#);
    assert!(polled.text().starts_with(&sessions), "{}", polled.text());
}

#[tokio::test]
async fn a_board_file_keeps_its_bytes_when_it_is_written_without_a_change() {
    let board = Harness::new();
    board.write_board("s1", &board_with_non_ascii_text());
    let file = board.path("boards/s1.json");
    let before = std::fs::read(&file).unwrap();

    let reply = board
        .post("/api/sessions/s1/archived", &json!({"archived": false}))
        .await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[tokio::test]
async fn a_session_without_a_board_is_a_404() {
    let board = Harness::new();
    let reply = board.get("/api/sessions/none").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(
        reply.error(),
        "session none has no board; a session gets one when it is started with `agent-board launch`"
    );
}

#[tokio::test]
async fn a_window_notice_can_be_dismissed_of_any_session_with_a_board() {
    let board = Harness::new();
    board.write_board("s1", &plain_board());
    let file = board.path("boards/s1.json");
    let before = std::fs::read(&file).unwrap();
    let dismissal = json!({"dismissed": true});

    let without_notice = board
        .post("/api/sessions/s1/window-notice", &dismissal)
        .await;
    assert_eq!(without_notice.status, StatusCode::OK);
    assert_eq!(without_notice.json()["id"], "s1");
    assert_eq!(std::fs::read(&file).unwrap(), before);

    let refused = board
        .post("/api/sessions/s1/window-notice", &json!({}))
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    let unknown = board
        .post("/api/sessions/none/window-notice", &dismissal)
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_session_cannot_be_patched() {
    let board = Harness::new();
    board.write_board("s1", &board_with_non_ascii_text());
    let file = board.path("boards/s1.json");
    let before = std::fs::read(&file).unwrap();

    for sid in ["s1", "none"] {
        let reply = board
            .patch(&format!("/api/sessions/{sid}"), &json!({"title": "New"}))
            .await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{sid}");
    }

    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(!board.path("boards/none.json").exists());
}

#[tokio::test]
async fn a_displayed_title_stored_in_a_board_file_is_never_shown() {
    let board = Harness::new();
    board.write_board(
        "s",
        &json!({
            "version": 1,
            "seq": 1,
            "session": {"title": "Own", "displayedTitle": "Stored"},
            "items": {},
            "deliveries": {},
        }),
    );

    let one = board.get("/api/sessions/s").await.json();
    let polled = board.get("/api/board").await.json();

    for view in [&one, &polled["sessions"][0]] {
        assert!(view.get("title").is_none(), "{view}");
        assert!(view.get("displayedTitle").is_none(), "{view}");
    }
}

#[tokio::test]
async fn archiving_defaults_to_true_and_follows_the_flag() {
    let board = Harness::new();
    board.write_board("s", &plain_board());
    let archived = board.post("/api/sessions/s/archived", &json!({})).await;
    assert_eq!(archived.json()["archived"], true);
    assert_eq!(board.read_board("s")["session"]["archived"], true);

    let restored = board
        .post("/api/sessions/s/archived", &json!({"archived": false}))
        .await;
    assert_eq!(restored.json()["archived"], false);
    let by_truthiness = board
        .post("/api/sessions/s/archived", &json!({"archived": "yes"}))
        .await;
    assert_eq!(by_truthiness.json()["archived"], true);
    let zero = board
        .post("/api/sessions/s/archived", &json!({"archived": 0}))
        .await;
    assert_eq!(zero.json()["archived"], false);

    let missing = board.post("/api/sessions/none/archived", &json!({})).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reading_a_session_with_an_unconfirmed_input_writes_nothing() {
    let board = Harness::new();
    board.write_board("s1", &board_with_non_ascii_text());
    let before = std::fs::read(board.path("boards/s1.json")).unwrap();

    let reply = board.get("/api/sessions/s1").await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["items"][0]["pending"], true);
    assert_eq!(std::fs::read(board.path("boards/s1.json")).unwrap(), before);
    assert_eq!(board.events(), Vec::<Value>::new());
}
