//! The event log that measures how the user's input reaches the sessions, and `session-board
//! stats`, against a real board server.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::thread::sleep;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};

/// A session with nothing but a title.
fn test_session(board: &Board, sid: &str) {
    board.session(sid, &json!({"title": "test session"}));
}

/// A plain action, titled with its own id.
fn action(board: &Board, sid: &str, item_id: &str) {
    board.item(
        sid,
        item_id,
        &json!({"kind": "action", "title": item_id.to_owned()}),
    );
}

/// What `sb stats` printed.
fn stats(board: &Board, args: &[&str]) -> Value {
    let mut command = vec!["stats"];
    command.extend_from_slice(args);
    let text = board.sb_ok(&command);
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("JSON ({error}): {text}"))
}

/// The event with its time replaced, which is what differs from run to run.
fn without_time(event: &Value) -> Value {
    let mut event = event.clone();
    event["at"] = Value::Null;
    event
}

/// Whether `text` is a UTC time to the millisecond, such as `2026-01-01T00:00:00.000Z`.
fn is_millisecond_time(text: &str) -> bool {
    const SHAPE: &str = "dddd-dd-ddTdd:dd:dd.dddZ";
    text.len() == SHAPE.len()
        && text.chars().zip(SHAPE.chars()).all(|(found, wanted)| {
            if wanted == 'd' {
                found.is_ascii_digit()
            } else {
                found == wanted
            }
        })
}

mod input_events {
    use super::*;

    /// A running board with session `s1` and a decision open on it.
    fn board_with_decision() -> Board {
        let board = Board::serving();
        test_session(&board, "s1");
        board.item(
            "s1",
            "pick-ttl",
            &json!({"kind": "decision", "title": "Pick a TTL"}),
        );
        board
    }

    #[test]
    fn a_hand_back_and_its_delivery_are_recorded_under_the_same_reference() {
        let board = board_with_decision();
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        board.assert_reports("s1", &["pick-ttl: answer \"5m\""]);

        let [handed_back] = board.events(Some("handed_back")).try_into().expect("one");
        let [delivered] = board.events(Some("delivered")).try_into().expect("one");
        let [started] = board
            .events(Some("watcher_started"))
            .try_into()
            .expect("one");
        let reference = board.board_item("s1", "pick-ttl")["user"]["seq"].clone();
        assert_eq!(
            without_time(&handed_back),
            json!({
                "at": null,
                "event": "handed_back",
                "session": "s1",
                "item": "pick-ttl",
                "ref": reference,
                "kind": "decision",
            })
        );
        assert_eq!(
            without_time(&delivered),
            json!({
                "at": null,
                "event": "delivered",
                "session": "s1",
                "item": "pick-ttl",
                "ref": reference,
                "input": "hand_back",
                "watcher": started["watcher"],
            })
        );
        // The times are fixed-width UTC text, so that they order as text.
        assert!(handed_back["at"].as_str() <= delivered["at"].as_str());
    }

    #[test]
    fn two_hand_backs_on_one_item_have_references_of_their_own() {
        let board = board_with_decision();
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        board.hand_back("s1", "pick-ttl", &json!({"answer": "1h"}));

        let [first, second] = board.events(Some("handed_back")).try_into().expect("two");
        assert_ne!(first["ref"], second["ref"]);
    }

    #[test]
    fn the_write_that_confirms_a_hand_back_is_recorded_under_its_reference() {
        let board = board_with_decision();
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        board.claim("s1", Some(&json!({"watcher": "w1", "start": true})));

        board.item(
            "s1",
            "pick-ttl",
            &json!({"note": "5m is too short for this cache"}),
        );
        board.item("s1", "pick-ttl", &json!({"status": "done"}));

        let [confirmed] = board.events(Some("confirmed")).try_into().expect("one");
        assert_eq!(
            without_time(&confirmed),
            json!({
                "at": null,
                "event": "confirmed",
                "session": "s1",
                "item": "pick-ttl",
                "ref": board.events(Some("handed_back"))[0]["ref"],
                "input": "hand_back",
                "deliveries": 1,
                "seen": "watcher",
            })
        );
    }

    #[test]
    fn input_that_hands_nothing_back_is_not_recorded() {
        let board = board_with_decision();
        action(&board, "s1", "merge-pr-1");

        board.hand_back("s1", "merge-pr-1", &json!({"done": false}));

        assert_eq!(board.events(Some("handed_back")), Vec::<Value>::new());
    }

