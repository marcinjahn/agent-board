//! `agent-board waiting` run as the bar widget and the user run it, against a server of its own and
//! against stand-ins that answer the route. No board here can reach a user manager.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use board_noctalia::VERSION;
use serde_json::{Value, json};

use crate::common::{Board, FakeServer, Listening, Output};

fn board_url(board: &Board) -> String {
    format!("http://127.0.0.1:{}/", board.port)
}

/// The one document `waiting --json` printed, after checking that it came with `code` and that
/// nothing went to standard error.
fn document(output: &Output, code: i32) -> Value {
    assert_eq!(
        (output.code, output.stderr.as_str()),
        (Some(code), ""),
        "{output:?}"
    );
    assert_eq!(output.stdout.lines().count(), 1, "{output:?}");
    serde_json::from_str(&output.stdout).expect("one JSON document")
}

/// Runs both forms of the command, each of which asks the board once, and checks what they say of
/// a board that gives no summary.
fn assert_unreachable(board: &Board, reason: &str) {
    assert_eq!(
        document(&board.sb(&["waiting", "--json"]), 3),
        json!({
            "state": "unreachable",
            "boardUrl": board_url(board),
            "widgetVersion": VERSION,
            "reason": reason,
        })
    );
    assert_eq!(
        board.sb(&["waiting"]),
        Output {
            code: Some(3),
            stdout: String::new(),
            stderr: format!("The board cannot be reached: {reason}.\n"),
        }
    );
}

/// A board with a running session that has a decision and an action open.
fn board_with_waiting_items() -> Board {
    let board = Board::serving();
    board.session("shed", &json!({}));
    board.make_live("shed");
    board.item(
        "shed",
        "colour",
        &json!({"kind": "decision", "title": "Which colour for the shed?"}),
    );
    board.item(
        "shed",
        "paint",
        &json!({"kind": "action", "title": "Buy the paint"}),
    );
    board
}

#[test]
fn a_board_with_nothing_waiting_says_so() {
    let board = Board::serving();

    assert_eq!(
        board.sb(&["waiting"]),
        Output::of(0, "Nothing waits for you.\n")
    );
    assert_eq!(
        document(&board.sb(&["waiting", "--json"]), 0),
        json!({
            "state": "ok",
            "boardUrl": board_url(&board),
            "widgetVersion": VERSION,
            "version": 1,
            "total": 0,
            "groups": [],
        })
    );
}

#[test]
fn a_session_with_waiting_items_is_listed_with_the_address_of_its_tab() {
    let board = board_with_waiting_items();

    let url = board_url(&board);
    assert_eq!(
        document(&board.sb(&["waiting", "--json"]), 0),
        json!({
            "state": "ok",
            "boardUrl": url,
            "widgetVersion": VERSION,
            "version": 1,
            "total": 2,
            "groups": [{
                "key": "waiting",
                "title": "Waiting for you",
                "sessions": [{
                    "id": "shed",
                    "title": "Untitled session",
                    "state": "2 need you",
                    "count": 2,
                    "url": format!("{url}#shed"),
                }],
            }],
        })
    );
    assert_eq!(
        board.sb(&["waiting"]),
        Output::of(0, "2 waiting for you\n  2  Untitled session: 2 need you\n")
    );
}

#[test]
fn a_silenced_session_is_marked_and_in_no_total() {
    let board = board_with_waiting_items();
    board.session(
        "shed",
        &json!({"silenced": {"since": "2025-12-15T07:00:00.000Z"}}),
    );

    let summary = document(&board.sb(&["waiting", "--json"]), 0);
    assert_eq!(summary["total"], 0);
    let session = &summary["groups"][0]["sessions"][0];
    assert_eq!(session["silenced"], true);
    assert_eq!(session["count"], 2);
    let state = session["state"].as_str().expect("the state in words");
    assert_eq!(
        board.sb(&["waiting"]),
        Output::of(
            0,
            &format!("Nothing waits for you.\n  2  Untitled session: {state} (silenced)\n")
        )
    );
}

#[test]
fn the_answer_is_passed_on_with_the_id_encoded_in_the_address() {
    let board = Board::without_service();
    let answer = json!({
        "version": 1,
        "total": 1,
        "state": "not the command's",
        "boardUrl": "https://elsewhere.invalid/",
        "added": "kept",
        "groups": [{
            "key": "waiting",
            "title": "Waiting for you",
            "sessions": [
                {"id": "a b/#é", "title": "Paint the shed", "state": "1 needs you", "count": 1,
                 "more": 3},
                {"id": "bare", "title": "Unreadable board", "state": "Not read", "count": 0},
            ],
        }],
    });
    let server = FakeServer::start(board.port, vec![(200, answer.clone()), (200, answer)]);
    let url = board_url(&board);

    let summary = document(&board.sb(&["waiting", "--json"]), 0);

    assert_eq!(summary["state"], "ok");
    assert_eq!(summary["boardUrl"], url.as_str());
    assert_eq!(summary["added"], "kept");
    let session = &summary["groups"][0]["sessions"][0];
    assert_eq!(session["url"], format!("{url}#a%20b%2F%23%C3%A9"));
    assert_eq!(session["more"], 3);
    assert_eq!(
        board.sb(&["waiting"]),
        Output::of(0, "1 waiting for you\n  1  Paint the shed: 1 needs you\n")
    );
    let asked: Vec<String> = server
        .requests()
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    assert_eq!(asked, ["/api/waiting"; 2]);
}

