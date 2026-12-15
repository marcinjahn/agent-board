//! How the user's input stays pending until the session acts on it, and what the session's next
//! watcher gets while the session has yet to confirm it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::thread::sleep;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};

/// The values of `item` under `keys`, in that order.
fn picked(item: &Value, keys: &[&str]) -> Value {
    Value::Array(keys.iter().map(|key| item[*key].clone()).collect())
}

/// A running board with session `s1`, which has an action open.
fn board_with_session(board: Board) -> Board {
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    board
}

/// What a newly started watcher of that name gets.
fn claim_as(board: &Board, sid: &str, watcher: &str) -> Value {
    board.claim(sid, Some(&json!({"watcher": watcher, "start": true})))
}

mod input_stays_pending_until_the_session_acts {
    use super::*;

    fn setup() -> Board {
        board_with_session(Board::serving())
    }

    #[test]
    fn a_hand_back_claimed_by_a_watcher_that_died_is_reported_by_the_next_watcher() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        board.claim(
            "s1",
            Some(&json!({"watcher": "died-before-the-session-acted"})),
        );

        board.assert_reports("s1", &["merge-pr-1: done"]);
    }

    #[test]
    fn a_reported_hand_back_is_reported_again_until_the_session_writes_the_item() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        board.assert_reports("s1", &["merge-pr-1: done"]);

        board.assert_reports("s1", &["merge-pr-1: done"]);

        board.item("s1", "merge-pr-1", &json!({"status": "done"}));
        board.assert_reports("s1", &["nothing left to watch"]);
    }

    #[test]
    fn a_watcher_that_asks_again_after_a_report_is_given_it_again_as_the_same_delivery() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        claim_as(&board, "s1", "w1");

        let again = board.claim("s1", Some(&json!({"watcher": "w1"})));

        assert_eq!(
            again["handedBack"],
            json!([{"id": "merge-pr-1", "done": true}])
        );
        assert_eq!(board.page_item("s1", "merge-pr-1")["deliveries"], 1);
    }

    #[test]
    fn a_hand_back_shows_as_pending_until_the_session_writes_the_item() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        claim_as(&board, "s1", "w1");

        let item = board.board_item("s1", "merge-pr-1");
        assert_eq!(
            picked(&item, &["pending", "deliveries", "unconfirmed"]),
            json!([true, 1, false])
        );

        board.item(
            "s1",
            "merge-pr-1",
            &json!({"note": "the PR is not merged yet"}),
        );
        assert_eq!(board.board_item("s1", "merge-pr-1").get("pending"), None);
    }

    #[test]
    fn a_note_written_before_the_session_can_have_seen_the_hand_back_does_not_confirm_it() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        board.item(
            "s1",
            "merge-pr-1",
            &json!({"note": "the PR is not merged yet"}),
        );

        assert_eq!(board.page_item("s1", "merge-pr-1")["pending"], true);
        assert_eq!(
            claim_as(&board, "s1", "w1")["handedBack"],
            json!([{"id": "merge-pr-1", "done": true}])
        );
    }

    #[test]
    fn a_note_does_not_confirm_an_answer_the_user_gave_after_the_one_the_session_saw() {
        let board = setup();
        board.item(
            "s1",
            "pick-ttl",
            &json!({"kind": "decision", "title": "Pick a TTL"}),
        );
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        board.woken_with("s1", "w1");
        board.hand_back("s1", "pick-ttl", &json!({"answer": "1h"}));

        board.item(
            "s1",
            "pick-ttl",
            &json!({"note": "5m is too short for this cache"}),
        );

        assert_eq!(board.page_item("s1", "pick-ttl")["pending"], true);
        assert_eq!(
            claim_as(&board, "s1", "w2")["handedBack"],
            json!([{"id": "pick-ttl", "answer": "1h"}])
        );
    }

    #[test]
    fn a_note_confirms_a_hand_back_the_session_read_with_show() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        board.show("s1");

        board.item(
            "s1",
            "merge-pr-1",
            &json!({"note": "the PR is not merged yet"}),
        );

        assert_eq!(board.page_item("s1", "merge-pr-1").get("pending"), None);
        assert_eq!(claim_as(&board, "s1", "w1")["handedBack"], json!([]));
        let seen: Vec<_> = board
            .events(Some("confirmed"))
            .iter()
            .map(|event| event["seen"].clone())
            .collect();
        assert_eq!(seen, [json!("show")]);
    }

    #[test]
    fn reading_the_board_without_show_does_not_count_as_the_session_having_seen_the_hand_back() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        board.api("GET", "board", None);
        board.api("GET", "sessions/s1", None);

        board.item(
            "s1",
            "merge-pr-1",
            &json!({"note": "the PR is not merged yet"}),
        );

        assert_eq!(board.page_item("s1", "merge-pr-1")["pending"], true);
    }

    #[test]
    fn closing_the_item_confirms_a_hand_back_the_session_has_not_seen() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        board.item("s1", "merge-pr-1", &json!({"status": "done"}));

        let confirmed = board.events(Some("confirmed"));
        assert_eq!(confirmed.len(), 1);
        assert_eq!(
            confirmed[0].get("seen"),
            Some(&Value::Null),
            "{}",
            confirmed[0]
        );
    }

    #[test]
    fn a_write_to_another_item_does_not_confirm_the_hand_back() {
        let board = setup();
        board.item(
            "s1",
            "pick-ttl",
            &json!({"kind": "decision", "title": "Pick a TTL"}),
        );
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        claim_as(&board, "s1", "w1");

        board.item("s1", "pick-ttl", &json!({"why": "changed"}));

        assert_eq!(
            claim_as(&board, "s1", "w2")["handedBack"],
            json!([{"id": "merge-pr-1", "done": true}])
        );
    }

    /// Wakes the session with the input it holds, each time once its time to confirm is over,
    /// until a watcher gets nothing. Returns what each watcher got.
    fn wake_as_often_as_the_server_does(board: &Board) -> Vec<Value> {
        let mut reports: Vec<Value> = Vec::new();
        while reports.last().is_none_or(|last| last != &json!([])) {
            let watcher = format!("w{}", reports.len() + 1);
            reports.push(board.woken_with("s1", &watcher)["handedBack"].clone());
            // The time to confirm is the very thing being waited out: nothing can be polled.
            sleep(Duration::from_millis(1100));
        }
        reports
    }

    #[test]
    fn a_hand_back_never_confirmed_wakes_the_session_three_times_and_then_shows_as_unconfirmed() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        let reports = wake_as_often_as_the_server_does(&board);

        let delivered = json!([{"id": "merge-pr-1", "done": true}]);
        assert_eq!(
            reports,
            [delivered.clone(), delivered.clone(), delivered, json!([])]
        );
        let session = board.page_session("s1");
        assert_eq!(session["unconfirmed"], 1);
        let items: Vec<_> = session["items"]
            .as_array()
            .expect("the items")
            .iter()
            .map(|item| picked(item, &["pending", "deliveries", "unconfirmed"]))
            .collect();
        assert_eq!(items, [json!([true, 3, true])]);
    }

    #[test]
    fn a_report_that_did_not_wake_the_session_does_not_count_towards_unconfirmed() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        let reports: Vec<_> = (1..=5)
            .map(|number| claim_as(&board, "s1", &format!("died-{number}"))["handedBack"].clone())
            .collect();

        let delivered = json!([{"id": "merge-pr-1", "done": true}]);
        assert_eq!(reports, vec![delivered; 5]);
        let item = board.page_item("s1", "merge-pr-1");
        assert_eq!(
            picked(&item, &["deliveries", "unconfirmed"]),
            json!([1, false])
        );
    }

    #[test]
    fn new_input_on_an_unconfirmed_item_is_reported_again() {
        let board = setup();
        board.item(
            "s1",
            "pick-ttl",
            &json!({"kind": "decision", "title": "Pick a TTL"}),
        );
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        wake_as_often_as_the_server_does(&board);
        assert_eq!(board.page_session("s1")["unconfirmed"], 1);

        board.hand_back("s1", "pick-ttl", &json!({"answer": "1h"}));

        assert_eq!(
            claim_as(&board, "s1", "w4")["handedBack"],
            json!([{"id": "pick-ttl", "answer": "1h"}])
        );
        assert_eq!(board.show("s1")["unconfirmed"], 0);
    }

    #[test]
    fn a_deploy_request_stays_pending_while_the_hub_writes_the_item_but_leaves_it_requested() {
        let board = setup();
        let url = pull_url("acme-garden-search", 412);
        let mut hub = board.make_hub("hub");
        board.request_deploy(&url);
        hub.result(REPORT_TIMEOUT).expect("the hub watcher ended");

        board.item(
            "hub",
            "deploy-acme-garden-search-412",
            &json!({"title": "Cache plant names"}),
        );

        assert_eq!(
            board.board_item("hub", "deploy-acme-garden-search-412")["pending"],
            true
        );
        board.assert_reports(
            "hub",
            &[&format!("deploy-acme-garden-search-412: requested {url}")],
        );
    }

    #[test]
    fn a_deploy_request_claimed_by_a_watcher_that_died_is_reported_until_it_leaves_requested() {
        let board = setup();
        let url = pull_url("acme-garden-search", 412);
        board.make_hub_that_was_answered("hub");
        board.request_deploy(&url);
        board.claim(
            "hub",
            Some(&json!({"watcher": "died-before-the-session-acted", "start": true})),
        );

        board.assert_reports(
            "hub",
            &[&format!("deploy-acme-garden-search-412: requested {url}")],
        );

        board.item(
            "hub",
            "deploy-acme-garden-search-412",
            &json!({"deployState": "merging"}),
        );
        board.assert_keeps_watching("hub");
    }
}

