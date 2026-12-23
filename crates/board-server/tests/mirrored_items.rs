//! Mirrored items and the excerpt: what the board poll carries from memory and nothing else holds.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use axum::http::StatusCode;
use board_core::time::format_millis;
use common::Harness;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

const EVENTS: &str = "/api/sessions/s/events";
const UPDATED_AT: &str = "2025-12-15T06:00:00Z";
const QUESTION: &str = "Which numbat should lead?";
const OPTION: &str = "The echidna";
const OPTION_DESCRIPTION: &str = "It digs the best burrows";
const ANSWER: &str = "The bilby after all";
const TOOL_DESCRIPTION: &str = "Count the quokkas";
const EXCERPT: &str = "All wombats are parsed.\nNothing is left.";

/// Every text of a dialog or an excerpt that the events of these tests carry.
const PRIVATE: [&str; 6] = [
    "numbat", "echidna", "burrows", "bilby", "quokkas", "wombats",
];

/// The stamp of an event, `second` seconds after a moment just past, so that what ends then is
/// still shown.
fn at(second: i64) -> String {
    static START: LazyLock<Timestamp> =
        LazyLock::new(|| Timestamp::now() - SignedDuration::from_secs(30));
    format_millis(*START + SignedDuration::from_secs(second))
}

/// The event with the fields of `more` added.
fn event(name: &str, second: i64, more: &Value) -> Value {
    let mut event = json!({"name": "work", "event": name, "at": at(second)});
    for (key, value) in more.as_object().expect("an object") {
        event[key] = value.clone();
    }
    event
}

fn questions() -> Value {
    json!([{
        "question": QUESTION,
        "options": [{"label": OPTION, "description": OPTION_DESCRIPTION}],
    }])
}

fn asked(second: i64) -> Value {
    event(
        "PreToolUse",
        second,
        &json!({"tool": "AskUserQuestion", "callId": "call-1", "questions": questions()}),
    )
}

fn answered(second: i64) -> Value {
    event(
        "PostToolUse",
        second,
        &json!({
            "tool": "AskUserQuestion",
            "callId": "call-1",
            "answers": [{"question": QUESTION, "answer": ANSWER}],
        }),
    )
}

fn prompted(second: i64) -> Value {
    event(
        "PermissionRequest",
        second,
        &json!({"tool": "Bash", "description": TOOL_DESCRIPTION, "agentId": "a1"}),
    )
}

fn stopped(second: i64) -> Value {
    event("Stop", second, &json!({"excerpt": EXCERPT}))
}

fn board_with(session: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 3,
        "session": session,
        "items": {"todo": {"kind": "action", "status": "open", "title": "T", "seq": 2}},
        "deliveries": {},
        "link": {
            "name": "work",
            "programPid": std::process::id(),
            "location": "cage",
            "cwd": "/work",
            "takesDeliveries": true,
        },
    })
}

fn harness_with(session: &Value) -> Harness {
    let board = Harness::new();
    board.write_board("s", &board_with(session));
    board
}

fn harness() -> Harness {
    harness_with(&json!({"title": "Work", "updatedAt": UPDATED_AT}))
}

async fn take(board: &Harness, event: &Value) {
    let reply = board.post(EVENTS, event).await;
    assert_eq!(reply.json(), json!({"result": "taken"}), "{event}");
}

/// The session as the board poll shows it.
async fn polled(board: &Harness) -> Value {
    board.get("/api/board").await.json()["sessions"][0].clone()
}

/// The one mirrored item the board poll shows.
async fn only_item(board: &Harness) -> Value {
    let session = polled(board).await;
    let items = session["mirroredItems"].as_array().expect("mirrored items");
    assert_eq!(items.len(), 1, "{session}");
    items[0].clone()
}

fn assert_shows_neither(session: &Value) {
    assert!(session.get("mirroredItems").is_none(), "{session}");
    assert!(session.get("excerpt").is_none(), "{session}");
}

/// The text of every file under `directory`.
fn texts_under(directory: &Path) -> Vec<String> {
    fs::read_dir(directory)
        .expect("a directory")
        .flat_map(|entry| {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                texts_under(&path)
            } else {
                vec![String::from_utf8_lossy(&fs::read(path).expect("a file")).into_owned()]
            }
        })
        .collect()
}

#[tokio::test]
async fn a_question_is_shown_open_and_then_with_how_it_ended() {
    let board = harness();

    take(&board, &asked(1)).await;
    let open = only_item(&board).await;
    let id = open["id"].as_str().expect("an id").to_owned();
    assert!(id.starts_with("dialog:"), "{id}");
    assert_eq!(
        open,
        json!({
            "id": id,
            "kind": "question",
            "openedAt": at(1),
            "callId": "call-1",
            "questions": questions(),
        })
    );

    take(&board, &answered(2)).await;
    let ended = only_item(&board).await;
    let mut expected = open;
    expected["ended"] = json!({
        "how": "answered",
        "at": at(2),
        "answers": [{"question": QUESTION, "answer": ANSWER}],
    });
    assert_eq!(ended, expected);
}

#[tokio::test]
async fn a_permission_prompt_is_shown_with_its_tool_and_description() {
    let board = harness();

    take(&board, &prompted(1)).await;

    let item = only_item(&board).await;
    assert_eq!(
        item,
        json!({
            "id": item["id"],
            "kind": "permission",
            "openedAt": at(1),
            "subagent": true,
            "tool": "Bash",
            "description": TOOL_DESCRIPTION,
        })
    );
}

#[tokio::test]
async fn an_item_that_ended_long_ago_is_left_out() {
    let board = harness();

    take(&board, &asked(-200)).await;
    take(&board, &answered(-100)).await;

    assert_shows_neither(&polled(&board).await);
}

