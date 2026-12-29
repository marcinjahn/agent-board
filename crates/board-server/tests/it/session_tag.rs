//! A session tag over HTTP: set, changed and removed, and kept with the session's board.

use std::fs;

use axum::http::StatusCode;
use board_core::session_tag::SessionTag;
use serde_json::{Value, json};

use crate::common::Harness;

const PATH: &str = "/api/sessions/s/tag";

fn board_with(session: &Value) -> Harness {
    let board = Harness::new();
    board.write_board(
        "s",
        &json!({"version": 1, "seq": 1, "session": session, "items": {}}),
    );
    board
}

/// The `tag_changed` events, each without the time it was recorded at.
fn tag_events(board: &Harness) -> Vec<Value> {
    let mut events = board.events();
    events.retain(|event| event["event"] == "tag_changed");
    for event in &mut events {
        event.as_object_mut().map(|event| event.remove("at"));
    }
    events
}

fn event(tag: Option<SessionTag>) -> Value {
    json!({
        "event": "tag_changed",
        "session": "s",
        "from": "a page",
        "tag": tag.map(SessionTag::word),
    })
}

#[tokio::test]
async fn a_session_tag_is_set_changed_and_removed() {
    let board = board_with(&json!({"title": "Work"}));
    let steps = [Some(SessionTag::Sky), Some(SessionTag::Pink), None];

    for tag in steps {
        let word = tag.map(SessionTag::word);

        let reply = board.post(PATH, &json!({"tag": word})).await;

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let shown = board.get("/api/sessions/s").await.json();
        assert_eq!(reply.json(), shown);
        assert_eq!(shown.get("tag"), word.map(Value::from).as_ref());
        let stored = board.read_board("s");
        assert_eq!(stored["session"].get("tag"), shown.get("tag"), "{stored}");
        let listed = board.get("/api/board").await.json();
        assert_eq!(listed["sessions"][0].get("tag"), shown.get("tag"));
    }

    assert_eq!(tag_events(&board), steps.map(event));
}

#[tokio::test]
async fn the_same_session_tag_again_saves_and_records_nothing() {
    let board = board_with(&json!({}));
    let word = json!({"tag": SessionTag::Lime.word()});
    let untag = json!({"tag": null});
    // A board is written to this file first, so a directory in its place fails any save.
    let in_the_way = board.path("boards/s.tmp");

    assert_eq!(board.post(PATH, &word).await.status, StatusCode::OK);
    fs::create_dir(&in_the_way).expect("a directory");
    assert_eq!(board.post(PATH, &word).await.status, StatusCode::OK);
    assert_eq!(
        board.post(PATH, &untag).await.status,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    fs::remove_dir(&in_the_way).expect("the directory is removed");
    assert_eq!(board.post(PATH, &untag).await.status, StatusCode::OK);
    fs::create_dir(&in_the_way).expect("a directory");
    assert_eq!(board.post(PATH, &untag).await.status, StatusCode::OK);

    assert_eq!(
        tag_events(&board),
        [event(Some(SessionTag::Lime)), event(None)]
    );
}

#[tokio::test]
async fn a_body_that_asks_for_no_session_tag_is_refused() {
    let word = SessionTag::Purple.word();
    let board = board_with(&json!({"tag": word}));
    let before = board.read_board("s");
    let refused = (
        StatusCode::BAD_REQUEST,
        "the request must be {\"tag\": \"<a session tag>\"} or {\"tag\": null}".to_owned(),
    );

    for body in [
        json!({}),
        json!({"tag": "red"}),
        json!({"tag": word.to_uppercase()}),
        json!({"tag": ""}),
        json!({"tag": 98}),
        json!({"tag": [word]}),
        json!({"tag": null, "more": 1}),
        json!({"tag": word, "more": 1}),
        json!({"label": word}),
    ] {
        let reply = board.post(PATH, &body).await;

        assert_eq!((reply.status, reply.error()), refused, "{body}");
    }

    assert_eq!(board.read_board("s"), before);
    assert_eq!(board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn an_unknown_session_is_answered_as_where_it_is_silenced() {
    let board = Harness::new();

    let tagged = board
        .post(
            "/api/sessions/none/tag",
            &json!({"tag": SessionTag::Sky.word()}),
        )
        .await;
    let silenced = board
        .post("/api/sessions/none/silenced", &json!({"silenced": true}))
        .await;

    assert_eq!(tagged.status, StatusCode::NOT_FOUND);
    assert_eq!(
        (tagged.status, tagged.json()),
        (silenced.status, silenced.json())
    );
    assert!(!board.path("boards/none.json").exists());
}

#[tokio::test]
async fn a_session_tag_is_kept_over_a_restart() {
    let board = board_with(&json!({}));
    let word = SessionTag::Teal.word();
    assert_eq!(
        board.post(PATH, &json!({"tag": word})).await.status,
        StatusCode::OK
    );
    let state_dir = board.dir.path().to_owned();

    let restarted = Harness::with_config(|config| config.state_dir = state_dir);

    let shown = restarted.get("/api/sessions/s").await.json();
    assert_eq!(shown["tag"], word, "{shown}");
}

#[tokio::test]
async fn a_word_that_is_not_known_is_answered_as_it_is_and_not_rewritten() {
    let board = board_with(&json!({"tag": "red"}));
    let before = board.read_board("s");

    let shown = board.get("/api/sessions/s").await.json();
    let listed = board.get("/api/board").await.json();

    assert_eq!(shown["tag"], "red", "{shown}");
    assert_eq!(listed["sessions"][0]["tag"], "red", "{listed}");
    assert_eq!(board.read_board("s"), before);
}

#[tokio::test]
async fn a_session_without_a_tag_has_no_such_member() {
    let board = board_with(&json!({}));

    let reply = board.post(PATH, &json!({"tag": null})).await;

    assert!(reply.json().get("tag").is_none(), "{}", reply.text());
    let stored = board.read_board("s");
    assert!(stored["session"].get("tag").is_none(), "{stored}");
}
