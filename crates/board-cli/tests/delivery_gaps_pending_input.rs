//! How the user's input stays pending until the session acts on it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use common::*;
use serde_json::{Value, json};

const ROW: &str = "deploy-acme-garden-search-412";

/// A running board with session `s1`, which has an action and a decision open.
fn setup() -> Board {
    let board = Board::serving();
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    board.item(
        "s1",
        "pick-ttl",
        &json!({"kind": "decision", "title": "Pick a TTL"}),
    );
    board
}

fn write_note(board: &Board) {
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"note": "the PR is not merged yet"}),
    );
}

fn assert_pending(board: &Board, sid: &str, item: &str) {
    let shown = board.page_item(sid, item);
    assert_eq!(shown["pending"], true, "{shown}");
}

fn assert_confirmed(board: &Board, sid: &str, item: &str) {
    let shown = board.page_item(sid, item);
    assert_eq!(shown.get("pending"), None, "{shown}");
}

/// How the session had seen each input it confirmed.
fn seen(board: &Board) -> Vec<Value> {
    let confirmed = board.events(Some("confirmed"));
    confirmed
        .iter()
        .map(|event| event.get("seen").expect("how it was seen").clone())
        .collect()
}

#[test]
fn a_note_confirms_a_hand_back_the_session_read_with_show() {
    let board = setup();
    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
    board.show("s1");
    assert_pending(&board, "s1", "merge-pr-1");

    write_note(&board);

    assert_confirmed(&board, "s1", "merge-pr-1");
    assert_eq!(seen(&board), [json!("show")]);
}

#[test]
fn a_note_written_before_the_session_can_have_seen_the_hand_back_does_not_confirm_it() {
    let board = setup();
    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

    write_note(&board);

    assert_pending(&board, "s1", "merge-pr-1");
}

#[test]
fn reading_the_board_without_show_does_not_count_as_the_session_having_seen_the_hand_back() {
    let board = setup();
    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
    board.api("GET", "board", None);
    board.api("GET", "sessions/s1", None);

    write_note(&board);

    assert_pending(&board, "s1", "merge-pr-1");
}

#[test]
fn a_note_does_not_confirm_an_answer_the_user_gave_after_the_one_the_session_saw() {
    let board = setup();
    board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
    board.show("s1");
    board.hand_back("s1", "pick-ttl", &json!({"answer": "1h"}));

    board.item(
        "s1",
        "pick-ttl",
        &json!({"note": "5m is too short for this cache"}),
    );

    assert_pending(&board, "s1", "pick-ttl");
}

#[test]
fn closing_the_item_confirms_a_hand_back_the_session_has_not_seen() {
    let board = setup();
    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

    board.item("s1", "merge-pr-1", &json!({"status": "done"}));

    assert_confirmed(&board, "s1", "merge-pr-1");
    assert_eq!(seen(&board), [Value::Null]);
}

#[test]
fn a_write_to_another_item_does_not_confirm_the_hand_back() {
    let board = setup();
    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
    board.show("s1");

    board.item("s1", "pick-ttl", &json!({"why": "changed"}));

    assert_pending(&board, "s1", "merge-pr-1");
}

#[test]
fn a_deploy_request_stays_pending_until_its_row_leaves_requested() {
    let board = Board::serving();
    board.make_hub("hub");
    board.request_deploy(&pull_url("acme-garden-search", 412));
    board.show("hub");

    board.item("hub", ROW, &json!({"title": "Cache plant names"}));
    assert_pending(&board, "hub", ROW);

    board.item("hub", ROW, &json!({"deployState": "merging"}));
    assert_confirmed(&board, "hub", ROW);
}
