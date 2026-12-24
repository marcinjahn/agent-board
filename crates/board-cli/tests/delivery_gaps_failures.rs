//! A board that is not readable, or that cannot be shown.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;

use common::*;
use serde_json::{Value, json};

fn ids(sessions: &Value) -> Vec<&str> {
    sessions
        .as_array()
        .expect("a list")
        .iter()
        .map(|session| session["id"].as_str().expect("an id"))
        .collect()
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

        let output = board.sb(&["item", "--session", "broken", "a", r#"{"title": "t"}"#]);

        assert_eq!(output.code, Some(1));
        assert!(output.stderr.contains("could not be read"), "{output:?}");
        assert_eq!(
            fs::read_to_string(board.board_file("broken")).expect("the board file"),
            BROKEN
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
            json!({"error": "the board server failed on GET /api/sessions/odd; see its log"})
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
