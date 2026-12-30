//! How the user's input stays pending until the session acts on it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use crate::common::*;
use serde_json::{Value, json};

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
fn neither_reading_the_board_nor_a_note_confirms_a_hand_back() {
    let board = setup();
    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
    board.api("GET", "board", None);
    board.show("s1");

    write_note(&board);

    assert_pending(&board, "s1", "merge-pr-1");
    assert_eq!(seen(&board), Vec::<Value>::new());
}

#[test]
fn closing_the_item_confirms_a_hand_back_that_was_not_typed() {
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

    board.item("s1", "pick-ttl", &json!({"why": "changed"}));

    assert_pending(&board, "s1", "merge-pr-1");
}

#[test]
fn a_deploy_request_stays_pending_until_its_row_leaves_requested() {
    let board = Board::serving();
    board.make_hub("hub");
    board.request_deploy(&pull_url("acme-garden-search", 412));
    let hub = board.page_session("hub");
    let row = hub["items"][0]["id"].as_str().expect("the entry's id");

    board.sb_ok_as("hub", &["deployment", "list", "--session", "hub"]);
    board.sb_ok_as("hub", &["deployment", "show", "--session", "hub", row]);
    assert_pending(&board, "hub", row);

    board.deployment_state("hub", row, "merging");
    assert_confirmed(&board, "hub", row);
}
