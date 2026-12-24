//! How the server keeps the board files: their format version, how it writes them, and that it
//! is their only writer.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::net::{Ipv4Addr, TcpStream};

use common::{Board, START_TIMEOUT, free_port, pull_url};
use serde_json::{Value, json};

const BOARD_VERSION: u64 = 1;

fn stored(board: &Board, sid: &str) -> Value {
    let text = fs::read_to_string(board.board_file(sid)).expect("a board file");
    serde_json::from_str(&text).expect("a JSON board file")
}

mod board_files {
    use super::*;

    fn stored_version(board: &Board, sid: &str) -> u64 {
        stored(board, sid)["version"]
            .as_u64()
            .expect("a numeric version")
    }

    #[test]
    fn every_write_stores_the_format_version() {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        assert_eq!(stored_version(&board, "s1"), BOARD_VERSION);

        board.item(
            "s1",
            "merge-pr-1",
            &json!({"kind": "action", "title": "Merge #1"}),
        );
        assert_eq!(stored_version(&board, "s1"), BOARD_VERSION);

        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        assert_eq!(stored_version(&board, "s1"), BOARD_VERSION);
    }
}

/// A board file without a version, whose board and items were last written before writes were
/// numbered.
mod a_board_written_before_board_files_had_a_version {
    use super::*;

    fn setup() -> Board {
        let board = Board::serving();
        let unversioned = json!({
            "session": {"title": "from before", "archived": false, "updatedAt": "2026-12-01T16:00:00Z"},
            "items": {
                "deploy-acme-garden-search-412": {
                    "kind": "deploy",
                    "status": "done",
                    "url": pull_url("acme-garden-search", 412),
                    "deployState": "succeeded",
                    "updatedAt": "2026-12-01T15:00:00Z",
                },
                "merge-pr-1": {
                    "kind": "action",
                    "title": "Merge #1",
                    "status": "done",
                    "user": {"done": true, "at": "2026-12-01T14:00:00Z"},
                },
            },
        });
        fs::create_dir_all(board.state_file("boards")).expect("the boards directory");
        fs::write(board.board_file("s1"), unversioned.to_string()).expect("a board file");
        board
    }

    #[test]
    fn is_read_and_shown() {
        let board = setup();

        let page = board.api("GET", "board", None);

        assert_eq!(page["unreadable"], json!([]));
        assert_eq!(board.show("s1").get("title"), None);
    }

    #[test]
    fn its_deployments_are_found() {
        let board = setup();

        let (status, reply) = board
            .http(
                "GET",
                &format!(
                    "/api/deploy-requests?url={}",
                    pull_url("acme-garden-search", 412)
                ),
                None,
            )
            .expect("an answer");

        assert_eq!(status, 200);
        assert_eq!(reply["session"], "s1");
        assert_eq!(reply["item"]["deployState"], "succeeded");
    }

    #[test]
    fn is_left_as_it_is_on_disk_until_its_board_is_written() {
        let board = setup();
        let before = fs::read_to_string(board.board_file("s1")).expect("a board file");

        board.api("GET", "board", None);
        board.api("GET", "sessions/s1", None);
        assert_eq!(
            fs::read_to_string(board.board_file("s1")).expect("a board file"),
            before
        );

        board.item("s1", "merge-pr-1", &json!({"why": "resumed"}));
        let after = stored(&board, "s1");
        assert_eq!(after["version"], BOARD_VERSION);
        assert_eq!(after["session"]["title"], "from before");
        let mut items: Vec<&String> = after["items"].as_object().expect("items").keys().collect();
        items.sort();
        assert_eq!(items, ["deploy-acme-garden-search-412", "merge-pr-1"]);
    }
}

mod a_board_of_a_newer_format {
    use super::*;

    fn setup() -> (Board, String) {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        let mut newer = stored(&board, "s1");
        newer["version"] = json!(BOARD_VERSION + 1);
        let newer = newer.to_string();
        fs::write(board.board_file("s1"), &newer).expect("a board file");
        (board, newer)
    }

