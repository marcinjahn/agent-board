#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use common::{Harness, capture_logs, logged};
use serde_json::{Value, json};

const PROJECT: &str = "-home-user-project";

/// What a transcript holds besides its titles, which must never reach the log.
const MARKER: &str = "secret conversation";

/// Long enough for several passes of the titles task, which runs every two seconds.
const WAIT: Duration = Duration::from_secs(10);

fn filler(sid: &str) -> String {
    format!(
        "{}\n",
        json!({"type": "user", "message": MARKER, "sessionId": sid})
    )
}

fn custom(sid: &str, title: &str) -> String {
    format!(
        "{}\n",
        json!({"type": "custom-title", "customTitle": title, "sessionId": sid})
    )
}

fn automatic(sid: &str, title: &str) -> String {
    format!(
        "{}\n",
        json!({"type": "ai-title", "aiTitle": title, "sessionId": sid})
    )
}

/// A board with sessions that run, whose transcripts are fabricated in its projects directory.
struct Bench {
    board: Harness,
    lifelines: Vec<File>,
}

impl Bench {
    fn new() -> Self {
        Self {
            board: Harness::new(),
            lifelines: Vec::new(),
        }
    }

    /// A session that runs for as long as the bench is kept, with `title` as its own title.
    fn session(&mut self, sid: &str, title: Option<&str>) {
        let session = title.map_or_else(|| json!({}), |title| json!({"title": title}));
        self.board.write_board(
            sid,
            &json!({"version": 1, "seq": 1, "session": session, "items": {}, "deliveries": {}}),
        );
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        self.lifelines.push(lifeline);
    }

    fn project_dir(&self) -> PathBuf {
        let dir = self.board.path("projects").join(PROJECT);
        fs::create_dir_all(&dir).expect("project directory");
        dir
    }

    fn transcript_path(&self, sid: &str) -> PathBuf {
        self.project_dir().join(format!("{sid}.jsonl"))
    }

    fn write_transcript(&self, sid: &str, content: &str) {
        fs::write(self.transcript_path(sid), content).expect("transcript");
    }

    fn append_to_transcript(&self, sid: &str, content: &str) {
        OpenOptions::new()
            .append(true)
            .open(self.transcript_path(sid))
            .expect("transcript")
            .write_all(content.as_bytes())
            .expect("appended lines");
    }

    fn make_fifo(&self, sid: &str) {
        let status = Command::new("mkfifo")
            .arg(self.transcript_path(sid))
            .status()
            .expect("mkfifo runs");
        assert!(status.success(), "mkfifo failed: {status}");
    }

    fn start(&self) {
        drop(self.board.app.spawn_background());
    }

    /// The session as the board poll lists it.
    async fn polled(&self, sid: &str) -> Value {
        let reply = self.board.get("/api/board").await;
        assert_eq!(reply.status, StatusCode::OK);
        let mut body = reply.json();
        assert_eq!(body["unreadable"], json!([]), "no board is unreadable");
        body["sessions"]
            .as_array_mut()
            .expect("sessions")
            .iter_mut()
            .map(Value::take)
            .find(|session| session["id"] == sid)
            .unwrap_or_else(|| panic!("session {sid} is not in the board poll"))
    }

    async fn viewed(&self, sid: &str) -> Value {
        let reply = self.board.get(&format!("/api/sessions/{sid}")).await;
        assert_eq!(reply.status, StatusCode::OK);
        reply.json()
    }

