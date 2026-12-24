//! The harness itself: a board that runs its own server, the stand-in for the board service, and
//! the helpers that drive them.

mod common;

use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

use common::*;
use serde_json::json;

#[test]
fn a_serving_board_answers_health() {
    let board = Board::serving();

    let reply = board.http("GET", "/health", None);

    assert_eq!(reply, Some((200, json!({"service": "session-board"}))));
}

#[test]
fn raw_requests_go_out_with_exactly_the_headers_given() {
    let board = Board::serving();
    let host = format!("evil.example:{}", board.port);

    let (status, _) = board
        .http_raw("GET", "/api/board", &[("Host", &host)], "")
        .expect("an answer");

    assert_eq!(status, 403);
}

#[test]
#[should_panic(expected = "the board server is gone")]
fn a_request_to_a_server_that_is_gone_fails_the_test() {
    let board = Board::serving();
    board.stop_serving();

    board.http("GET", "/health", None);
}

#[test]
fn show_reads_a_session_written_through_session() {
    let board = Board::serving();
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );

    let shown = board.show("s1");

    assert_eq!(shown["title"], "test session");
    assert_eq!(board.board_item("s1", "merge-pr-1")["title"], "Merge #1");
}

#[test]
fn serving_with_sets_the_environment_of_the_server() {
    let board = Board::serving_with(&[("SESSION_BOARD_UNWATCHED_AFTER_SECONDS", "1")]);
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    let mut watcher = board.start_listening_watcher("s1");
    assert_eq!(board.page_session("s1")["unwatched"], false);

    watcher.stop();

    assert!(
        wait_until(REPORT_TIMEOUT, || {
            board.page_session("s1")["unwatched"] == true
        }),
        "the session did not show as unwatched"
    );
}

#[test]
fn a_watcher_reports_a_hand_back() {
    let board = Board::serving();
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    let mut watcher = board.start_listening_watcher("s1");

    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

    assert_eq!(
        watcher.result(REPORT_TIMEOUT),
        Some(Output::of(0, "merge-pr-1: done\n"))
    );
}

#[test]
fn a_session_made_live_shows_as_live_on_the_page() {
    let board = Board::serving();
    board.session("s1", &json!({"title": "test session"}));
    assert_eq!(board.page_session("s1")["live"], false);

    board.make_live("s1");

    assert_eq!(board.page_session("s1")["live"], true);
}

#[test]
fn a_restarted_server_keeps_the_state() {
    let board = Board::serving();
    board.session("s1", &json!({"title": "test session"}));

    board.stop_serving();
    assert!(!board.answers());
    board.start_serving();

    assert_eq!(board.show("s1")["title"], "test session");
}

#[test]
fn dropping_a_serving_board_leaves_its_port_silent() {
    let board = Board::serving();
    let port = board.port;
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok());

    drop(board);

    assert!(
        TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(1))
            .is_err()
    );
}

mod the_service_stand_in {
    use super::*;

    const START: &str = "--user start board-test.service";
    const STOP: &str = "--user stop board-test.service";

    #[test]
    fn starts_the_server_on_sb_start() {
        let board = Board::new();
        assert!(!board.answers());

        board.sb_ok(&["start"]);

        assert!(board.answers());
        assert_eq!(board.systemctl_calls(), [START]);
    }

    #[test]
    fn is_not_run_again_by_a_second_start() {
        let board = Board::new();
        board.sb_ok(&["start"]);

        board.sb_ok(&["start"]);

        assert_eq!(board.systemctl_calls(), [START]);
    }

    #[test]
    fn stops_the_server_on_sb_stop() {
        let board = Board::new();
        board.sb_ok(&["start"]);

        let output = board.sb(&["stop"]);

        assert!(output.success(), "{output:?}");
        assert_eq!(board.systemctl_calls(), [START, STOP]);
        assert!(
            wait_until(START_TIMEOUT, || !board.answers()),
            "the server still answers"
        );
    }

    #[test]
    fn fails_a_start_with_the_text_it_is_given() {
        let board = Board::new();
        board.service_fails_to_start("Job for board-test.service failed.");

        let output = board.sb(&["start"]);

        assert!(!output.success(), "{output:?}");
        assert!(
            output.stderr.contains("Job for board-test.service failed."),
            "{output:?}"
        );
        assert!(!board.answers());
    }

    #[test]
    fn leaves_the_port_silent_when_its_board_is_dropped() {
        let board = Board::new();
        board.sb_ok(&["start"]);
        let port = board.port;

        drop(board);

        assert!(
            TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(1))
                .is_err()
        );
    }
}

#[test]
fn free_ports_are_below_the_ephemeral_range() {
    let low = ephemeral_low();

    for _ in 0..100 {
        assert!(free_port() < low);
    }
}