    #[test]
    fn is_named_as_unreadable_with_the_reason() {
        let (board, _) = setup();

        let page = board.api("GET", "board", None);

        let [unreadable] = page["unreadable"].as_array().expect("a list").as_slice() else {
            panic!("one unreadable board: {page}");
        };
        assert_eq!(unreadable["id"], "s1");
        let reason = unreadable["error"].as_str().expect("an error text");
        assert!(
            reason.contains(&format!("format version {}", BOARD_VERSION + 1)),
            "{reason}"
        );
    }

    #[test]
    fn a_write_of_its_session_is_refused_and_leaves_the_file_as_it_is() {
        let (board, newer) = setup();

        let result = board.sb(&["item", "--session", "s1", "a", r#"{"title": "t"}"#]);

        assert_eq!(result.code, Some(1), "{result:?}");
        assert!(
            result.stderr.contains("a newer board server wrote it"),
            "{result:?}"
        );
        assert_eq!(
            fs::read_to_string(board.board_file("s1")).expect("a board file"),
            newer
        );
    }
}

/// A server that crashed while it wrote a board, which leaves the temporary file of the write.
mod a_write_that_a_crash_interrupted {
    use super::*;

    fn setup() -> Board {
        let board = Board::serving();
        board.session("s1", &json!({}));
        board.item("s1", "a", &json!({"title": "before the crash"}));
        board.stop_serving();
        fs::write(
            board.state_file("boards/s1.tmp"),
            r#"{"session": {"title": "after the cr"#,
        )
        .expect("an unfinished write");
        board.start_serving();
        board
    }

    #[test]
    fn leaves_the_board_as_it_was() {
        let board = setup();

        let page = board.api("GET", "board", None);

        assert_eq!(page["unreadable"], json!([]));
        assert_eq!(board.board_item("s1", "a")["title"], "before the crash");
    }

    #[test]
    fn keeps_no_later_write_from_its_board() {
        let board = setup();

        board.item("s1", "a", &json!({"title": "after the crash"}));

        assert_eq!(board.board_item("s1", "a")["title"], "after the crash");
    }
}

/// A board server started on another port than the one that runs, with the same state directory.
mod a_second_server_on_the_same_state_directory {
    use super::*;

    fn setup() -> (Board, String) {
        let board = Board::serving();
        board.session("s1", &json!({"title": "test session"}));
        let other_port = free_port().to_string();
        (board, other_port)
    }

    fn refusal(board: &Board) -> String {
        format!(
            "another board server uses the state directory {}",
            board.state().display()
        )
    }

    #[test]
    fn refuses_to_start_and_the_first_keeps_working() {
        let (board, other_port) = setup();
        let mut second = assert_cmd::Command::from_std(board.command(&["serve"]));
        second
            .env("SESSION_BOARD_PORT", &other_port)
            .timeout(START_TIMEOUT);

        let output = second.output().expect("the second server ends");

        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 on stderr");
        assert!(stderr.contains(&refusal(&board)), "{stderr}");
        board.item(
            "s1",
            "merge-pr-1",
            &json!({"kind": "action", "title": "Merge #1"}),
        );
        let items = board.show("s1")["items"].clone();
        let ids: Vec<&Value> = items
            .as_array()
            .expect("items")
            .iter()
            .map(|item| &item["id"])
            .collect();
        assert_eq!(ids, ["merge-pr-1"]);
    }

    #[test]
    fn a_command_of_a_session_on_another_port_starts_nothing_and_writes_nothing() {
        let (board, other_port) = setup();

        let result = board.sb_with(
            &["item", "--session", "s1", "a", r#"{"title": "elsewhere"}"#],
            "",
            &[("SESSION_BOARD_PORT", &other_port)],
        );

        assert_eq!(result.code, Some(1), "{result:?}");
        assert_eq!(
            result.stderr,
            format!(
                "session-board: no board server answers on port {other_port}, and nothing starts \
                 one for this endpoint (SESSION_BOARD_STATE or SESSION_BOARD_PORT is set without \
                 SESSION_BOARD_SERVICE); run `session-board serve` with the same settings\n"
            )
        );
        let port: u16 = other_port.parse().expect("a port number");
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
        assert_eq!(board.show("s1")["items"], json!([]));
    }
}
