//! How the server keeps the board files: their format version, how it writes them, and that it
//! is their only writer.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::net::{Ipv4Addr, TcpStream};

use common::{Board, START_TIMEOUT, free_port};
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

/// A board file in a format the server does not read, found by a server that starts, beside one
/// it reads.
mod an_unreadable_board {
    use super::*;

    const READS: &str = "and this board server reads version 1 only";

    /// The files of the unreadable boards, by session id.
    fn unreadable_files() -> [(&'static str, String); 2] {
        let without = json!({"session": {"title": "no version"}, "items": {}});
        let newer = json!({"version": BOARD_VERSION + 1, "session": {}, "items": {}});
        [
            ("newer", newer.to_string()),
            ("without", without.to_string()),
        ]
    }

    fn setup() -> (Board, Value) {
        let board = Board::serving();
        board.session("good", &json!({"title": "test session"}));
        let good = board.show("good");
        board.stop_serving();
        for (sid, text) in unreadable_files() {
            fs::write(board.board_file(sid), text).expect("a board file");
        }
        board.start_serving();
        (board, good)
    }

    fn assert_files_are_as_written(board: &Board) {
        for (sid, text) in unreadable_files() {
            assert_eq!(
                fs::read_to_string(board.board_file(sid)).expect("a board file"),
                text,
                "{sid}"
            );
        }
    }

    #[test]
    fn is_named_with_the_reason_and_leaves_the_other_boards_as_they_were() {
        let (board, good) = setup();

        let page = board.api("GET", "board", None);

        assert_eq!(
            page["unreadable"],
            json!([
                {
                    "id": "newer",
                    "error": format!("its format version is 2, {READS}"),
                    "live": false,
                },
                {
                    "id": "without",
                    "error": format!("it has no format version, {READS}"),
                    "live": false,
                },
            ])
        );
        let [session] = page["sessions"].as_array().expect("a list").as_slice() else {
            panic!("one readable board: {page}");
        };
        assert_eq!(session["id"], "good");
        assert_eq!(board.show("good"), good);
        assert_files_are_as_written(&board);
    }

    #[test]
    fn a_write_of_its_session_is_refused_and_leaves_the_file_as_it_is() {
        let (board, _) = setup();

        for (sid, _) in unreadable_files() {
            let result = board.sb(&["item", "--session", sid, "a", r#"{"title": "t"}"#]);

            assert_eq!(result.code, Some(1), "{result:?}");
            assert!(result.stderr.contains(READS), "{result:?}");
        }
        assert_files_are_as_written(&board);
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
