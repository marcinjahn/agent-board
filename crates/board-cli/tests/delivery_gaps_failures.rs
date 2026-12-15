//! A board that is not readable or cannot be shown, a watcher that a newer one replaces or that
//! meets a failed request, and what a watcher and the server leave on disk.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};

/// A board that runs its server, with session `s1` and an action open on it.
fn board_with_action() -> Board {
    let board = Board::serving();
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    board
}

fn ids(sessions: &Value) -> Vec<&str> {
    sessions
        .as_array()
        .expect("a list")
        .iter()
        .map(|session| session["id"].as_str().expect("an id"))
        .collect()
}

/// The request a watcher makes for the input of `s1`, which the server holds for 2 s, made from a
/// thread of the test: the board itself is not shared between threads.
fn held_input_request(port: u16) -> (u16, Value) {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(REPORT_TIMEOUT))
            .build(),
    );
    let mut response = agent
        .post(format!("http://127.0.0.1:{port}/api/sessions/s1/input"))
        .header("Content-Type", "application/json")
        .send(json!({"watcher": "w1", "start": true, "wait": 2}).to_string())
        .expect("an answer");
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().expect("an answer");
    (status, serde_json::from_str(&text).expect("a JSON answer"))
}

mod a_new_watcher_supersedes_the_old {
    use super::*;

    #[test]
    fn the_older_watcher_ends_quietly_and_the_newer_one_reports() {
        let board = board_with_action();
        let mut older = board.start_listening_watcher("s1");

        let mut newer = board.start_watcher("s1");
        let ended = older
            .result(REPORT_TIMEOUT)
            .expect("the older watcher ended");
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        assert_eq!(ended, Output::of(0, "superseded by a newer watcher\n"));
        assert_eq!(
            newer.result(REPORT_TIMEOUT),
            Some(Output::of(0, "merge-pr-1: done\n"))
        );
    }

    #[test]
    fn the_older_watcher_reports_nothing_that_was_handed_back_before_it_noticed() {
        let board = board_with_action();
        board.claim("s1", Some(&json!({"watcher": "older", "start": true})));
        board.claim("s1", Some(&json!({"watcher": "newer", "start": true})));
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        let reply = board.claim("s1", Some(&json!({"watcher": "older", "wait": 5})));

        assert_eq!(
            (&reply["superseded"], &reply["handedBack"]),
            (&json!(true), &json!([]))
        );
        assert_eq!(
            board.claim("s1", Some(&json!({"watcher": "newer"})))["handedBack"],
            json!([{"id": "merge-pr-1", "done": true}])
        );
    }

    #[test]
    fn a_replaced_watcher_that_starts_again_does_not_take_the_session_back() {
        let board = board_with_action();
        board.claim("s1", Some(&json!({"watcher": "older", "start": true})));
        board.claim("s1", Some(&json!({"watcher": "newer", "start": true})));
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        let reply = board.claim("s1", Some(&json!({"watcher": "older", "start": true})));

        assert_eq!(
            (&reply["superseded"], &reply["handedBack"]),
            (&json!(true), &json!([]))
        );
        assert_eq!(
            board.claim("s1", Some(&json!({"watcher": "newer"})))["handedBack"],
            json!([{"id": "merge-pr-1", "done": true}])
        );
    }

    #[test]
    fn a_start_that_arrives_twice_keeps_the_watcher() {
        let board = board_with_action();
        board.claim("s1", Some(&json!({"watcher": "w1", "start": true})));
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        let reply = board.claim("s1", Some(&json!({"watcher": "w1", "start": true})));

        assert_eq!(
            reply["handedBack"],
            json!([{"id": "merge-pr-1", "done": true}])
        );
    }

    #[test]
    fn the_session_keeps_listening() {
        let board = board_with_action();
        let mut older = board.start_listening_watcher("s1");
        let _newer = board.start_watcher("s1");
        older
            .result(REPORT_TIMEOUT)
            .expect("the older watcher ended");
        board.wait_for_events("watcher_ended", 1, REPORT_TIMEOUT);
        thread::sleep(Duration::from_millis(500));

        assert_eq!(board.show("s1")["listening"], json!(true));
    }
}

mod one_unreadable_board {
    use super::*;

    const BROKEN: &str = "{not json";

    fn setup() -> Board {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        fs::write(board.board_file("broken"), BROKEN).expect("a board that is no JSON");
        board
    }

    #[test]
    fn the_board_lists_the_other_sessions() {
        let board = setup();

        let (status, reply) = board.http("GET", "/api/board", None).expect("a reply");

        assert_eq!(status, 200);
        assert!(ids(&reply["sessions"]).contains(&"s1"), "{reply}");
    }

    #[test]
    fn the_board_names_it_as_unreadable() {
        let board = setup();

        let reply = board.api("GET", "board", None);

        let unreadable = reply["unreadable"].as_array().expect("a list");
        assert_eq!(unreadable.len(), 1, "{reply}");
        assert_eq!(unreadable[0]["id"], "broken");
        let error = unreadable[0]["error"].as_str().expect("an error text");
        assert!(error.starts_with("key must be a string"), "{error}");
        assert!(!ids(&reply["sessions"]).contains(&"broken"), "{reply}");
    }

    #[test]
    fn it_is_logged_once_however_often_it_is_read() {
        let board = setup();

        for _ in 0..3 {
            board.api("GET", "board", None);
        }

        assert_eq!(board.server_log().matches("cannot read").count(), 1);
    }

