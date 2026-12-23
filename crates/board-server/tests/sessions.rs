mod common;

use axum::http::StatusCode;
use common::Harness;
use serde_json::{Value, json};

/// The board whose view Python's server answered with `EXPECTED_VIEW`, byte for byte.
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
                "title": "Wyb\u{f3}r: caf\u{e9} \u{2615}",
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

const EXPECTED_VIEW: &str = r#"{"title": "Za\u017c\u00f3\u0142\u0107 g\u0119\u015bl\u0105 ja\u017a\u0144 \u2603 \ud83d\ude00", "archived": false, "updatedAt": "2026-12-15T10:00:00Z", "id": "s1", "needsYou": 1, "unconfirmed": 0, "live": false, "listening": false, "unwatched": false, "controllable": false, "items": [{"kind": "decision", "status": "open", "title": "Wyb\u00f3r: caf\u00e9 \u2615", "options": [{"label": "Tak", "detail": "\u017ce tak"}, {"label": "Nie"}], "seq": 5, "updatedAt": "2026-12-15T10:00:00Z", "user": {"answer": "Tak, \u017c\u00f3\u0142w", "at": "2026-12-15T10:00:00Z", "seq": 6}, "id": "pick", "pending": true, "deliveries": 0, "woken": false, "unconfirmed": false}, {"kind": "action", "status": "open", "title": "Zr\u00f3b to \"teraz\"\n\u00e9", "seq": 4, "progress": 1.5, "id": "todo"}], "displayedTitle": "Za\u017c\u00f3\u0142\u0107 g\u0119\u015bl\u0105 ja\u017a\u0144 \u2603 \ud83d\ude00"}"#;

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
        "session none has no board yet; create it with `session-board session`"
    );
}

#[tokio::test]
async fn patching_a_session_creates_its_board_and_ignores_what_the_server_derives() {
    let board = Harness::new();
    let reply = board
        .patch(
            "/api/sessions/s",
            &json!({
                "title": "Work",
                "acceptsDeployRequests": true,
                "id": "other",
                "items": {"x": {}},
                "needsYou": 9,
                "updatedAt": "then",
                "live": true,
                "listening": true,
                "unwatched": true,
                "unconfirmed": 4,
                "unreadable": true,
                "controllable": true,
                "location": "cage",
                "cwd": "/elsewhere",
                "displayedTitle": "Sent by the session",
                "images": "sent by the session",
            }),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let view = reply.json();
    assert_eq!(view["id"], "s");
    assert_eq!(view["title"], "Work");
    assert_eq!(view["acceptsDeployRequests"], true);
    assert_eq!(view["archived"], false);
    assert_eq!(view["items"], json!([]));
    assert_eq!(view["needsYou"], 0);
    assert_eq!(view["live"], false);
    assert_eq!(view["listening"], false);
    assert_eq!(view["unwatched"], false);
    assert_eq!(view["controllable"], false);
    assert!(view.get("location").is_none());
    assert!(view.get("cwd").is_none());
    assert_eq!(view["displayedTitle"], "Work");
    assert!(view.get("images").is_none());
    assert!(view["updatedAt"].as_str().unwrap().ends_with('Z'));

    let stored = board.read_board("s");
    assert_eq!(stored["version"], 1);
    assert_eq!(stored["seq"], 1);
    assert_eq!(stored["items"], json!({}));
    assert_eq!(stored["deliveries"], json!({}));
    assert_eq!(stored["session"]["title"], "Work");
    for derived in [
        "id",
        "needsYou",
        "live",
        "listening",
        "unwatched",
        "unconfirmed",
        "unreadable",
        "controllable",
        "location",
        "cwd",
        "displayedTitle",
        "images",
    ] {
        assert!(stored["session"].get(derived).is_none(), "{derived}");
    }
    assert_ne!(stored["session"]["updatedAt"], "then");
}

#[tokio::test]
async fn a_displayed_title_stored_in_a_board_file_is_never_shown() {
    let board = Harness::new();
    let stored = |title: Option<&str>| {
        let session = title.map_or_else(
            || json!({"displayedTitle": "Stored"}),
            |title| json!({"title": title, "displayedTitle": "Stored"}),
        );
        json!({"version": 1, "seq": 1, "session": session, "items": {}, "deliveries": {}})
    };
    board.write_board("titled", &stored(Some("Own")));
    board.write_board("untitled", &stored(None));

    let titled = board.get("/api/sessions/titled").await.json();
    assert_eq!(titled["displayedTitle"], "Own");
    let untitled = board.get("/api/sessions/untitled").await.json();
    assert!(untitled.get("displayedTitle").is_none(), "{untitled}");

    let polled = board.get("/api/board").await.json();
    let sessions = polled["sessions"].as_array().unwrap();
    assert_eq!(sessions[0]["id"], "titled");
    assert_eq!(sessions[0]["displayedTitle"], "Own");
    assert_eq!(sessions[1]["id"], "untitled");
    assert!(sessions[1].get("displayedTitle").is_none());
}

#[tokio::test]
async fn patching_an_existing_session_keeps_its_items_and_numbers_the_write() {
    let board = Harness::new();
    let mut existing = board_with_non_ascii_text();
    existing["seq"] = json!(40);
    board.write_board("s1", &existing);
    let reply = board
        .patch("/api/sessions/s1", &json!({"title": "New"}))
        .await;
    assert_eq!(reply.json()["items"].as_array().unwrap().len(), 2);
    let stored = board.read_board("s1");
    assert_eq!(stored["seq"], 41);
    assert_eq!(stored["session"]["title"], "New");
    assert_eq!(stored["items"]["todo"]["progress"], 1.5);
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
async fn showing_a_session_marks_the_input_it_holds_as_shown_once() {
    let board = Harness::new();
    board.write_board("s1", &board_with_non_ascii_text());
    let first = board.post("/api/sessions/s1/shown", &json!({})).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json()["items"][0]["id"], "pick");

    let stored = board.read_board("s1");
    assert_eq!(stored["deliveries"]["pick"]["shown"], true);
    assert_eq!(stored["deliveries"]["pick"]["ref"], 6);
    assert_eq!(stored["deliveries"]["pick"]["count"], 0);
    assert_eq!(stored["seq"], 7, "showing is no write that is numbered");

    let text = std::fs::read_to_string(board.path("boards/s1.json")).unwrap();
    board.post("/api/sessions/s1/shown", &json!({})).await;
    assert_eq!(
        std::fs::read_to_string(board.path("boards/s1.json")).unwrap(),
        text
    );
}

#[tokio::test]
async fn showing_a_session_that_holds_no_input_writes_nothing() {
    let board = Harness::new();
    board.write_board_text("s", &common_text(&plain_board()));
    let before = std::fs::read(board.path("boards/s.json")).unwrap();
    let reply = board.post("/api/sessions/s/shown", &json!({})).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(std::fs::read(board.path("boards/s.json")).unwrap(), before);
}

fn common_text(value: &Value) -> String {
    board_core::json::to_file_text(value)
}
