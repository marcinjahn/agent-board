//! When the server asks for a registration report with its reply to an event of a session.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::os::unix::fs::symlink;

use crate::common::Harness;
use crate::pause::live;
use crate::session_events::{Hosted, event, event_with, linked};
use serde_json::{Value, json};

const TAKEN: &str = r#"{"result": "taken"}"#;
const DROPPED: &str = r#"{"result": "dropped"}"#;
const NO_LINK: &str = r#"{"result": "no_link"}"#;
const TAKEN_AND_ASKED: &str = r#"{"result": "taken", "reportWanted": true}"#;
const DROPPED_AND_ASKED: &str = r#"{"result": "dropped", "reportWanted": true}"#;

/// The event, as it comes from the session host `other`, to which the session is not linked.
fn elsewhere(mut event: Value) -> Value {
    event["name"] = "other".into();
    event
}

fn linked_board() -> Value {
    linked(&json!({"title": "Work", "archived": false}), &json!({}))
}

/// A server with the linked board of session `s`, which is not live.
fn harness() -> Harness {
    let board = Harness::new();
    board.write_board("s", &linked_board());
    board
}

/// The whole reply to an event of session `s`.
async fn answer(board: &Harness, event: &Value) -> String {
    let reply = board.post("/api/sessions/s/events", event).await;
    reply.text().to_owned()
}

/// The entries of the wishes in the event log, without their times.
fn wishes(board: &Harness) -> Vec<Value> {
    board
        .events()
        .into_iter()
        .filter(|entry| entry["event"] == "report_wanted")
        .map(|mut entry| {
            entry.as_object_mut().expect("an entry").remove("at");
            entry
        })
        .collect()
}

fn wish(reason: &str) -> Value {
    json!({"event": "report_wanted", "session": "s", "reason": reason})
}

#[tokio::test]
async fn a_session_that_is_not_live_is_asked_whatever_becomes_of_its_event() {
    for (event, reply, reason) in [
        (event("Stop", 1), TAKEN_AND_ASKED, "no_lifeline"),
        (
            event_with("SessionStart", 1, &json!({"source": "startup"})),
            TAKEN_AND_ASKED,
            "no_lifeline",
        ),
        (
            elsewhere(event("Stop", 1)),
            DROPPED_AND_ASKED,
            "other_session_host",
        ),
    ] {
        let board = harness();
        assert_eq!(answer(&board, &event).await, reply, "{event}");
        assert_eq!(wishes(&board), [wish(reason)], "{event}");
    }
}

#[tokio::test]
async fn an_event_that_only_tells_of_task_activity_is_asked_with_and_only_the_wish_is_recorded() {
    let board = harness();
    let read = event_with("PreToolUse", 1, &json!({"tool": "Read"}));

    assert_eq!(answer(&board, &read).await, TAKEN_AND_ASKED);

    assert_eq!(board.events().len(), 1);
    assert_eq!(wishes(&board), [wish("no_lifeline")]);
}

#[tokio::test]
async fn neither_a_subagents_event_nor_one_that_may_be_one_nor_the_end_of_a_session_is_asked_with()
{
    for event in [
        event_with("Stop", 1, &json!({"agentId": "a1"})),
        event_with("Stop", 1, &json!({"unreadable": true})),
        event("SessionEnd", 1),
    ] {
        for (event, reply) in [(event.clone(), TAKEN), (elsewhere(event), DROPPED)] {
            let board = harness();
            assert_eq!(answer(&board, &event).await, reply, "{event}");
            assert_eq!(wishes(&board), Vec::<Value>::new(), "{event}");
        }
    }
}

#[tokio::test]
async fn a_live_session_is_not_asked() {
    let board = harness();
    let _lifeline = live(&board, "s");

    assert_eq!(answer(&board, &event("Stop", 1)).await, TAKEN);
    assert_eq!(answer(&board, &elsewhere(event("Stop", 2))).await, DROPPED);

    assert_eq!(wishes(&board), Vec::<Value>::new());
}

