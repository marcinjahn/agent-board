//! The event log that measures how the user's input reaches the sessions, against a real board
//! server.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;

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
    fn a_hand_back_is_recorded_under_the_reference_of_its_input() {
        let board = board_with_decision();
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));

        let [handed_back] = board.events(Some("handed_back")).try_into().expect("one");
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
        board.show("s1");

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
                "deliveries": 0,
                "seen": "show",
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
    fn input_is_kept_and_confirmed_all_the_same() {
        let board = Board::serving();
        fs::create_dir(board.state_file("events.jsonl")).expect("a directory for the log");
        test_session(&board, "s1");
        board.item(
            "s1",
            "pick-ttl",
            &json!({"kind": "decision", "title": "Pick a TTL"}),
        );
        board.hand_back("s1", "pick-ttl", &json!({"answer": "5m"}));
        assert_eq!(board.page_item("s1", "pick-ttl")["pending"], true);

        board.item("s1", "pick-ttl", &json!({"status": "done"}));

        assert_eq!(board.page_item("s1", "pick-ttl").get("pending"), None);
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
        board.make_hub("hub");
        board.request_deploy(&default_pull_url());
        board.request_deploy(&default_pull_url());
        board.request_deploy(&foreign_pull_url());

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
        let [sent] = board
            .wait_for_events("typed_sent", 1, REPORT_TIMEOUT)
            .try_into()
            .expect("one");
        assert_eq!(sent["ref"], reference);
    }

    #[test]
    fn a_request_is_recorded_as_confirmed_when_the_hub_takes_it_out_of_requested() {
        let board = Board::serving();
        board.make_hub("hub");
        board.request_deploy(&default_pull_url());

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
        board.make_hub("old");
        board.request_deploy(&default_pull_url());
        board.make_ended("old");
        board.make_hub("new");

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

mod log_size {
    use super::*;

    const FILLER_BYTES: usize = 5 * 1024 * 1024;

    #[test]
    fn a_full_log_moves_to_one_previous_generation() {
        let board = Board::serving();
        let log = board.state_file("events.jsonl");
        let line = format!(
            "{}\n",
            json!({"at": "2026-01-01T00:00:00.000Z", "event": "handed_back", "session": "old"})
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
    }
}