#[test]
fn the_usage_is_passed_on_whole_and_changes_no_word() {
    let board = Board::without_service();
    let usage = json!({
        "state": "ok",
        "words": "Read 2 min ago",
        "accounts": [
            {
                "label": "example-one",
                "active": true,
                "onBar": true,
                "fiveHour": {"figure": "35%", "resets": "resets in 2 h 10 min"},
                "sevenDay": {"figure": "–"},
                "words": "use last rose 2 min ago",
            },
            {"label": "Account 3", "words": "sign in again in cswap"},
        ],
        "accountsLeftOut": 0,
        "bar": {
            "label": "example-one",
            "fiveHour": "35%",
            "sevenDay": "–",
            "dimmed": false,
            "words": "example-one: 5 hours 35%, resets in 2 h 10 min; week –; \
                      use last rose 2 min ago",
        },
    });
    let without = json!({
        "version": 1,
        "total": 1,
        "groups": [{
            "key": "waiting",
            "title": "Waiting for you",
            "sessions": [
                {"id": "shed", "title": "Paint the shed", "state": "1 needs you", "count": 1},
            ],
        }],
    });
    let mut with = without.clone();
    with["usage"] = usage.clone();
    let _server = FakeServer::start(
        board.port,
        vec![(200, with.clone()), (200, with), (200, without)],
    );

    assert_eq!(
        document(&board.sb(&["waiting", "--json"]), 0)["usage"],
        usage
    );
    let words = Output::of(0, "1 waiting for you\n  1  Paint the shed: 1 needs you\n");
    assert_eq!(board.sb(&["waiting"]), words, "with the usage");
    assert_eq!(board.sb(&["waiting"]), words, "without the usage");
}

#[test]
fn without_a_running_server_nothing_is_started() {
    let board = Board::new();

    assert_unreachable(&board, "nothing is listening");

    assert!(!board.answers());
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}

#[test]
fn an_unknown_address_is_still_one_document() {
    let board = Board::new();
    let no_port = [("AGENT_BOARD_PORT", "http")];

    let output = board.sb_with(&["waiting", "--json"], "", &no_port);

    assert_eq!(
        document(&output, 3),
        json!({
            "state": "unreachable",
            "widgetVersion": VERSION,
            "reason": "the board's address is not known",
        })
    );
    let plain = board.sb_with(&["waiting"], "", &no_port);
    assert_eq!(
        (plain.code, plain.stdout.as_str()),
        (Some(1), ""),
        "{plain:?}"
    );
    assert!(plain.stderr.contains("AGENT_BOARD_PORT"), "{plain:?}");
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}

#[test]
fn a_server_that_never_answers_is_given_up_on() {
    let board = Board::without_service();
    // The system accepts the connections; nothing ever reads or answers them.
    let _silent = TcpListener::bind((Ipv4Addr::LOCALHOST, board.port)).expect("the port is free");

    let started = Instant::now();
    let output = board.sb(&["waiting", "--json"]);

    assert!(started.elapsed() < Duration::from_secs(8), "{output:?}");
    assert_eq!(document(&output, 3)["reason"], "no answer in time");
}

#[test]
fn each_error_status_has_its_reason() {
    for (status, reason) in [
        (401, "the board refused the request"),
        (403, "the board refused the request"),
        (404, "the board answered with an error"),
        (500, "the board answered with an error"),
    ] {
        let board = Board::without_service();
        let reply = (status, json!({"error": "no"}));
        let _server = FakeServer::start(board.port, vec![reply.clone(), reply]);

        assert_unreachable(&board, reason);
    }
}

#[test]
fn a_board_without_the_route_is_an_older_board() {
    let board = Board::without_service();
    let reply = (404, json!({"error": "nothing at /api/waiting"}));
    let _server = FakeServer::start(board.port, vec![reply.clone(), reply]);

    assert_eq!(
        document(&board.sb(&["waiting", "--json"]), 4),
        json!({
            "state": "older board",
            "boardUrl": board_url(&board),
            "widgetVersion": VERSION,
        })
    );
    assert_eq!(
        board.sb(&["waiting"]),
        Output {
            code: Some(4),
            stdout: String::new(),
            stderr: "The board is older than this command: restart it.\n".to_owned(),
        }
    );
}

/// Reads the whole request, so that closing the connection does not reset it, and answers with
/// `body`.
fn answer_with(stream: TcpStream, body: &str) {
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("a line of the request");
        if line.trim().is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().expect("a length");
        }
    }
    reader
        .read_exact(&mut vec![0; length])
        .expect("the body of the request");
    // The command may be gone; the test sees that in what it printed.
    let _ = write!(
        reader.get_mut(),
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

#[test]
fn an_answer_that_is_no_summary_cannot_be_read() {
    for body in ["<html>not the board</html>", "[1]", "{\"total\": \"many\"}"] {
        let board = Board::without_service();
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, board.port)).expect("the port is free");
        let _listening = Listening::start(listener, move |stream| answer_with(stream, body));

        assert_unreachable(&board, "the answer could not be read");
    }
}
