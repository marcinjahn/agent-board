//! Nothing but the checkout's `bin/board-server` starts a board server: with that entry path
//! missing, neither a command of a session nor its watcher brings one up.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Child, Stdio};
use std::thread::sleep;
use std::time::Duration;

use common::Board;
use rustix::process::{Pid, Signal, kill_process_group};

/// Long enough for a watcher to have made its first try and to have ended if that were final.
const WATCHING: Duration = Duration::from_secs(4);

/// A watcher in a process group of its own, which is killed with everything it started when
/// dropped.
struct Watcher {
    child: Child,
}

impl Watcher {
    fn start(board: &Board, sid: &str) -> Self {
        let child = board
            .command(&["watch", sid])
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the watcher starts");
        Self { child }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = kill_process_group(Pid::from_child(&self.child), Signal::KILL);
        let _ = self.child.wait();
    }
}

#[test]
fn a_command_that_needs_the_server_fails_and_starts_none() {
    let board = Board::without_board_server();

    let output = board.sb(&["session", "s1", "{}"]);

    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    let stderr = board.redact(&output.stderr);
    assert!(
        stderr.contains("the board server did not start on port [port]"),
        "{stderr}"
    );
    assert!(stderr.contains("if the port is taken, "), "{stderr}");
    assert!(
        stderr
            .lines()
            .any(|line| line == "session-board: the board server did not start on port [port]"),
        "{stderr}"
    );
    assert!(!board.answers());
}

#[test]
fn a_watcher_keeps_retrying_and_starts_no_server() {
    let board = Board::without_board_server();
    let mut watcher = Watcher::start(&board, "s1");

    sleep(WATCHING);

    assert_eq!(
        watcher.child.try_wait().expect("the watcher's status"),
        None,
        "the watcher ended"
    );
    assert!(!board.answers());
    let log = fs::read_to_string(board.state_file("server.log")).expect("a server log");
    let expected = format!(
        "setsid: failed to execute {}/bin/board-server: No such file or directory",
        board.checkout().display()
    );
    assert!(log.contains(&expected), "{log}");
}
