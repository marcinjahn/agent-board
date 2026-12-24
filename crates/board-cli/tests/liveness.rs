//! When the board counts a session as running, seen by the commands of `sb` that mark it so.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::process::{Child, Command, Stdio};
use std::time::Duration;

use common::{Board, REPORT_TIMEOUT, wait_until};
use serde_json::json;

/// A command of session `s1` that writes its board.
const WRITES: [&str; 5] = ["item", "--session", "s1", "a", r#"{"title": "A"}"#];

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
fn a_command_of_a_session_marks_it_as_running_until_its_claude_code_exits() {
    let board = Board::serving();
    board.session("s1", &json!({}));
    let claude_code = ClaudeCode::start();
    let pid = claude_code.pid();
    let env = [
        ("CLAUDE_CODE_SESSION_ID", "s1"),
        ("CLAUDE_SESSION_BOARD_PROGRAM_PID", pid.as_str()),
        ("CLAUDE_PID", pid.as_str()),
    ];

    let output = board.sb_detached(&WRITES, "", &env);
    assert!(output.success(), "{}", output.stderr);
    assert!(wait_until(REPORT_TIMEOUT, || {
        board.page_session("s1")["live"] == true
    }));
    drop(claude_code);

    assert!(wait_until(REPORT_TIMEOUT, || {
        board.page_session("s1")["live"] == false
    }));
}

#[test]
fn a_command_of_a_caller_that_is_no_session_marks_none_as_running() {
    let board = Board::serving();
    board.session("s1", &json!({}));
    let claude_code = ClaudeCode::start();
    let pid = claude_code.pid();

    let output = board.sb_detached(&WRITES, "", &[("CLAUDE_PID", pid.as_str())]);
    assert!(output.success(), "{}", output.stderr);
    std::thread::sleep(Duration::from_secs(1));

    assert_eq!(board.page_session("s1")["live"], false);
}