    #[test]
    fn a_reply_given_again_to_the_watcher_that_lost_it_is_recorded_apart_from_the_delivery() {
        let board = board_with_decision();
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        board.claim("s1", Some(&json!({"watcher": "w1", "start": true})));

        board.claim("s1", Some(&json!({"watcher": "w1", "start": true})));

        let watchers = |name| -> Vec<Value> {
            board
                .events(Some(name))
                .iter()
                .map(|event| event["watcher"].clone())
                .collect()
        };
        assert_eq!(watchers("delivered"), [json!("w1")]);
        assert_eq!(watchers("delivered_again"), [json!("w1")]);
    }

    #[test]
    fn times_are_recorded_to_the_millisecond() {
        let board = board_with_decision();
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));

        let at = board.events(Some("handed_back"))[0]["at"].clone();
        assert!(
            is_millisecond_time(at.as_str().expect("a time as text")),
            "{at}"
        );
    }
}

mod the_event_log_cannot_be_written {
    use super::*;

    #[test]
    fn input_reaches_the_session_all_the_same() {
        let board = Board::serving();
        fs::create_dir(board.state_file("events.jsonl")).expect("a directory for the log");
        test_session(&board, "s1");
        board.item(
            "s1",
            "pick-ttl",
            &json!({"kind": "decision", "title": "Pick a TTL"}),
        );
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));

        board.assert_reports("s1", &["pick-ttl: answer \"5m\""]);

        board.item("s1", "pick-ttl", &json!({"status": "done"}));
        assert!(board.server_log().contains("cannot write"));
    }
}

mod deploy_request_events {
    use super::*;

    fn default_pull_url() -> String {
        pull_url("acme-garden-search", 412)
    }

    fn foreign_pull_url() -> String {
        default_pull_url().replace(DEPLOY_OWNER, "someone-else")
    }

    #[test]
    fn every_deploy_request_is_recorded_with_its_outcome() {
        let board = Board::serving();
        let mut hub = board.make_hub("hub");
        board.request_deploy(&default_pull_url());
        board.request_deploy(&default_pull_url());
        board.request_deploy(&foreign_pull_url());
        assert_eq!(
            hub.result(REPORT_TIMEOUT),
            Some(Output::of(
                0,
                &format!(
                    "deploy-acme-garden-search-412: requested {}\n",
                    default_pull_url()
                )
            ))
        );

        let requested = board.events(Some("deploy_requested"));
        let outcomes: Vec<_> = requested.iter().map(|event| &event["outcome"]).collect();
        assert_eq!(outcomes, ["queued", "unchanged", "refused"]);
        let (queued, refused) = (&requested[0], &requested[2]);
        let reference =
            board.board_item("hub", "deploy-acme-garden-search-412")["requestSeq"].clone();
        assert_eq!(
            (
                &queued["session"],
                &queued["item"],
                &queued["ref"],
                &queued["url"]
            ),
            (
                &json!("hub"),
                &json!("deploy-acme-garden-search-412"),
                &reference,
                &json!(default_pull_url())
            )
        );
        assert_eq!(
            (&refused["status"], &refused["url"]),
            (&json!(403), &json!(foreign_pull_url()))
        );
        let [delivered] = board.events(Some("delivered")).try_into().expect("one");
        assert_eq!(
            (&delivered["input"], &delivered["ref"]),
            (&json!("request"), &reference)
        );
    }

    #[test]
    fn a_request_is_recorded_as_confirmed_when_the_hub_takes_it_out_of_requested() {
        let board = Board::serving();
        let mut hub = board.make_hub("hub");
        board.request_deploy(&default_pull_url());
        hub.result(REPORT_TIMEOUT);

        board.item(
            "hub",
            "deploy-acme-garden-search-412",
            &json!({"title": "Cache plant names"}),
        );
        board.item(
            "hub",
            "deploy-acme-garden-search-412",
            &json!({"deployState": "merging"}),
        );

        let [confirmed] = board.events(Some("confirmed")).try_into().expect("one");
        assert_eq!(
            (&confirmed["item"], &confirmed["ref"], &confirmed["input"]),
            (
                &json!("deploy-acme-garden-search-412"),
                &board.events(Some("deploy_requested"))[0]["ref"],
                &json!("request")
            )
        );
    }

    #[test]
    fn a_request_taken_over_from_a_hub_that_ended_is_recorded_as_withdrawn_there() {
        let board = Board::serving();
        let mut old = board.make_hub("old");
        board.request_deploy(&default_pull_url());
        old.result(REPORT_TIMEOUT);
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);
        board.make_ended("old");
        let _new = board.make_hub("new");

        board.request_deploy(&default_pull_url());

        let [first, second] = board
            .events(Some("deploy_requested"))
            .try_into()
            .expect("two");
        let [withdrawn] = board
            .events(Some("deploy_request_withdrawn"))
            .try_into()
            .expect("one");
        assert_eq!(
            (&withdrawn["session"], &withdrawn["ref"]),
            (&json!("old"), &first["ref"])
        );
        assert_eq!(
            (&second["session"], &second["outcome"]),
            (&json!("new"), &json!("queued"))
        );
    }
}

