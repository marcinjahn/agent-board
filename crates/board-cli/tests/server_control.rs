//! Who starts and stops the board server: on the host `sb` runs the board's systemd user service,
//! inside a cage it never starts or stops anything, and a process with an endpoint of its own never
//! runs `systemctl` at all. The stand-in for the service logs every call it gets.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::*;

const CAGE: [(&str, &str); 1] = [("AGENT_CAGE", "1")];
/// An empty service name counts as unset, which leaves the endpoint of the process its own.
const NO_SERVICE: [(&str, &str); 1] = [("SESSION_BOARD_SERVICE", "")];
/// Long enough for a watcher to have made its first try and to have ended if that were final.
const WATCHING: Duration = Duration::from_secs(4);
const START_CALL: &str = "--user start board-test.service";
const STOP_CALL: &str = "--user stop board-test.service";
const CAGE_MESSAGE: &str = "session-board: no board server answers on port [port]; it runs on the \
     host as the systemd user service board-test.service, which a cage cannot start: run \
     `systemctl --user start board-test.service` on the host\n";
const MANUAL_MESSAGE: &str = "session-board: no board server answers on port [port], and nothing \
     starts one for this endpoint (SESSION_BOARD_STATE or SESSION_BOARD_PORT is set without \
     SESSION_BOARD_SERVICE); run `session-board serve` with the same settings\n";