#[tokio::test]
async fn a_session_is_not_asked_when_its_lifeline_cannot_be_looked_at() {
    let board = harness();
    let lifelines = board.path("lifelines");
    fs::create_dir_all(&lifelines).expect("the lifelines directory");
    symlink("s", lifelines.join("s")).expect("a link to itself, which cannot be opened");

    assert_eq!(answer(&board, &event("Stop", 1)).await, TAKEN);

    assert_eq!(wishes(&board), Vec::<Value>::new());
    assert_eq!(
        board.read_board("s")["session"]["derivedState"]["state"],
        "your_turn"
    );
}

#[tokio::test]
async fn a_session_without_a_board_or_a_link_is_not_asked() {
    let board = Harness::new();
    assert_eq!(answer(&board, &event("Stop", 1)).await, NO_LINK);

    let mut unlinked = linked_board();
    unlinked.as_object_mut().expect("an object").remove("link");
    board.write_board("s", &unlinked);
    assert_eq!(answer(&board, &event("Stop", 2)).await, NO_LINK);

    assert_eq!(board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_session_that_moved_on_is_not_asked() {
    let hosted = Hosted::new();
    hosted.board.write_board("s", &linked_board());
    hosted.register("new").await;

    for event in [event("Stop", 1), event("SessionStart", 2)] {
        assert_eq!(answer(&hosted.board, &event).await, DROPPED, "{event}");
    }

    assert_eq!(wishes(&hosted.board), Vec::<Value>::new());
}

#[tokio::test]
async fn a_session_is_asked_once_in_a_while_for_each_session_host_its_events_name() {
    let board = harness();

    assert_eq!(answer(&board, &event("Stop", 1)).await, TAKEN_AND_ASKED);
    assert_eq!(answer(&board, &event("Stop", 2)).await, TAKEN);
    let other = elsewhere(event("Stop", 3));
    assert_eq!(answer(&board, &other).await, DROPPED_AND_ASKED);
    assert_eq!(answer(&board, &other).await, DROPPED);
    assert_eq!(answer(&board, &event("Stop", 4)).await, TAKEN);

    assert_eq!(
        wishes(&board),
        [wish("no_lifeline"), wish("other_session_host")]
    );
}

#[tokio::test]
async fn a_session_that_ended_is_not_asked_until_it_starts_again_under_whatever_name() {
    let board = harness();
    assert_eq!(answer(&board, &event("SessionEnd", 5)).await, TAKEN);

    for (event, reply) in [
        (event("Stop", 4), TAKEN),
        (event("Stop", 6), TAKEN),
        (event("SessionStart", 4), TAKEN),
        (event("Stop", 7), TAKEN),
        (elsewhere(event("Stop", 7)), DROPPED),
    ] {
        assert_eq!(answer(&board, &event).await, reply, "{event}");
    }
    assert_eq!(wishes(&board), Vec::<Value>::new());

    let start = elsewhere(event("SessionStart", 8));
    assert_eq!(answer(&board, &start).await, DROPPED_AND_ASKED);
    assert_eq!(answer(&board, &event("Stop", 9)).await, TAKEN_AND_ASKED);
}

#[tokio::test]
async fn a_dropped_end_ends_nothing() {
    let board = harness();
    let end = elsewhere(event("SessionEnd", 5));
    assert_eq!(answer(&board, &end).await, DROPPED);

    assert_eq!(answer(&board, &event("Stop", 6)).await, TAKEN_AND_ASKED);
}

#[tokio::test]
async fn a_registration_report_that_links_an_ended_session_again_lets_it_be_asked() {
    let hosted = Hosted::new();
    hosted.board.write_board("s", &linked_board());
    assert_eq!(answer(&hosted.board, &event("SessionEnd", 5)).await, TAKEN);
    assert_eq!(answer(&hosted.board, &event("Stop", 6)).await, TAKEN);

    hosted.register("s").await;

    assert_eq!(
        answer(&hosted.board, &event("Stop", 7)).await,
        TAKEN_AND_ASKED
    );
}