mod watcher_end_reasons {
    use super::*;

    /// A running board with session `s1` and an action open on it.
    fn board_with_action() -> Board {
        let board = Board::serving();
        test_session(&board, "s1");
        action(&board, "s1", "merge-pr-1");
        board
    }

    /// The reason and the detail the one watcher that ran gave when it ended.
    fn end_of_only_watcher(board: &Board) -> (String, String) {
        let [started] = board
            .events(Some("watcher_started"))
            .try_into()
            .expect("one");
        let [ended] = board
            .wait_for_events("watcher_ended", 1, REPORT_TIMEOUT)
            .try_into()
            .expect("one");
        assert_eq!(
            (&ended["session"], &ended["watcher"]),
            (&json!("s1"), &started["watcher"])
        );
        let text = |key: &str| ended[key].as_str().expect("text").to_owned();
        (text("reason"), text("detail"))
    }

    fn ended_with(reason: &str, detail: &str) -> (String, String) {
        (reason.to_owned(), detail.to_owned())
    }

    #[test]
    fn a_hand_back() {
        let board = board_with_action();
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        board.watch("s1", REPORT_TIMEOUT);

        assert_eq!(
            end_of_only_watcher(&board),
            ended_with("handed_back", "merge-pr-1")
        );
    }

    #[test]
    fn a_deploy_request() {
        let board = board_with_action();
        board.session("s1", &json!({"acceptsDeployRequests": true}));
        board.claim("s1", None);
        board.request_deploy(&pull_url("acme-garden-search", 412));
        board.watch("s1", REPORT_TIMEOUT);

        assert_eq!(
            end_of_only_watcher(&board),
            ended_with("requested", "deploy-acme-garden-search-412")
        );
    }

    #[test]
    fn nothing_left_to_watch() {
        let board = board_with_action();
        board.item("s1", "merge-pr-1", &json!({"status": "done"}));
        board.watch("s1", REPORT_TIMEOUT);

        assert_eq!(end_of_only_watcher(&board), ended_with("nothing_left", ""));
    }

    #[test]
    fn an_error_with_its_message() {
        let board = board_with_action();
        fs::remove_file(board.board_file("s1")).expect("the board file");
        board.watch("s1", REPORT_TIMEOUT);

        let (reason, detail) = end_of_only_watcher(&board);
        assert_eq!(reason, "error");
        assert!(detail.contains("session s1 has no board yet"), "{detail}");
    }

    #[test]
    fn a_newer_watcher() {
        let board = board_with_action();
        let mut older = board.start_listening_watcher("s1");
        let _newer = board.start_watcher("s1");
        older.result(REPORT_TIMEOUT);

        let ended = board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);

        let reasons: Vec<_> = ended
            .iter()
            .map(|event| (&event["watcher"], &event["reason"]))
            .collect();
        assert_eq!(
            reasons,
            [(
                &board.events(Some("watcher_started"))[0]["watcher"],
                &json!("superseded")
            )]
        );
    }

    #[test]
    fn an_unknown_reason_is_refused() {
        let board = board_with_action();

        let answer = board.http(
            "POST",
            "/api/sessions/s1/watchers/w1/ended",
            Some(&json!({"reason": "bored"})),
        );

        assert_eq!(answer.map(|(status, _)| status), Some(400));
    }
}

mod stats {
    use super::*;

    const LATENCY: Duration = Duration::from_millis(300);

    #[test]
    fn latency_and_redeliveries_of_hand_backs() {
        let board = Board::serving();
        test_session(&board, "s1");
        for item_id in ["a", "b", "c"] {
            action(&board, "s1", item_id);
        }
        board.hand_back("s1", "a", &json!({"done": true}));
        board.hand_back("s1", "b", &json!({"done": true}));
        sleep(LATENCY);
        board.claim("s1", None);
        board.hand_back("s1", "c", &json!({"done": true}));

        let hand_backs = &stats(&board, &[])["handBacks"];

        assert_eq!(
            json!({
                "count": hand_backs["count"],
                "delivered": hand_backs["delivered"],
                "notDelivered": hand_backs["notDelivered"],
                "deliveredMoreThanOnce": hand_backs["deliveredMoreThanOnce"],
            }),
            json!({"count": 3, "delivered": 2, "notDelivered": 1, "deliveredMoreThanOnce": 0})
        );
        let latency = &hand_backs["latencySeconds"];
        assert!(
            latency["max"].as_f64().expect("a number") >= 0.3,
            "{latency}"
        );
        assert!(
            latency["p50"].as_f64() <= latency["max"].as_f64(),
            "{latency}"
        );
    }

