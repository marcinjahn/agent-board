//! Starting and stopping the board server through the `session-board` binary, and the check that
//! `serve` makes first.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::time::{Duration, Instant};

use common::Board;

const LOG_LIMIT: usize = 1024 * 1024;

/// A text of exactly `size` bytes, in lines of 1 KiB.
fn log_of(size: usize) -> String {
    let line = format!("{}\n", "x".repeat(1023));
    line.repeat(size / line.len())
}

#[test]
fn start_brings_a_server_up_and_prints_its_address() {
    let board = Board::new();

    let output = board.sb(&["start"]);

    assert!(output.success(), "{output:?}");
    insta::assert_snapshot!(board.redact(&output.stdout), @"http://127.0.0.1:[port]/");
    assert_eq!(output.stderr, "");
    assert!(board.answers());
}

#[test]
fn start_keeps_a_server_that_runs() {
    let board = Board::new();
    board.start_server();
    let log = fs::read(board.state_file("server.log")).expect("the server log");

    let output = board.sb(&["start"]);

    assert!(output.success(), "{output:?}");
    assert_eq!(output.stdout, format!("http://127.0.0.1:{}/\n", board.port));
    // A second server would have written why it gave up.
    assert_eq!(
        fs::read(board.state_file("server.log")).expect("the server log"),
        log
    );
}

#[test]
fn the_server_log_keeps_earlier_runs_and_is_appended_to() {
    let board = Board::new();
    fs::write(board.state_file("server.log"), "an earlier run\n").expect("a log");

    board.start_server();

    let log = fs::read_to_string(board.state_file("server.log")).expect("the server log");
    let banner = format!("Session board: http://127.0.0.1:{}/\n", board.port);
    assert_eq!(log, format!("an earlier run\n{banner}"));
    assert!(!board.state_file("server.log.1").exists());
}

#[test]
fn a_log_that_reached_the_limit_moves_to_the_previous_generation() {
    let board = Board::new();
    let old = log_of(LOG_LIMIT);
    assert_eq!(old.len(), LOG_LIMIT);
    fs::write(board.state_file("server.log"), &old).expect("a log");
    fs::write(board.state_file("server.log.1"), "even older\n").expect("a previous log");

    board.start_server();

    assert_eq!(
        fs::read_to_string(board.state_file("server.log.1")).expect("the previous log"),
        old
    );
    let log = fs::read_to_string(board.state_file("server.log")).expect("the server log");
    assert!(!log.contains("xxxx"));
    assert!(log.starts_with("Session board: "));
}

#[test]
fn a_log_below_the_limit_stays() {
    let board = Board::new();
    let old = log_of(LOG_LIMIT - 1024);
    fs::write(board.state_file("server.log"), &old).expect("a log");

    board.start_server();

    assert!(
        fs::read_to_string(board.state_file("server.log"))
            .expect("the server log")
            .starts_with(&old)
    );
    assert!(!board.state_file("server.log.1").exists());
}

#[test]
fn stop_stops_the_server() {
    let board = Board::new();
    board.start_server();

    let output = board.sb(&["stop"]);

    assert!(output.success(), "{output:?}");
    assert_eq!((output.stdout.as_str(), output.stderr.as_str()), ("", ""));
    let deadline = Instant::now() + Duration::from_secs(5);
    while board.answers() {
        assert!(Instant::now() < deadline, "the server is still up");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn stop_without_a_server_does_nothing() {
    let board = Board::new();

    let output = board.sb(&["stop"]);

    assert!(output.success(), "{output:?}");
    assert_eq!((output.stdout.as_str(), output.stderr.as_str()), ("", ""));
    assert!(!board.state_file("server.log").exists());
}

#[test]
fn serve_refuses_to_run_beside_a_server_on_its_port() {
    let board = Board::new();
    board.start_server();

    let output = board.sb(&["serve"]);

    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    insta::assert_snapshot!(
        board.redact(&output.stderr),
        @"session-board: the board server already runs at http://127.0.0.1:[port]/"
    );
}

#[test]
fn start_without_an_entry_path_gives_up_after_five_seconds() {
    let board = Board::without_board_server();
    let began = Instant::now();

    let output = board.sb(&["start"]);

    let took = began.elapsed();
    assert!(
        took >= Duration::from_secs(5) && took < Duration::from_secs(9),
        "{took:?}"
    );
    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    insta::assert_snapshot!(board.redact(&output.stderr));
    assert!(!board.answers());
}
