//! `session-board watch` against a real board server, and against something else on its port.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs::{self, File, FileTimes};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle, sleep};
use std::time::{Duration, Instant, SystemTime};

use common::*;
use serde_json::json;

/// A running board with session `s1`, which has an action and a decision open.
fn board_with_session() -> Board {
    let board = Board::new();
    board.sb_ok(&["start"]);
    board.session("s1", &json!({"title": "test session"}));
    board.item(
        "s1",
        "merge-pr-1",
        &json!({"kind": "action", "title": "Merge #1"}),
    );
    board.item(
        "s1",
        "pick-ttl",
        &json!({"kind": "decision", "title": "Pick a TTL"}),
    );
    board
}

/// What a watcher left once it ended.
fn ended(watcher: &mut Watcher) -> Output {
    watcher.result(REPORT_TIMEOUT).expect("the watcher ended")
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
    board.hand_back("s1", "pick-ttl", &json!({"answer": "5 \"minutes\""}));

    let mut watcher = board.start_watcher("s1");

    insta::assert_snapshot!(ended(&mut watcher).text(&board));
}

#[test]
fn a_running_watcher_ends_when_the_user_ticks_an_action() {
    let board = board_with_session();
    let mut watcher = board.start_listening_watcher("s1");

    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

    insta::assert_snapshot!(ended(&mut watcher).text(&board));
}

#[test]
fn the_watcher_reports_an_action_done_by_an_agent_with_its_note() {
    let board = board_with_session();
    board.item(
        "s1",
        "rotate-key",
        &json!({"kind": "action", "title": "Rotate the API key"}),
    );
    let mut watcher = board.start_listening_watcher("s1");

    board.api(
        "POST",
        "sessions/s1/items/rotate-key/done",
        Some(&json!({"note": "rotated it, the \"old\" one is revoked"})),
    );

    insta::assert_snapshot!(ended(&mut watcher).text(&board));
}

#[test]
fn the_watcher_reports_an_action_done_by_an_agent_without_a_note() {
    let board = board_with_session();
    board.api("POST", "sessions/s1/items/merge-pr-1/done", None);

    let mut watcher = board.start_watcher("s1");

    insta::assert_snapshot!(ended(&mut watcher).text(&board));
}

#[test]
fn the_watcher_reports_a_deploy_request_with_its_url() {
    let board = Board::new();
    board.sb_ok(&["start"]);
    let mut watcher = board.make_hub("hub");

    let reply = board.api(
        "POST",
        "deploy-requests",
        Some(&json!({"url": pull_url("acme-garden-search", 412)})),
    );

    assert_eq!(reply["session"], "hub");
    insta::assert_snapshot!(ended(&mut watcher).text(&board));
}

#[test]
fn the_watcher_ends_when_nothing_is_left_to_watch() {
    let board = board_with_session();
    board.item("s1", "merge-pr-1", &json!({"status": "done"}));
    board.item("s1", "pick-ttl", &json!({"status": "dropped"}));

    let mut watcher = board.start_watcher("s1");

    insta::assert_snapshot!(ended(&mut watcher).text(&board));
}

#[test]
fn a_newer_watcher_supersedes_the_older_one() {
    let board = board_with_session();
    let mut older = board.start_listening_watcher("s1");

    let mut newer = board.start_watcher("s1");

    insta::assert_snapshot!(ended(&mut older).text(&board));
    assert_eq!(newer.result(IDLE), None, "the watcher ended");
}

#[test]
fn watching_a_session_without_a_board_fails_at_once() {
    let board = Board::new();
    board.sb_ok(&["start"]);

    let mut watcher = board.start_watcher("missing");
    let ended = ended(&mut watcher);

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
    let board = Board::without_service();
    let stranger = Stranger::start(board.port);
    let mut watcher = board.start_watcher("s1");

    sleep(IDLE);

    // One try at once and one after each pause of 1 s and 2 s, where a watcher that does not
    // pause makes dozens.
    let asked = stranger.asked();
    assert!((1..=4).contains(&asked), "{asked} requests");
    assert_eq!(watcher.result(IDLE), None, "the watcher ended");
}

#[test]
fn a_terminated_watcher_ends_at_once_and_reports_the_signal() {
    let board = board_with_session();
    let mut watcher = board.start_listening_watcher("s1");

    let terminated = Instant::now();
    watcher.stop();
    let ended = watcher.result(Duration::ZERO);

    assert!(terminated.elapsed() < Duration::from_secs(5));
    assert_eq!(
        ended,
        Some(Output {
            code: Some(143),
            stdout: String::new(),
            stderr: String::new()
        })
    );
    let watchers = &board.api("GET", "stats", None)["watchers"];
    assert_eq!(watchers["endReasons"], json!({"signal": 1}));
    assert_eq!(watchers["signals"], json!({"TERM": 1}));
    assert!(wait_until(REPORT_TIMEOUT, || {
        board.page_session("s1")["listening"] == false
    }));
}

#[test]
fn the_watcher_s_directory_exists_while_it_listens_and_is_removed_when_it_ends() {
    let board = board_with_session();
    let mut watcher = board.start_listening_watcher("s1");
    assert_eq!(watcher_dirs(&board).len(), 1);

    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

    assert_eq!(ended(&mut watcher), Output::of(0, "merge-pr-1: done\n"));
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

    let _watcher = board.start_listening_watcher("s1");

    let dirs = watcher_dirs(&board);
    assert_eq!(dirs.len(), 2, "{dirs:?}");
    assert!(dirs.contains(&left_just_now));
    assert!(!dirs.contains(&left_long_ago));
}

#[test]
fn the_watcher_keeps_watching_across_a_server_restart() {
    let board = board_with_session();
    let mut watcher = board.start_listening_watcher("s1");

    assert!(board.sb(&["stop"]).success());
    assert!(
        wait_until(REPORT_TIMEOUT, || !board.answers()),
        "the server stays up"
    );
    // The watcher starts a server of its own after its next pause.
    assert!(
        wait_until(REPORT_TIMEOUT, || board.answers()),
        "the watcher did not start a server"
    );
    assert!(
        wait_until(REPORT_TIMEOUT, || {
            board.page_session("s1")["listening"] == true
        }),
        "the watcher did not come back"
    );
    board.hand_back("s1", "merge-pr-1", &json!({"done": true}));

    assert_eq!(ended(&mut watcher), Output::of(0, "merge-pr-1: done\n"));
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