mod a_session_woken_with_input {
    use super::*;

    fn setup() -> Board {
        board_with_session(Board::serving_with(&[(
            "SESSION_BOARD_REDELIVER_AFTER_SECONDS",
            NEVER_REDELIVER_SECONDS,
        )]))
    }

    #[test]
    fn is_not_woken_with_it_again_by_the_watcher_it_starts_next() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        board.assert_reports("s1", &["merge-pr-1: done"]);
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);

        board.assert_keeps_watching("s1");

        let item = board.page_item("s1", "merge-pr-1");
        assert_eq!(
            picked(&item, &["pending", "deliveries", "unconfirmed"]),
            json!([true, 1, false])
        );
    }

    #[test]
    fn a_hub_is_told_of_a_deploy_request_once_while_it_handles_it() {
        let board = setup();
        let url = pull_url("acme-garden-search", 412);
        let mut hub = board.make_hub("hub");
        board.request_deploy(&url);
        assert_eq!(
            hub.result(REPORT_TIMEOUT),
            Some(Output::of(
                0,
                &format!("deploy-acme-garden-search-412: requested {url}\n")
            ))
        );
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);

        for _ in 0..3 {
            board.assert_keeps_watching("hub");
        }

        let item = board.page_item("hub", "deploy-acme-garden-search-412");
        assert_eq!(
            picked(&item, &["deliveries", "unconfirmed"]),
            json!([1, false])
        );
        assert_eq!(board.events(Some("delivered")).len(), 1);
    }

    #[test]
    fn is_woken_at_once_when_the_watcher_that_had_the_input_ended_without_reporting_it() {
        let board = setup();
        for reason in ["signal", "superseded", "error"] {
            board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
            let ended = format!("ended-by-{reason}");
            claim_as(&board, "s1", &ended);
            board.end_watcher("s1", &ended, reason);

            let next_watcher = board.woken_with("s1", &format!("after-{reason}"));

            assert_eq!(
                next_watcher["handedBack"],
                json!([{"id": "merge-pr-1", "done": true}]),
                "{reason}"
            );
            assert_eq!(
                board.page_item("s1", "merge-pr-1")["deliveries"],
                1,
                "{reason}"
            );
        }
    }

    #[test]
    fn is_woken_at_once_when_the_watcher_that_had_the_input_vanished() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        claim_as(&board, "s1", "killed");

        let next_watcher = claim_as(&board, "s1", "w2");

        assert_eq!(
            next_watcher["handedBack"],
            json!([{"id": "merge-pr-1", "done": true}])
        );
        assert_eq!(board.page_item("s1", "merge-pr-1")["deliveries"], 1);
    }

    #[test]
    fn shows_as_delivered_and_not_as_unconfirmed_while_it_has_its_time_to_confirm() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        board.woken_with("s1", "w1");

        let item = board.page_item("s1", "merge-pr-1");

        assert_eq!(
            picked(&item, &["pending", "deliveries", "woken", "unconfirmed"]),
            json!([true, 1, true, false])
        );
    }

    #[test]
    fn does_not_show_as_woken_while_the_watcher_that_has_the_input_has_not_ended_with_it() {
        let board = setup();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        claim_as(&board, "s1", "w1");

        let item = board.page_item("s1", "merge-pr-1");

        assert_eq!(picked(&item, &["deliveries", "woken"]), json!([1, false]));
    }
}
