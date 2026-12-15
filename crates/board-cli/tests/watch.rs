//! `session-board watch` against a real board server, and against something else on its port.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs::{self, File, FileTimes};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle, sleep};
use std::time::{Duration, Instant, SystemTime};

use common::Board;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use ureq::Agent;
use ureq::http::Request;

/// Far longer than a watcher takes to report: the server answers its held request at once.
const REPORT: Duration = Duration::from_secs(10);
/// Long enough for a watcher to have asked the server, and to have ended if it had a reason to.
const IDLE: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(20);
const DEPLOY_URL: &str = "https://github.com/acmegroup/acme-garden-search/pull/412";

/// A `session-board watch` running in the background, as a session runs it. It is killed when
/// dropped, as the end of its session does.
struct Watcher {
    child: Child,
}

/// The exit status, stdout and stderr of a watcher that ended.
#[derive(Debug, PartialEq, Eq)]
struct Ended {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Ended {
    fn of(code: i32, stdout: &str) -> Self {
        Self {
            code: Some(code),
            stdout: stdout.to_owned(),
            stderr: String::new(),
        }
    }

    /// Everything the watcher left, for a snapshot.
    fn text(&self, board: &Board) -> String {
        board.redact(&format!(
            "status: {:?}\n--- stdout\n{}--- stderr\n{}",
            self.code, self.stdout, self.stderr
        ))
    }
}

impl Watcher {
    fn start(board: &Board, sid: &str) -> Self {
        let child = board
            .command(&["watch", sid])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the watcher starts");
        Self { child }
    }

    /// A watcher whose request the server holds open.
    fn listening(board: &Board, sid: &str) -> Self {
        let watcher = Self::start(board, sid);
        assert!(
            wait_until(REPORT, || is_listening(board, sid)),
            "the watcher did not connect"
        );
        watcher
    }

    /// What the watcher left once it ended, or `None` if it is still watching after `timeout`.
    fn result(&mut self, timeout: Duration) -> Option<Ended> {
        let deadline = Instant::now() + timeout;
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("the watcher's status") {
                break status;
            }
            if Instant::now() >= deadline {
                return None;
            }
            sleep(POLL);
        };
        Some(Ended {
            code: status.code(),
            stdout: read_all(self.child.stdout.take()),
            stderr: read_all(self.child.stderr.take()),
        })
    }

    fn ended(&mut self) -> Ended {
        self.result(REPORT).expect("the watcher ended")
    }

    fn assert_keeps_watching(&mut self) {
        assert_eq!(self.result(IDLE), None, "the watcher ended");
    }

