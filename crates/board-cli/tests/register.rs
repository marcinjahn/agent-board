//! The `register` hook: whatever the board server and the hook input are, it prints nothing, exits
//! successfully and never starts the board server.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, json};

const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
const CWD: &str = "/home/user/code/api";
const CAGE: [(&str, &str); 2] = [("AGENT_CAGE", "1"), ("AGENT_CAGE_HOST_PID", "4242")];
const HOST: [(&str, &str); 1] = [("CLAUDE_PID", "4343")];
const REGISTRATION: &str = "POST /api/sessions/7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f/registration";

fn input() -> String {
    json!({"session_id": SID, "cwd": CWD, "hook_event_name": "SessionStart"}).to_string()
}

/// Runs `register` and checks what every run has in common: it ends in time, successfully and
/// without a word.
fn register(board: &Board, stdin: &str, env: &[(&str, &str)]) {
    let started = Instant::now();
    let output = board.sb_with(&["register"], stdin, env);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "register took {:?}",
        started.elapsed()
    );
    assert_eq!(output, Output::of(0, ""));
}

fn assert_service_not_started(board: &Board) {
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
    assert!(!board.answers());
}

/// What the stand-in server was asked.
#[derive(Debug)]
struct Request {
    line: String,
    content_type: Option<String>,
    body: String,
}

/// A server on the board's port that answers every request with the same reply.
struct StandInServer {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Vec<Request>>,
}

impl StandInServer {
    fn start(board: &Board, status: u16, body: &'static str) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, board.port)).expect("the port");
        listener
            .set_nonblocking(true)
            .expect("a non-blocking listener");
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            let mut requests = Vec::new();
            while !stopped.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(false).expect("a blocking stream");
                        requests.push(answer(stream, status, body));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(5)),
                }
            }
            requests
        });
        Self { stop, thread }
    }

    /// Stops the server and returns what it was asked, in order.
    fn requests(self) -> Vec<Request> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().expect("the server thread")
    }
}

fn answer(mut stream: std::net::TcpStream, status: u16, body: &str) -> Request {
    let mut reader = BufReader::new(stream.try_clone().expect("a second handle"));
    let mut line = String::new();
    reader.read_line(&mut line).expect("a request line");
    let request_line = line.trim_end().to_owned();
    let mut length = 0;
    let mut content_type = None;
    loop {
        line.clear();
        reader.read_line(&mut line).expect("a header");
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().expect("a length"),
            "content-type" => content_type = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let mut sent = vec![0; length];
    reader.read_exact(&mut sent).expect("a body");
    write!(
        stream,
        "HTTP/1.1 {status} Reason\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .expect("a reply");
    Request {
        line: request_line,
        content_type,
        body: String::from_utf8(sent).expect("a UTF-8 body"),
    }
}

/// Checks the one request the server got. A host pid of `None` is any positive one: on the host
/// the report carries the nearest `claude` ancestor of the hook, which a test run from Claude Code
/// has, and `CLAUDE_PID` is only the fallback.
fn assert_one_registration(requests: &[Request], host_pid: Option<u32>) {
    let [request] = requests else {
        panic!("one request expected, got {requests:?}");
    };
    assert_eq!(request.line, format!("{REGISTRATION} HTTP/1.1"));
    assert_eq!(request.content_type.as_deref(), Some("application/json"));
    let body: Value = serde_json::from_str(&request.body).expect("a JSON body");
    assert_eq!(body["cwd"], CWD);
    match host_pid {
        Some(pid) => assert_eq!(body["hostPid"], pid),
        None => assert!(body["hostPid"].as_u64().is_some_and(|pid| pid > 0)),
    }
    assert_eq!(body.as_object().map(serde_json::Map::len), Some(2));
}

#[test]
fn without_a_server_nothing_is_started_on_the_host() {
    let board = Board::new();

    register(&board, &input(), &HOST);

    assert_service_not_started(&board);
}

#[test]
fn without_a_server_nothing_is_started_in_a_cage() {
    let board = Board::new();

    register(&board, &input(), &CAGE);

    assert_service_not_started(&board);
}

#[test]
fn a_session_is_reported_with_its_host_pid_and_working_directory() {
    for (env, host_pid) in [(&HOST[..], None), (&CAGE[..], Some(4242))] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, 200, r#"{"controllable": false}"#);

        register(&board, &input(), env);

        assert_one_registration(&server.requests(), host_pid);
    }
}

#[test]
fn a_controllable_session_is_reported_the_same_way() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, 200, r#"{"controllable": true}"#);

    register(&board, &input(), &HOST);

    assert_one_registration(&server.requests(), None);
}

#[test]
fn a_server_that_does_not_know_the_report_is_given_up_on() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, 404, r#"{"error": "nothing at that path"}"#);

    register(&board, &input(), &HOST);

    assert_one_registration(&server.requests(), None);
}

#[test]
fn a_server_error_or_an_answer_that_is_no_json_object_is_given_up_on() {
    for (status, body) in [
        (200, "registered"),
        (200, ""),
        (200, "[true]"),
        (200, r#"{"controllable": "yes"}"#),
        (400, r#"{"error": "cwd must be a non-empty string"}"#),
        (500, "oops"),
    ] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, status, body);

        register(&board, &input(), &HOST);

        assert_one_registration(&server.requests(), None);
    }
}

#[test]
fn bad_input_reports_nothing() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, 200, r#"{"controllable": true}"#);
    let invalid_id = json!({"session_id": "../etc", "cwd": CWD}).to_string();
    let no_id = json!({"cwd": CWD}).to_string();
    let too_long = json!({"session_id": SID, "pad": "x".repeat(1 << 20)}).to_string();

    for stdin in [
        "",
        "not json",
        "[]",
        r#"[{"session_id": "s1"}]"#,
        &invalid_id,
        &no_id,
        &too_long,
    ] {
        register(&board, stdin, &HOST);
    }
    register(&board, &input(), &[("AGENT_CAGE", "1")]);
    register(
        &board,
        &input(),
        &[("AGENT_CAGE", "1"), ("AGENT_CAGE_HOST_PID", "0")],
    );

    assert!(server.requests().is_empty());
}

#[test]
fn an_invalid_service_setting_reports_nothing() {
    let board = Board::new();
    let server = StandInServer::start(&board, 200, r#"{"controllable": true}"#);

    register(
        &board,
        &input(),
        &[
            ("CLAUDE_PID", "4343"),
            ("SESSION_BOARD_SERVICE", "not a service"),
        ],
    );

    assert!(server.requests().is_empty());
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}

#[test]
fn a_real_server_that_finds_no_session_host_leaves_the_state_alone() {
    let board = Board::serving();

    register(&board, &input(), &HOST);
    register(&board, &input(), &CAGE);

    let state = board.state();
    assert!(!state.join("boards").join(format!("{SID}.json")).exists());
    for directory in ["lifelines", "sessions"] {
        assert_eq!(entries(&state.join(directory)), Vec::<String>::new());
    }
}

/// The names in `directory`, none when it does not exist.
fn entries(directory: &Path) -> Vec<String> {
    fs::read_dir(directory).map_or_default(|entries| {
        entries
            .map(|entry| {
                entry
                    .expect("a directory entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    })
}
