//! An agent marking an action done through `sb done`.

mod common;

use std::collections::BTreeSet;

use common::*;
use serde_json::json;

/// A board with session `s1`, which has an action and a decision open, for an agent the user
/// gave an item's task to, which is not the session of the board.
fn board() -> Board {
    let board = Board::serving();
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "rotate-key",
        &json!({"kind": "action", "title": "Rotate the API key"}),
    );
    board.item(
        "s1",
        "pick-ttl",
        &json!({"kind": "decision", "title": "Pick a TTL"}),
    );
    board
}

#[test]
fn an_agent_can_mark_an_action_done() {
    let board = board();

    let out = board.sb_ok(&[
        "done",
        "--session",
        "s1",
        "rotate-key",
        "rotated it, the \"old\" one is revoked",
    ]);

    assert!(out.contains("rotate-key is marked done"), "{out}");
}

#[test]
fn the_page_can_tell_it_from_a_tick_of_the_user() {
    let board = board();
    board.sb_ok(&["done", "--session", "s1", "rotate-key", "rotated"]);

    let user = &board.page_item("s1", "rotate-key")["user"];

    assert_eq!(
        (&user["done"], &user["by"], &user["note"]),
        (&json!(true), &json!("agent"), &json!("rotated"))
    );
    assert_eq!(board.page_session("s1")["needsYou"], 1);
}

#[test]
fn a_later_tick_of_the_user_is_theirs_alone() {
    let board = board();
    board.sb_ok(&["done", "--session", "s1", "rotate-key", "rotated"]);

    board.hand_back("s1", "rotate-key", &json!({"done": true}));

    let item = board.page_item("s1", "rotate-key");
    let fields: BTreeSet<_> = item["user"]
        .as_object()
        .expect("the input of the user")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(fields, BTreeSet::from(["done", "at", "seq"]));
}

#[test]
fn it_is_logged_as_handed_back_by_an_agent() {
    let board = board();
    board.sb_ok(&["done", "--session", "s1", "rotate-key"]);

    let handed_back = board.wait_for_events("handed_back", 1, REPORT_TIMEOUT);

    assert_eq!(handed_back.len(), 1, "{handed_back:?}");
    assert_eq!(
        (&handed_back[0]["item"], &handed_back[0]["by"]),
        (&json!("rotate-key"), &json!("agent"))
    );
}

#[test]
fn a_decision_cannot_be_marked_done() {
    let board = board();

    let result = board.sb(&["done", "--session", "s1", "pick-ttl"]);

    assert_eq!(result.code, Some(1));
    assert!(
        result.stderr.contains("item pick-ttl is no action"),
        "{}",
        result.stderr
    );
    assert!(board.board_item("s1", "pick-ttl").get("user").is_none());
}

#[test]
fn a_closed_item_is_refused() {
    let board = board();
    board.item("s1", "rotate-key", &json!({"status": "dropped"}));

    let result = board.sb(&["done", "--session", "s1", "rotate-key"]);

    assert_eq!(result.code, Some(1));
    assert!(
        result.stderr.contains("item rotate-key is already dropped"),
        "{}",
        result.stderr
    );
}