#[tokio::test]
async fn the_excerpt_is_shown_until_the_next_prompt() {
    let board = harness();
    take(&board, &event("UserPromptSubmit", 1, &json!({}))).await;
    assert_shows_neither(&polled(&board).await);

    take(&board, &stopped(2)).await;
    assert_eq!(polled(&board).await["excerpt"], EXCERPT);

    take(&board, &event("UserPromptSubmit", 3, &json!({}))).await;
    assert_shows_neither(&polled(&board).await);
}

#[tokio::test]
async fn a_prompt_the_board_typed_changes_what_is_shown_as_any_other_does() {
    let typed = json!({"marks": ["[[board:s-3]]"]});
    for (before, stays_open) in [(asked(1), true), (prompted(1), true), (stopped(1), false)] {
        let mut shown = Vec::new();
        for more in [&json!({}), &typed] {
            let board = harness();
            take(&board, &before).await;
            take(&board, &event("UserPromptSubmit", 2, more)).await;
            let session = polled(&board).await;
            shown.push(
                ["derivedState", "mirroredItems", "excerpt"].map(|field| session[field].clone()),
            );
        }

        assert_eq!(shown[0], shown[1], "{before}");
        let [state, items, excerpt] = &shown[1];
        assert_eq!(state["state"] == "blocked", stays_open, "{state}");
        assert_eq!(items[0]["id"].is_string(), stays_open, "{items}");
        assert!(items[0].get("ended").is_none(), "{items}");
        assert!(excerpt.is_null(), "{excerpt}");
    }
}

#[tokio::test]
async fn dialogs_and_excerpt_are_in_the_board_poll_alone() {
    let board = harness();
    let before = polled(&board).await;

    for event in [
        asked(1),
        answered(2),
        prompted(3),
        event("Interrupt", 4, &json!({"reason": "permission_denied"})),
        stopped(5),
    ] {
        take(&board, &event).await;
    }

    let shown = polled(&board).await;
    assert!(shown["mirroredItems"].is_array(), "{shown}");
    assert_eq!(shown["excerpt"], EXCERPT);
    assert_eq!(shown["needsYou"], before["needsYou"]);
    assert_eq!(shown["updatedAt"], before["updatedAt"]);
    assert_eq!(shown["items"], before["items"]);
    assert_eq!(polled(&board).await, shown, "nothing changes between polls");

    let session = board.get("/api/sessions/s").await.json();
    assert_shows_neither(&session);
    let stored = texts_under(board.dir.path());
    assert_ne!(stored, Vec::<String>::new());
    for text in stored.iter().chain([&session.to_string()]) {
        for secret in PRIVATE.iter().chain(&["mirroredItems", "dialog:"]) {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}

#[tokio::test]
async fn nothing_can_be_handed_back_on_or_written_to_a_mirrored_item() {
    let board = harness();
    take(&board, &asked(1)).await;
    let id = only_item(&board).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let stored = board.read_board("s");
    let (shown, log) = (polled(&board).await, board.events());

    for item in [id.replace(':', "%3A"), id] {
        let path = format!("/api/sessions/s/items/{item}");
        let mut replies = vec![
            board.patch(&path, &json!({"status": "done"})).await,
            board.post(&format!("{path}/done"), &json!({})).await,
        ];
        for input in [
            json!({"done": true}),
            json!({"answer": ANSWER}),
            json!({"close": true}),
            json!({"sendAgain": true}),
        ] {
            replies.push(board.post(&format!("{path}/user"), &input).await);
        }
        for reply in replies {
            assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.text());
        }
    }

    assert_eq!(board.read_board("s"), stored);
    assert_eq!(polled(&board).await, shown);
    assert_eq!(board.events(), log);
}

#[tokio::test]
async fn a_stored_field_of_either_name_is_never_shown_in_the_board_poll() {
    let board = harness_with(&json!({
        "title": "Work",
        "mirroredItems": [{"id": "dialog:1-0", "kind": "question"}],
        "excerpt": "Written by hand",
    }));
    assert_shows_neither(&polled(&board).await);

    take(&board, &event("UserPromptSubmit", 1, &json!({}))).await;
    assert_shows_neither(&polled(&board).await);

    take(&board, &stopped(2)).await;
    let shown = polled(&board).await;
    assert_eq!(shown["excerpt"], EXCERPT);
    assert!(shown.get("mirroredItems").is_none(), "{shown}");
}

#[tokio::test]
async fn a_session_can_write_neither_field() {
    let board = harness();

    let reply = board
        .patch(
            "/api/sessions/s",
            &json!({"title": "Renamed", "mirroredItems": [], "excerpt": "Sent by the session"}),
        )
        .await;

    assert_eq!(reply.status, StatusCode::OK);
    let stored = board.read_board("s");
    assert_eq!(stored["session"]["title"], "Renamed");
    for session in [&reply.json(), &stored["session"]] {
        assert_shows_neither(session);
    }
}

#[tokio::test]
async fn a_restarted_server_shows_neither_and_keeps_the_state() {
    for event in [asked(1), stopped(1)] {
        let board = harness();
        take(&board, &event).await;
        let state = polled(&board).await["derivedState"].clone();
        let state_dir = board.dir.path().to_owned();

        let restarted = Harness::with_config(|config| config.state_dir = state_dir);

        let shown = polled(&restarted).await;
        assert_shows_neither(&shown);
        assert_eq!(shown["derivedState"], state);
    }
}

#[tokio::test]
async fn an_event_with_unknown_fields_is_taken() {
    let board = harness();
    let mut later = asked(1);
    later["added"] = json!({"later": true});
    later["questions"][0]["added"] = json!(1);

    take(&board, &later).await;

    assert_eq!(only_item(&board).await["questions"], questions());
}