    #[test]
    fn a_deploy_request_reaches_the_hub() {
        let board = setup();
        board.make_hub("hub");

        let answer = board.request_deploy(&pull_url("repo", 1));

        let (status, reply) = answer.expect("a reply");
        assert_eq!((status, &reply["session"]), (200, &json!("hub")));
    }

    #[test]
    fn a_request_about_it_gets_an_error_reply() {
        let board = setup();

        let (status, reply) = board
            .http("GET", "/api/sessions/broken", None)
            .expect("a reply");

        assert_eq!(status, 500);
        assert!(reply.get("error").is_some(), "{reply}");
    }

    #[test]
    fn a_write_of_its_session_is_refused_and_leaves_the_file_as_it_is() {
        let board = setup();

        let output = board.sb(&["session", "broken", r#"{"title": "t"}"#]);

        assert_eq!(output.code, Some(1));
        assert!(output.stderr.contains("could not be read"), "{output:?}");
        assert_eq!(
            fs::read_to_string(board.board_file("broken")).expect("the board file"),
            BROKEN
        );
    }

    #[test]
    fn a_held_request_that_finds_its_board_unreadable_gets_an_error_reply() {
        let board = setup();
        board.item(
            "s1",
            "merge-pr-1",
            &json!({"kind": "action", "title": "Merge #1"}),
        );
        let intact = fs::read_to_string(board.board_file("s1")).expect("the board file");

        let port = board.port;
        let held = thread::spawn(move || held_input_request(port));
        assert!(
            wait_until(REPORT_TIMEOUT, || board.show("s1")["listening"] == true),
            "the request is not held"
        );
        fs::write(board.board_file("s1"), BROKEN).expect("a board that is no JSON");
        let answer = held.join().expect("the request ends");
        fs::write(board.board_file("s1"), &intact).expect("the board is back");

        let (status, reply) = answer;
        assert_eq!(status, 500);
        let error = reply["error"].as_str().expect("an error text");
        assert!(
            error.contains("the board of session s1 could not be read"),
            "{error}"
        );
    }
}

mod a_board_that_cannot_be_shown {
    use super::*;

    fn setup() -> Board {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        board.session("odd", &json!({"title": "odd session"}));
        board.item(
            "odd",
            "merge-pr-1",
            &json!({"kind": "action", "title": "Merge #1"}),
        );
        let file = board.board_file("odd");
        let mut content: Value =
            serde_json::from_str(&fs::read_to_string(&file).expect("the board file"))
                .expect("a board in JSON");
        content["items"]["merge-pr-1"]["user"] = json!("not an object");
        fs::write(&file, content.to_string()).expect("an odd board file");
        board
    }

    #[test]
    fn a_request_about_it_gets_an_error_reply_and_the_failure_is_logged() {
        let board = setup();

        let (status, reply) = board
            .http("GET", "/api/sessions/odd", None)
            .expect("a reply");

        assert_eq!(status, 500);
        assert_eq!(
            reply,
            json!({"error": "the board server failed on GET /api/sessions/odd; see its server.log"})
        );
        let log = board.server_log();
        assert!(
            log.contains(
                "GET /api/sessions/odd failed:\nitem merge-pr-1 holds a `user` that is no object\n"
            ),
            "{log}"
        );
    }

    #[test]
    fn the_board_lists_it_as_unreadable_beside_the_other_sessions() {
        let board = setup();

        let reply = board.api("GET", "board", None);

        assert_eq!(ids(&reply["sessions"]), ["s1"]);
        assert_eq!(ids(&reply["unreadable"]), ["odd"]);
    }
}

mod a_failed_request {
    use super::*;

    #[test]
    fn the_watcher_keeps_watching_and_reports_later_input() {
        let board = board_with_action();
        let intact = fs::read_to_string(board.board_file("s1")).expect("the board file");
        fs::write(board.board_file("s1"), "{not json").expect("a board that is no JSON");
        let mut watcher = board.start_watcher("s1");
        assert!(
            wait_until(REPORT_TIMEOUT, || board
                .server_log()
                .contains("cannot read")),
            "the server did not meet the board"
        );

        assert_eq!(watcher.result(IDLE), None, "the watcher ended");
        fs::write(board.board_file("s1"), intact).expect("the board is back");
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

        assert_eq!(
            watcher.result(REPORT_TIMEOUT),
            Some(Output::of(0, "merge-pr-1: done\n"))
        );
    }

    // `watch.rs::the_watcher_keeps_watching_across_a_server_restart` covers the restart, and
    // `watch.rs::watching_a_session_without_a_board_fails_at_once` the error that ends a watcher.
}

mod the_files_of_a_watcher {
    use super::*;

    fn directories(board: &Board) -> Vec<PathBuf> {
        let mut directories: Vec<_> = fs::read_dir(board.state_file("watchers"))
            .expect("the watchers directory")
            .map(|entry| entry.expect("a directory entry").path())
            .collect();
        directories.sort();
        directories
    }

    #[test]
    fn are_removed_when_it_ends() {
        let board = board_with_action();
        let mut watcher = board.start_listening_watcher("s1");
        assert_eq!(directories(&board).len(), 1);

        watcher.stop();

        assert_eq!(directories(&board), Vec::<PathBuf>::new());
    }
}
