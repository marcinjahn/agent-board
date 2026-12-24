//! A watcher that outlives a restart of the board server, on the host and in a cage.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::thread::sleep;
use std::time::Duration;

use common::*;
use serde_json::json;

/// More than a watcher that lost the server waits between two tries (up to 8 s at that point).
const RECONNECT_TIMEOUT: Duration = Duration::from_secs(40);
/// What a watcher on the host may take to start the service again.
const RESTART_TIMEOUT: Duration = Duration::from_secs(20);
/// Long enough for a watcher to have retried at least once.
const RETRY_WINDOW: Duration = Duration::from_secs(3);

const START: &str = "--user start board-test.service";
const STOP: &str = "--user stop board-test.service";

/// A host board whose server runs, with session `s1` that has an action open, and a watcher
/// holding its request at the server.
fn board_with_watcher(watcher_env: &[(&str, &str)]) -> (Board, Watcher) {
    let board = Board::new();
    board.sb_ok(&["start"]);
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    let watcher = board.start_listening_watcher_with("s1", watcher_env);
    (board, watcher)
}

fn stop_the_server(board: &Board) {
    let output = board.sb(&["stop"]);
    assert!(output.success(), "the server stops: {output:?}");
    assert!(
        wait_until(REPORT_TIMEOUT, || !board.answers()),
        "the server still answers after it was stopped"
    );
}

fn assert_reports_the_action_done(board: &Board, watcher: &mut Watcher) {
    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

    let output = watcher
        .result(RECONNECT_TIMEOUT)
        .expect("the watcher reported after the restart");

    assert_eq!(
        output.stdout, "merge-pr-1: done\n",
        "stderr: {}",
        output.stderr
    );
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
}

#[test]
fn a_watcher_on_the_host_starts_the_service_again_after_it_was_stopped() {
    let (board, mut watcher) = board_with_watcher(&[]);

    stop_the_server(&board);
    assert!(
        wait_until(RESTART_TIMEOUT, || board.answers()),
        "the watcher did not start the service again"
    );

    assert_reports_the_action_done(&board, &mut watcher);
    let calls = board.systemctl_calls();
    assert_eq!(calls.first().map(String::as_str), Some(START), "{calls:?}");
    assert_eq!(calls.get(1).map(String::as_str), Some(STOP), "{calls:?}");
    assert!(
        calls.len() >= 3 && calls[2..].iter().all(|call| call == START),
        "no later start of the service: {calls:?}"
    );
}

#[test]
fn a_watcher_in_a_cage_waits_for_the_server_and_starts_nothing() {
    let (board, mut watcher) = board_with_watcher(&[("AGENT_CAGE", "1")]);

    stop_the_server(&board);
    sleep(RETRY_WINDOW);
    assert!(watcher.running(), "the watcher ended without the server");
    assert!(!board.answers(), "the watcher started the server");

    board.sb_ok(&["start"]);

    assert_reports_the_action_done(&board, &mut watcher);
    assert_eq!(board.systemctl_calls(), [START, STOP, START]);
}

#[test]
fn a_watcher_survives_a_clean_exit_of_the_server() {
    let board = Board::serving();
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    let mut watcher = board.start_listening_watcher("s1");

    board.api("POST", "shutdown", None);
    assert!(
        wait_until(REPORT_TIMEOUT, || !board.answers()),
        "the server still answers after it was told to shut down"
    );
    board.stop_serving();
    board.start_serving();

    assert_reports_the_action_done(&board, &mut watcher);
}