fn wait_for_silence(board: &Board) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while board.answers() {
        assert!(Instant::now() < deadline, "the server is still up");
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn start_starts_the_service_and_prints_the_address() {
    let board = Board::new();

    let output = board.sb(&["start"]);

    assert!(output.success(), "{output:?}");
    insta::assert_snapshot!(board.redact(&output.stdout), @"http://127.0.0.1:[port]/");
    assert_eq!(output.stderr, "");
    assert!(board.answers());
    assert_eq!(board.systemctl_calls(), [START_CALL]);
}

#[test]
fn start_leaves_a_server_that_runs_alone() {
    let board = Board::new();
    board.sb_ok(&["start"]);

    let output = board.sb(&["start"]);

    assert!(output.success(), "{output:?}");
    assert_eq!(output.stdout, format!("http://127.0.0.1:{}/\n", board.port));
    assert_eq!(board.systemctl_calls(), [START_CALL]);
}

#[test]
fn a_command_that_needs_the_server_starts_the_service() {
    let board = Board::new();

    let output = board.sb(&["session", "s1", "{}"]);

    assert!(output.success(), "{output:?}");
    assert!(board.answers());
    assert_eq!(board.systemctl_calls(), [START_CALL]);
}

#[test]
fn stop_stops_the_service() {
    let board = Board::new();
    board.sb_ok(&["start"]);

    let output = board.sb(&["stop"]);

    assert!(output.success(), "{output:?}");
    assert_eq!((output.stdout.as_str(), output.stderr.as_str()), ("", ""));
    assert_eq!(board.systemctl_calls(), [START_CALL, STOP_CALL]);
    wait_for_silence(&board);
}

#[test]
fn a_service_that_fails_to_start_is_reported_with_systemctls_words() {
    let board = Board::new();
    board.service_fails_to_start(
        "Job for board-test.service failed because the control process exited with error code.",
    );
    let began = Instant::now();

    let output = board.sb(&["start"]);

    assert!(began.elapsed() < AT_ONCE, "{:?}", began.elapsed());
    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    assert_eq!(
        output.stderr,
        "session-board: cannot start the board service board-test.service: Job for \
         board-test.service failed because the control process exited with error code.; see \
         `journalctl --user -u board-test.service`\n"
    );
    assert!(!board.answers());
}

#[test]
fn a_service_that_starts_but_never_answers_is_reported_after_five_seconds() {
    let board = Board::new();
    board.service_starts_nothing();
    let began = Instant::now();

    let output = board.sb(&["start"]);

    let took = began.elapsed();
    assert!(
        took >= Duration::from_secs(5) && took < Duration::from_secs(9),
        "{took:?}"
    );
    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    assert_eq!(
        board.redact(&output.stderr),
        "session-board: the board service board-test.service did not answer on port [port] \
         within 5 s; see `journalctl --user -u board-test.service`\n"
    );
    assert!(!board.answers());
}

#[test]
fn serve_refuses_to_run_beside_a_server_on_its_port() {
    let board = Board::new();
    board.start_serving();

    let output = board.sb(&["serve"]);

    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    insta::assert_snapshot!(
        board.redact(&output.stderr),
        @"session-board: the board server already runs at http://127.0.0.1:[port]/"
    );
}

#[test]
fn a_cage_does_not_start_the_service_for_a_command_that_needs_the_server() {
    let board = Board::new();

    let output = board.sb_with(&["session", "s1", "{}"], "", &CAGE);

    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    assert_eq!(board.redact(&output.stderr), CAGE_MESSAGE);
    assert!(!board.answers());
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}

#[test]
fn a_cage_does_not_start_the_service_for_start() {
    let board = Board::new();

    let output = board.sb_with(&["start"], "", &CAGE);

    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    assert_eq!(board.redact(&output.stderr), CAGE_MESSAGE);
    assert!(!board.answers());
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}

#[test]
fn a_cage_start_prints_the_address_of_a_server_that_runs() {
    let board = Board::new();
    board.sb_ok(&["start"]);

    let output = board.sb_with(&["start"], "", &CAGE);

    assert!(output.success(), "{output:?}");
    assert_eq!(output.stdout, format!("http://127.0.0.1:{}/\n", board.port));
    assert_eq!(output.stderr, "");
    assert_eq!(board.systemctl_calls(), [START_CALL]);
}

#[test]
fn a_cage_cannot_stop_the_service() {
    let board = Board::new();
    board.sb_ok(&["start"]);

    let output = board.sb_with(&["stop"], "", &CAGE);

    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    assert_eq!(
        output.stderr,
        "session-board: stop runs on the host, not inside a cage: the board server is the \
         systemd user service board-test.service; run `systemctl --user stop \
         board-test.service` on the host\n"
    );
    assert!(board.answers());
    assert_eq!(board.systemctl_calls(), [START_CALL]);
}

#[test]
fn a_process_with_its_own_endpoint_starts_nothing_and_runs_no_systemctl() {
    for cage in [false, true] {
        let board = Board::new();
        let mut env = NO_SERVICE.to_vec();
        if cage {
            env.extend(CAGE);
        }

        let output = board.sb_with(&["session", "s1", "{}"], "", &env);

        assert_eq!(output.code, Some(1), "cage: {cage}");
        assert_eq!(output.stdout, "");
        assert_eq!(board.redact(&output.stderr), MANUAL_MESSAGE, "cage: {cage}");
        assert!(!board.answers(), "cage: {cage}");
        assert_eq!(
            board.systemctl_calls(),
            Vec::<String>::new(),
            "cage: {cage}"
        );
    }
}

#[test]
fn stop_without_a_server_of_its_own_does_nothing() {
    let board = Board::without_service();

    let output = board.sb(&["stop"]);

    assert!(output.success(), "{output:?}");
    assert_eq!((output.stdout.as_str(), output.stderr.as_str()), ("", ""));
    assert!(!board.state_file("server.log").exists());
}

#[test]
fn stop_shuts_down_a_server_that_somebody_runs_by_hand() {
    let board = Board::serving();

    let output = board.sb(&["stop"]);

    assert!(output.success(), "{output:?}");
    assert_eq!((output.stdout.as_str(), output.stderr.as_str()), ("", ""));
    wait_for_silence(&board);
}

#[test]
fn a_command_of_a_board_without_a_service_fails_and_starts_none() {
    let board = Board::without_service();

    let output = board.sb(&["session", "s1", "{}"]);

    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    assert_eq!(board.redact(&output.stderr), MANUAL_MESSAGE);
    assert!(!board.answers());
}

#[test]
fn a_watcher_of_a_board_without_a_service_keeps_retrying_and_starts_no_server() {
    let board = Board::without_service();
    let mut watcher = board.start_watcher("s1");

    sleep(WATCHING);

    assert!(watcher.running(), "the watcher ended");
    assert!(!board.answers());
    assert!(!board.state_file("server.log").exists());
}

#[test]
fn a_watcher_in_a_cage_keeps_retrying_and_starts_no_server() {
    let board = Board::new();
    let mut watcher = board.start_watcher_with("s1", &CAGE);

    sleep(WATCHING);

    assert!(watcher.running(), "the watcher ended");
    assert!(!board.answers());
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}