    async fn until_polled_with_title(&self, sid: &str, title: &str) {
        let deadline = Instant::now() + WAIT;
        loop {
            if self.polled(sid).await["displayedTitle"] == title {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "session {sid} was not shown as {title:?}: {}",
                self.polled(sid).await
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
}

async fn until_logged(needle: &str) {
    let deadline = Instant::now() + WAIT;
    while !logged().contains(needle) {
        assert!(
            Instant::now() < deadline,
            "the log never held {needle:?}: {}",
            logged()
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn lines_with(needle: &str) -> usize {
    logged()
        .lines()
        .filter(|line| line.contains(needle))
        .count()
}

#[tokio::test]
async fn the_displayed_title_is_the_custom_title_then_the_sessions_title_then_the_automatic_one() {
    let mut bench = Bench::new();
    bench.session("renamed", Some("Own"));
    bench.write_transcript(
        "renamed",
        &format!(
            "{}{}{}{}{}",
            custom("renamed", "First"),
            filler("renamed"),
            automatic("renamed", "Automatic"),
            custom("renamed", "Second"),
            filler("renamed"),
        ),
    );
    bench.session("titled", Some("Own"));
    bench.write_transcript(
        "titled",
        &format!(
            "{}{}{}",
            automatic("titled", "Older"),
            filler("titled"),
            automatic("titled", "Newer")
        ),
    );
    bench.session("automatic", None);
    bench.write_transcript(
        "automatic",
        &format!(
            "{}{}{}",
            automatic("automatic", "Older"),
            filler("automatic"),
            automatic("automatic", "Newer")
        ),
    );
    bench.session("untitled", None);
    bench.write_transcript("untitled", &filler("untitled"));
    bench.start();

    bench.until_polled_with_title("renamed", "Second").await;

    let renamed = bench.polled("renamed").await;
    assert_eq!(renamed["title"], "Own");
    let titled = bench.polled("titled").await;
    assert_eq!(titled["title"], "Own");
    assert_eq!(titled["displayedTitle"], "Own");
    let automatic = bench.polled("automatic").await;
    assert_eq!(automatic["displayedTitle"], "Newer");
    assert!(automatic.get("title").is_none());
    let untitled = bench.polled("untitled").await;
    assert!(untitled.get("displayedTitle").is_none(), "{untitled}");
    assert!(untitled.get("title").is_none());
}

#[tokio::test]
async fn a_rename_appended_to_a_live_session_appears_in_the_board_poll() {
    let mut bench = Bench::new();
    bench.session("s", Some("Own"));
    bench.write_transcript("s", &format!("{}{}", filler("s"), custom("s", "Before")));
    bench.start();
    bench.until_polled_with_title("s", "Before").await;

    bench.append_to_transcript("s", &format!("{}{}", filler("s"), custom("s", "After")));
    bench.until_polled_with_title("s", "After").await;
    assert_eq!(bench.polled("s").await["title"], "Own");
}

#[tokio::test]
async fn a_transcript_that_gives_no_title_leaves_the_session_as_it_is() {
    let mut bench = Bench::new();
    let cases = [
        "missing",
        "directory",
        "fifo",
        "symlink",
        "empty",
        "cut",
        "not-json",
        "other-session",
        "not-text",
    ];
    for sid in cases {
        bench.session(sid, Some("Own"));
    }
    bench.session("sentinel", Some("Own"));
    bench.write_transcript("sentinel", &custom("sentinel", "Found"));

    fs::create_dir(bench.transcript_path("directory")).expect("a directory");
    bench.make_fifo("fifo");
    let target = bench.project_dir().join("real-symlink-target.txt");
    fs::write(
        &target,
        format!(
            "{}{}",
            filler("symlink"),
            custom("symlink", "Behind a link")
        ),
    )
    .expect("the target");
    symlink(&target, bench.transcript_path("symlink")).expect("a symlink");
    bench.write_transcript("empty", "");
    bench.write_transcript(
        "cut",
        &format!(
            "{}{{\"type\":\"custom-title\",\"customTitle\":\"Cut o",
            filler("cut")
        ),
    );
    bench.write_transcript(
        "not-json",
        &format!(
            "{}custom-title ai-title not JSON at all\n{{\"type\":\"custom-title\", broken\n",
            filler("not-json")
        ),
    );
    bench.write_transcript(
        "other-session",
        &format!(
            "{}{}{}",
            filler("other-session"),
            custom("someone-else", "Not mine"),
            automatic("someone-else", "Not mine either")
        ),
    );
    let line = |value: Value| format!("{value}\n");
    bench.write_transcript(
        "not-text",
        &[
            filler("not-text"),
            line(json!({"type": "custom-title", "customTitle": 42, "sessionId": "not-text"})),
            line(json!({"type": "custom-title", "customTitle": ["T"], "sessionId": "not-text"})),
            line(json!({"type": "ai-title", "aiTitle": {"text": "T"}, "sessionId": "not-text"})),
            line(json!({"type": "ai-title", "aiTitle": null, "sessionId": "not-text"})),
        ]
        .concat(),
    );

    let mut before = Vec::new();
    for sid in cases {
        before.push((bench.viewed(sid).await, bench.polled(sid).await));
    }
    bench.start();
    bench.until_polled_with_title("sentinel", "Found").await;

    for (sid, (view, polled)) in cases.into_iter().zip(before) {
        assert_eq!(bench.viewed(sid).await, view, "the view of {sid}");
        assert_eq!(bench.polled(sid).await, polled, "the poll of {sid}");
    }
}

#[tokio::test]
async fn a_title_in_the_first_line_of_a_large_transcript_is_not_read_but_the_last_one_is() {
    let mut bench = Bench::new();
    bench.session("big", None);
    let path = bench.transcript_path("big");
    let mut file = BufWriter::new(File::create(&path).expect("transcript"));
    file.write_all(custom("big", "Long forgotten").as_bytes())
        .expect("first line");
    let line = filler("big");
    for _ in 0..=(5 * 1024 * 1024 / line.len()) {
        file.write_all(line.as_bytes()).expect("filler");
    }
    file.write_all(automatic("big", "Recent").as_bytes())
        .expect("last line");
    file.flush().expect("flushed");
    drop(file);
    assert!(fs::metadata(&path).expect("metadata").len() > 5 * 1024 * 1024);
    bench.start();

    bench.until_polled_with_title("big", "Recent").await;
    assert_eq!(bench.viewed("big").await["displayedTitle"], "Recent");
}

#[tokio::test]
async fn a_fifo_named_like_a_transcript_does_not_stall_the_titles() {
    capture_logs();
    let mut bench = Bench::new();
    bench.session("stalling-fifo", Some("Own"));
    bench.make_fifo("stalling-fifo");
    bench.session("stalling-other", None);
    bench.write_transcript("stalling-other", &custom("stalling-other", "Before"));
    bench.start();

    until_logged("cannot read the transcript of session stalling-fifo").await;
    bench
        .until_polled_with_title("stalling-other", "Before")
        .await;
    bench.append_to_transcript("stalling-other", &custom("stalling-other", "After"));
    bench
        .until_polled_with_title("stalling-other", "After")
        .await;

    assert_eq!(
        lines_with("cannot read the transcript of session stalling-fifo: not a regular file"),
        1,
        "{}",
        logged()
    );
    let fifo = bench.polled("stalling-fifo").await;
    assert_eq!(fifo["displayedTitle"], "Own");
    assert_eq!(fifo["title"], "Own");
}

#[tokio::test]
async fn the_log_holds_nothing_of_a_transcript_but_why_it_cannot_be_read() {
    capture_logs();
    let mut bench = Bench::new();
    bench.session("log-unreadable", None);
    let target = bench.project_dir().join("real-log-target.txt");
    fs::write(
        &target,
        format!(
            "{}{}",
            filler("log-unreadable"),
            custom("log-unreadable", "Linked")
        ),
    )
    .expect("the target");
    symlink(&target, bench.transcript_path("log-unreadable")).expect("a symlink");
    bench.session("log-valid", None);
    bench.write_transcript(
        "log-valid",
        &format!("{}{}", filler("log-valid"), custom("log-valid", "One")),
    );
    bench.session("log-invalid", None);
    bench.write_transcript(
        "log-invalid",
        &format!(
            "{MARKER}, not JSON\n{}{{\"type\":\"custom-title\",\"message\":\"{MARKER}",
            filler("log-invalid")
        ),
    );
    bench.start();

    bench.until_polled_with_title("log-valid", "One").await;
    for title in ["Two", "Three"] {
        bench.append_to_transcript(
            "log-valid",
            &format!("{}{}", filler("log-valid"), custom("log-valid", title)),
        );
        bench.until_polled_with_title("log-valid", title).await;
    }

    let log = logged();
    assert!(!log.contains(MARKER), "{log}");
    assert_eq!(
        lines_with("cannot read the transcript of session log-unreadable:"),
        1,
        "{log}"
    );
    assert_eq!(lines_with("log-valid"), 0, "{log}");
    assert_eq!(lines_with("log-invalid"), 0, "{log}");
}

#[tokio::test]
async fn showing_a_session_answers_with_its_displayed_title() {
    let mut bench = Bench::new();
    bench.session("shown", Some("Own"));
    bench.write_transcript("shown", &custom("shown", "Renamed"));
    bench.start();
    bench.until_polled_with_title("shown", "Renamed").await;

    let reply = bench
        .board
        .post("/api/sessions/shown/shown", &json!({}))
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let view = reply.json();
    assert_eq!(view["displayedTitle"], "Renamed");
    assert_eq!(view["title"], "Own");
}