    #[test]
    fn confirmations_of_hand_backs_and_their_latency() {
        let board = Board::serving();
        test_session(&board, "s1");
        for item_id in [
            "confirmed",
            "confirmed-unreported",
            "reported-only",
            "untouched",
        ] {
            action(&board, "s1", item_id);
        }
        board.hand_back("s1", "confirmed", &json!({"done": true}));
        board.hand_back("s1", "reported-only", &json!({"done": true}));
        board.claim("s1", None);
        board.hand_back("s1", "confirmed-unreported", &json!({"done": true}));
        board.hand_back("s1", "untouched", &json!({"done": true}));
        sleep(LATENCY);
        board.item("s1", "confirmed", &json!({"status": "done"}));
        board.item("s1", "confirmed-unreported", &json!({"status": "done"}));

        let hand_backs = &stats(&board, &[])["handBacks"];

        assert_eq!(
            (
                &hand_backs["count"],
                &hand_backs["confirmed"],
                &hand_backs["unconfirmed"]
            ),
            (&json!(4), &json!(2), &json!(1))
        );
        let latency = &hand_backs["confirmationLatencySeconds"];
        assert!(
            latency["max"].as_f64().expect("a number") >= 0.3,
            "{latency}"
        );
    }

    #[test]
    fn watcher_end_reasons_and_their_details() {
        let board = Board::serving();
        test_session(&board, "s1");
        action(&board, "s1", "a");
        action(&board, "s1", "b");
        board.hand_back("s1", "a", &json!({"done": true}));
        board.watch("s1", REPORT_TIMEOUT);
        board.item("s1", "a", &json!({"status": "done"}));
        board.watch("missing", REPORT_TIMEOUT);
        let mut watcher = board.start_listening_watcher("s1");
        watcher.stop();
        board.wait_for_events("watcher_ended", 3, REPORT_TIMEOUT);

        let watchers = &stats(&board, &[])["watchers"];

        assert_eq!(watchers["started"], 3);
        assert_eq!(
            watchers["endReasons"],
            json!({"handed_back": 1, "error": 1, "signal": 1})
        );
        assert_eq!(watchers["noEndRecorded"], 0);
        let errors: Vec<_> = watchers["errors"]
            .as_object()
            .expect("a map")
            .keys()
            .collect();
        assert_eq!(
            errors,
            ["session missing has no board yet; create it with `session-board session`"]
        );
        assert_eq!(watchers["signals"], json!({"TERM": 1}));
    }

    #[test]
    fn deploy_request_outcomes() {
        let board = Board::serving();
        let mut hub = board.make_hub("hub");
        board.request_deploy(&pull_url("acme-garden-search", 412));
        board.request_deploy("not a url");
        hub.result(REPORT_TIMEOUT);

        let requests = &stats(&board, &[])["deployRequests"];

        assert_eq!(requests["outcomes"], json!({"queued": 1, "refused": 1}));
        assert_eq!(
            (&requests["count"], &requests["delivered"]),
            (&json!(1), &json!(1))
        );
    }

    #[test]
    fn stats_of_one_session() {
        let board = Board::serving();
        for sid in ["s1", "s2"] {
            test_session(&board, sid);
            action(&board, sid, "a");
            board.hand_back(sid, "a", &json!({"done": true}));
        }

        assert_eq!(stats(&board, &["s2"])["handBacks"]["count"], 1);
    }

    #[test]
    fn an_empty_log() {
        let board = Board::serving();

        let stats = stats(&board, &[]);

        assert_eq!(stats["since"], Value::Null);
        assert_eq!(stats["handBacks"]["count"], 0);
        assert_eq!(stats["handBacks"]["latencySeconds"], Value::Null);
    }
}

mod log_size {
    use super::*;

    const FILLER_BYTES: usize = 5 * 1024 * 1024;

    #[test]
    fn a_full_log_moves_to_one_previous_generation_which_stats_still_read() {
        let board = Board::serving();
        let log = board.state_file("events.jsonl");
        let line = format!(
            "{}\n",
            json!({"at": "2026-01-01T00:00:00.000Z", "event": "watcher_started", "watcher": "old"})
        );
        fs::write(&log, line.repeat(FILLER_BYTES / line.len())).expect("the filler");
        test_session(&board, "s1");
        action(&board, "s1", "a");

        board.hand_back("s1", "a", &json!({"done": true}));
        board.hand_back("s1", "a", &json!({"done": true}));

        assert_eq!(board.events(None).len(), 2);
        let previous = board.state_file("events.jsonl.1");
        let size = fs::metadata(previous)
            .expect("the previous generation")
            .len();
        assert_eq!(
            usize::try_from(size).expect("a size") / line.len(),
            FILLER_BYTES / line.len()
        );
        assert_eq!(stats(&board, &[])["since"], "2026-01-01T00:00:00.000Z");
    }
}
