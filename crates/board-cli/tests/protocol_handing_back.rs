//! What the user hands back on the page, and what the watcher of the session of the board
//! reports of it, and an agent marking an action done through `sb done`.

mod common;

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use common::*;
use jiff::Timestamp;
use serde_json::{Value, json};

/// The time of an event, which the server logs as an RFC 3339 string.
fn at(event: &Value) -> Timestamp {
    event["at"]
        .as_str()
        .and_then(|at| at.parse().ok())
        .unwrap_or_else(|| panic!("an event with a time: {event}"))
}

mod handing_back {
    use super::*;

    /// A board with session `s1`, which has an action and a decision open.
    fn board() -> Board {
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

    #[test]
    fn a_done_action_is_reported() {
        let board = board();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        board.assert_reports("s1", &["merge-pr-1: done"]);
    }

    #[test]
    fn everything_handed_back_since_the_last_watcher_is_reported_at_once() {
        let board = board();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));

        board.assert_reports("s1", &["merge-pr-1: done", "pick-ttl: answer \"5m\""]);
    }

    #[test]
    fn a_waiting_watcher_is_answered_without_waiting_for_its_next_poll() {
        let board = board();
        let mut watcher = board.start_listening_watcher("s1");

        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        let result = watcher.result(REPORT_TIMEOUT);

        assert_eq!(result, Some(Output::of(0, "merge-pr-1: done\n")));
        // Measured on the server, between its two events, so that neither the start nor the end
        // of a process on a busy machine counts: a watcher that polled would take up to 2 s.
        let handed_back = board.wait_for_events("handed_back", 1, REPORT_TIMEOUT);
        let delivered = board.wait_for_events("delivered", 1, REPORT_TIMEOUT);
        assert_eq!(handed_back.len(), 1, "{handed_back:?}");
        assert_eq!(delivered.len(), 1, "{delivered:?}");
        let taken = at(&delivered[0]) - at(&handed_back[0]);
        assert!(
            taken.as_secs_f64() < 1.0,
            "the watcher was answered after {taken}"
        );
    }

    #[test]
    fn an_item_left_open_with_a_note_is_reported_again_only_when_the_user_changes_it() {
        let board = board();
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        board.assert_reports("s1", &["pick-ttl: answer \"5m\""]);
        board.item(
            "s1",
            "pick-ttl",
            &json!({"note": "5m is too short for this cache"}),
        );

        board.assert_keeps_watching("s1");

        board.hand_back("s1", "pick-ttl", &json!({"answer": "1h"}));
        board.assert_reports("s1", &["pick-ttl: answer \"1h\""]);
    }

    #[test]
    fn a_second_hand_back_right_after_the_first_is_reported_too() {
        let board = board();
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        assert_eq!(
            board.claim("s1", None)["handedBack"],
            json!([{"id": "pick-ttl", "answer": "5m"}])
        );

        board.hand_back("s1", "pick-ttl", &json!({"answer": "1h"}));

        assert_eq!(
            board.claim("s1", None)["handedBack"],
            json!([{"id": "pick-ttl", "answer": "1h"}])
        );
    }

    #[test]
    fn input_on_a_closed_item_is_not_reported() {
        let board = board();
        board.item("s1", "merge-pr-1", &json!({"status": "done"}));
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        board.assert_keeps_watching("s1");
    }

    #[test]
    fn an_unchecked_action_is_not_reported() {
        let board = board();
        board.hand_back("s1", "merge-pr-1", &json!({"done": false}));

        board.assert_keeps_watching("s1");
    }

    #[test]
    fn a_watcher_that_asks_for_no_wait_is_answered_at_once() {
        let board = board();
        let asked = Instant::now();

        let reply = board.claim("s1", Some(&json!({"watcher": "w1", "start": true})));

        assert_eq!(
            reply,
            json!({"handedBack": [], "requests": [], "watching": 2})
        );
        assert!(
            asked.elapsed() < AT_ONCE,
            "answered after {:?}",
            asked.elapsed()
        );
    }

    #[test]
    fn a_held_request_is_answered_with_nothing_once_its_wait_is_over() {
        let board = board();
        let asked = Instant::now();

        let reply = board.claim(
            "s1",
            Some(&json!({"watcher": "w1", "start": true, "wait": 0.5})),
        );

        assert_eq!(
            reply,
            json!({"handedBack": [], "requests": [], "watching": 2, "wait": 0.5})
        );
        assert!(
            asked.elapsed() >= Duration::from_millis(500),
            "answered after {:?}",
            asked.elapsed()
        );
    }
}

mod an_agent_marking_an_action_done {
    use super::*;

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
    fn the_session_of_the_board_is_woken_with_it_and_what_the_agent_did() {
        let board = board();
        let mut watcher = board.start_listening_watcher("s1");

        let out = board.sb_ok(&[
            "done",
            "--session",
            "s1",
            "rotate-key",
            "rotated it, the \"old\" one is revoked",
        ]);

        assert!(out.contains("rotate-key is marked done"), "{out}");
        assert_eq!(
            watcher.result(REPORT_TIMEOUT),
            Some(Output::of(
                0,
                "rotate-key: done by an agent \"rotated it, the \\\"old\\\" one is revoked\"\n"
            ))
        );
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
        board.assert_reports("s1", &["rotate-key: done"]);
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
}
