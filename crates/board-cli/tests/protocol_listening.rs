//! When the board counts a session as listening, as running and as unwatched, driven over HTTP
//! and through `sb` against a server of its own.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use common::Board;
use serde_json::json;

fn board_with_session(env: &[(&str, &str)]) -> Board {
    let board = Board::serving_with(env);
    board.session("s1", &json!({}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    board
}

mod listening {
    use std::time::Duration;

    use super::*;
    use common::{REPORT_TIMEOUT, wait_until};

    fn setup() -> Board {
        board_with_session(&[])
    }

    #[test]
    fn a_session_listens_while_its_watcher_waits() {
        let board = setup();
        assert_eq!(board.show("s1")["listening"], false);

        let _watcher = board.start_listening_watcher("s1");
        std::thread::sleep(Duration::from_secs(1));

        assert_eq!(board.show("s1")["listening"], true);
    }

    #[test]
    fn a_session_stops_listening_when_its_watcher_reports() {
        let board = setup();
        let mut watcher = board.start_listening_watcher("s1");

        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        assert!(watcher.result(REPORT_TIMEOUT).is_some());

        assert!(wait_until(Duration::from_secs(1), || {
            board.show("s1")["listening"] == false
        }));
    }

    #[test]
    fn a_session_stops_listening_when_its_watcher_is_killed() {
        let board = setup();
        let mut watcher = board.start_listening_watcher("s1");

        watcher.kill();

        assert!(wait_until(Duration::from_secs(3), || {
            board.show("s1")["listening"] == false
        }));
    }

    #[test]
    fn a_session_whose_watcher_has_just_reported_does_not_count_as_unwatched() {
        let board = setup();
        let mut watcher = board.start_listening_watcher("s1");
        board.hand_back("s1", "merge-pr-1", &json!({"done": true}));
        assert!(watcher.result(REPORT_TIMEOUT).is_some());
        assert!(wait_until(REPORT_TIMEOUT, || {
            board.page_session("s1")["listening"] == false
        }));

        assert_eq!(board.page_session("s1")["unwatched"], false);
    }
}

mod lifelines {
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    use super::*;
    use common::{REPORT_TIMEOUT, wait_until};

    /// A process to stand for the Claude Code of a session, killed when the test ends.
    struct ClaudeCode(Child);

    impl ClaudeCode {
        fn start() -> Self {
            Self(
                Command::new("sleep")
                    .arg("60")
                    .stdin(Stdio::null())
                    .spawn()
                    .expect("sleep runs"),
            )
        }

        fn pid(&self) -> String {
            self.0.id().to_string()
        }
    }

    impl Drop for ClaudeCode {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn a_session_command_marks_the_session_as_running_until_its_claude_code_exits() {
        let board = Board::serving();
        let claude_code = ClaudeCode::start();
        let pid = claude_code.pid();
        let env = [
            ("SESSION_BOARD_LIFELINE", "on"),
            ("CLAUDE_PID", pid.as_str()),
        ];

        let output = board.sb_with(&["session", "s1", "{}"], "", &env);
        assert!(output.success(), "{}", output.stderr);
        assert!(wait_until(REPORT_TIMEOUT, || {
            board.page_session("s1")["live"] == true
        }));
        // Under a Claude Code the lifeline follows that one instead, which outlives the test.
        let output = board.sb_with(&["ended"], &json!({"session_id": "s1"}).to_string(), &env);
        assert!(output.success(), "{}", output.stderr);

        assert!(wait_until(REPORT_TIMEOUT, || {
            board.page_session("s1")["live"] == false
        }));
    }

    #[test]
    fn a_command_of_a_caller_that_is_no_session_marks_none_as_running() {
        let board = Board::serving();
        let claude_code = ClaudeCode::start();
        let pid = claude_code.pid();
        let env = [
            ("SESSION_BOARD_LIFELINE", "off"),
            ("CLAUDE_PID", pid.as_str()),
        ];

        let output = board.sb_with(&["session", "s1", "{}"], "", &env);
        assert!(output.success(), "{}", output.stderr);
        std::thread::sleep(Duration::from_secs(1));

        assert_eq!(board.page_session("s1")["live"], false);
    }
}

mod a_session_long_without_a_watcher {
    use std::time::Duration;

    use super::*;
    use common::{REPORT_TIMEOUT, wait_until};

    const UNWATCHED_AFTER_SECONDS: u64 = 1;

    fn setup() -> Board {
        board_with_session(&[(
            "SESSION_BOARD_UNWATCHED_AFTER_SECONDS",
            &UNWATCHED_AFTER_SECONDS.to_string(),
        )])
    }

    #[test]
    fn counts_as_unwatched() {
        let board = setup();
        let mut watcher = board.start_listening_watcher("s1");
        watcher.stop();

        assert!(wait_until(REPORT_TIMEOUT, || {
            board.page_session("s1")["unwatched"] == true
        }));
    }

    #[test]
    fn does_not_while_its_watcher_waits() {
        let board = setup();
        let _watcher = board.start_listening_watcher("s1");
        std::thread::sleep(Duration::from_secs(UNWATCHED_AFTER_SECONDS + 1));

        assert_eq!(board.page_session("s1")["unwatched"], false);
    }
}