    fn signal(&self, signal: Signal) {
        kill_process(Pid::from_child(&self.child), signal).expect("the signal is sent");
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_all(pipe: Option<impl Read>) -> String {
    let mut text = String::new();
    pipe.expect("a piped output")
        .read_to_string(&mut text)
        .expect("UTF-8 output");
    text
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while !condition() {
        if Instant::now() >= deadline {
            return false;
        }
        sleep(POLL);
    }
    true
}

/// The board server's answer to a request, whatever its status; `None` if none came.
fn http(board: &Board, method: &str, path: &str, body: &Value) -> Option<(u16, Value)> {
    let agent = Agent::new_with_config(
        Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(REPORT))
            .build(),
    );
    let request = Request::builder()
        .method(method)
        .uri(format!("http://127.0.0.1:{}{path}", board.port))
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .expect("a request");
    let mut response = agent.run(request).ok()?;
    let text = response.body_mut().read_to_string().ok()?;
    Some((
        response.status().as_u16(),
        serde_json::from_str(&text).expect("a JSON answer"),
    ))
}

/// A request to the board's API that must succeed.
fn api(board: &Board, method: &str, path: &str, body: &Value) -> Value {
    let (status, reply) =
        http(board, method, &format!("/api/{path}"), body).expect("the server answers");
    assert_eq!(status, 200, "{method} {path}: {reply}");
    reply
}

fn is_listening(board: &Board, sid: &str) -> bool {
    http(board, "GET", "/api/board", &json!({})).is_some_and(|(_, reply)| {
        reply["sessions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|session| session["id"] == sid && session["listening"] == true)
    })
}

/// A running board with session `s1`, which has an action and a decision open.
fn board_with_session() -> Board {
    let board = Board::new();
    board.start_server();
    api(
        &board,
        "PATCH",
        "sessions/s1",
        &json!({"title": "test session"}),
    );
    item(
        &board,
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    item(
        &board,
        "pick-ttl",
        &json!({"kind": "decision", "title": "Pick a TTL"}),
    );
    board
}

fn item(board: &Board, id: &str, fields: &Value) {
    api(board, "PATCH", &format!("sessions/s1/items/{id}"), fields);
}

fn hand_back(board: &Board, id: &str, input: &Value) {
    api(
        board,
        "POST",
        &format!("sessions/s1/items/{id}/user"),
        input,
    );
}

fn watchers_dir(board: &Board) -> PathBuf {
    board.state_file("watchers")
}

fn watcher_dirs(board: &Board) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(watchers_dir(board)) else {
        return Vec::new();
    };
    let mut dirs: Vec<_> = entries
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    dirs.sort();
    dirs
}

#[test]
fn a_watcher_reports_an_answer_as_json() {
    let board = board_with_session();
    hand_back(&board, "pick-ttl", &json!({"answer": "5 \"minutes\""}));

    let ended = Watcher::start(&board, "s1").ended();

    insta::assert_snapshot!(ended.text(&board));
}

#[test]
fn a_running_watcher_ends_when_the_user_ticks_an_action() {
    let board = board_with_session();
    let mut watcher = Watcher::listening(&board, "s1");

    hand_back(&board, "merge-pr-1", &json!({"done": true}));

    insta::assert_snapshot!(watcher.ended().text(&board));
}

#[test]
fn the_watcher_reports_an_action_done_by_an_agent_with_its_note() {
    let board = board_with_session();
    item(
        &board,
        "rotate-key",
        &json!({"kind": "action", "title": "Rotate the API key"}),
    );
    let mut watcher = Watcher::listening(&board, "s1");

    api(
        &board,
        "POST",
        "sessions/s1/items/rotate-key/done",
        &json!({"note": "rotated it, the \"old\" one is revoked"}),
    );

    insta::assert_snapshot!(watcher.ended().text(&board));
}

#[test]
fn the_watcher_reports_an_action_done_by_an_agent_without_a_note() {
    let board = board_with_session();
    api(
        &board,
        "POST",
        "sessions/s1/items/merge-pr-1/done",
        &json!({}),
    );

    let ended = Watcher::start(&board, "s1").ended();

    insta::assert_snapshot!(ended.text(&board));
}

#[test]
fn the_watcher_reports_a_deploy_request_with_its_url() {
    let board = Board::new();
    board.start_server();
    api(
        &board,
        "PATCH",
        "sessions/hub",
        &json!({"title": "deploy hub", "acceptsDeployRequests": true}),
    );
    // The hub must count as running, which a lock on its lifeline says.
    fs::create_dir_all(board.state_file("lifelines")).expect("the lifelines directory");
    let lifeline = File::create(board.state_file("lifelines/hub")).expect("a lifeline");
    lifeline.lock().expect("the lifeline is held");
    let mut watcher = Watcher::listening(&board, "hub");

    let reply = api(
        &board,
        "POST",
        "deploy-requests",
        &json!({"url": DEPLOY_URL}),
    );

    assert_eq!(reply["session"], "hub");
    insta::assert_snapshot!(watcher.ended().text(&board));
}

#[test]
fn the_watcher_ends_when_nothing_is_left_to_watch() {
    let board = board_with_session();
    item(&board, "merge-pr-1", &json!({"status": "done"}));
    item(&board, "pick-ttl", &json!({"status": "dropped"}));

    let ended = Watcher::start(&board, "s1").ended();

    insta::assert_snapshot!(ended.text(&board));
}

#[test]
fn a_newer_watcher_supersedes_the_older_one() {
    let board = board_with_session();
    let mut older = Watcher::listening(&board, "s1");

    let mut newer = Watcher::start(&board, "s1");

    insta::assert_snapshot!(older.ended().text(&board));
    newer.assert_keeps_watching();
}

#[test]
fn watching_a_session_without_a_board_fails_at_once() {
    let board = Board::new();
    board.start_server();

    let ended = Watcher::start(&board, "missing").ended();

    assert!(!ended.stderr.contains("tried"), "{ended:?}");
    insta::assert_snapshot!(ended.text(&board));
}

#[test]
fn watching_an_invalid_session_id_is_a_usage_error() {
    let board = Board::new();

    let output = board.sb(&["watch", "../s1"]);

    assert_eq!(output.code, Some(1));
    assert_eq!(output.stdout, "");
    insta::assert_snapshot!(output.stderr, @"session-board: usage: session-board watch <session-id>");
    assert!(!board.answers());
}

#[test]
fn the_watcher_pauses_between_its_tries_at_a_reply_that_is_no_json() {
    let board = Board::without_board_server();
    let stranger = Stranger::start(board.port);
    let mut watcher = Watcher::start(&board, "s1");

    sleep(IDLE);

    // One try at once and one after each pause of 1 s and 2 s, where a watcher that does not
    // pause makes dozens.
    let asked = stranger.asked();
    assert!((1..=4).contains(&asked), "{asked} requests");
    watcher.assert_keeps_watching();
}

#[test]
fn a_terminated_watcher_ends_at_once_and_reports_the_signal() {
    let board = board_with_session();
    let mut watcher = Watcher::listening(&board, "s1");

    let terminated = Instant::now();
    watcher.signal(Signal::TERM);
    let ended = watcher.result(Duration::from_secs(5));

    assert!(terminated.elapsed() < Duration::from_secs(5));
    assert_eq!(
        ended,
        Some(Ended {
            code: Some(143),
            stdout: String::new(),
            stderr: String::new()
        })
    );
    let watchers = &api(&board, "GET", "stats", &json!({}))["watchers"];
    assert_eq!(watchers["endReasons"], json!({"signal": 1}));
    assert_eq!(watchers["signals"], json!({"TERM": 1}));
    assert!(wait_until(REPORT, || !is_listening(&board, "s1")));
}

#[test]
fn the_watcher_s_directory_exists_while_it_listens_and_is_removed_when_it_ends() {
    let board = board_with_session();
    let mut watcher = Watcher::listening(&board, "s1");
    assert_eq!(watcher_dirs(&board).len(), 1);

    hand_back(&board, "merge-pr-1", &json!({"done": true}));

    assert_eq!(watcher.ended(), Ended::of(0, "merge-pr-1: done\n"));
    assert_eq!(watcher_dirs(&board), Vec::<PathBuf>::new());
}

#[test]
fn watcher_directories_left_unmarked_for_long_are_removed_and_fresh_ones_kept() {
    let board = board_with_session();
    let left_long_ago = watchers_dir(&board).join("killed-long-ago");
    let left_just_now = watchers_dir(&board).join("killed-just-now");
    for dir in [&left_long_ago, &left_just_now] {
        fs::create_dir_all(dir).expect("a watcher directory");
    }
    File::open(&left_long_ago)
        .expect("the directory")
        .set_times(FileTimes::new().set_modified(SystemTime::now() - Duration::from_hours(2)))
        .expect("an old mtime");

    let _watcher = Watcher::listening(&board, "s1");

    let dirs = watcher_dirs(&board);
    assert_eq!(dirs.len(), 2, "{dirs:?}");
    assert!(dirs.contains(&left_just_now));
    assert!(!dirs.contains(&left_long_ago));
}

#[test]
fn the_watcher_keeps_watching_across_a_server_restart() {
    let board = board_with_session();
    let mut watcher = Watcher::listening(&board, "s1");

    assert!(board.sb(&["stop"]).success());
    assert!(
        wait_until(REPORT, || !board.answers()),
        "the server stays up"
    );
    // The watcher starts a server of its own after its next pause.
    assert!(
        wait_until(REPORT, || is_listening(&board, "s1")),
        "the watcher did not come back"
    );
    hand_back(&board, "merge-pr-1", &json!({"done": true}));

    assert_eq!(watcher.ended(), Ended::of(0, "merge-pr-1: done\n"));
}

/// Something on the board's port that claims to be a board server, and answers every POST with
/// a page of HTML.
struct Stranger {
    asked: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Stranger {
    fn start(port: u16) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("the board's port");
        listener.set_nonblocking(true).expect("a non-blocking port");
        let asked = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (asked, stop) = (Arc::clone(&asked), Arc::clone(&stop));
            thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => answer_as_stranger(stream, &asked),
                        Err(_) => sleep(Duration::from_millis(5)),
                    }
                }
            })
        };
        Self {
            asked,
            stop,
            thread: Some(thread),
        }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::Relaxed)
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn answer_as_stranger(mut stream: TcpStream, asked: &AtomicUsize) {
    stream
        .set_nonblocking(false)
        .expect("a blocking connection");
    let mut reader = BufReader::new(stream.try_clone().expect("a second handle"));
    let mut line = String::new();
    reader.read_line(&mut line).expect("a request line");
    let is_post = line.starts_with("POST ");
    let mut length = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).expect("a header");
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().expect("a length");
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).expect("the body");
    let text = if is_post {
        asked.fetch_add(1, Ordering::Relaxed);
        "<html>not the board</html>"
    } else {
        r#"{"service": "session-board"}"#
    };
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}
