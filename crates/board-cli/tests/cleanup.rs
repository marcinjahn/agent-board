//! `session-board cleanup` run as the user runs it: with a board server and without one, asked on
//! a terminal and not.
//!
//! Every run goes through [`Board::command`] or the [`Sandbox`], which give it a state directory,
//! a runtime directory, a projects directory, a port and a home of its own, all temporary, and
//! check the first two before anything starts.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::collections::BTreeMap;
use std::fs::{self, File, Permissions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use board_cli::state_lock;
use board_session_host::Size;
use serde_json::{Value, json};
use tempfile::TempDir;

use common::{Board, Output, assert_temporary};
use pty::{Sandbox, Terminal};

const DAY: Duration = Duration::from_hours(24);
const QUESTION: &[u8] = b"Remove? [y/N] ";
const SERVER_CANNOT_START: &str = "The board server cannot start until this is answered.";
const OLDER_BACKUP: &str = "board-skill-backup-20231114T221320Z";
const NEWER_BACKUP: &str = "board-skill-backup-20260101T000000Z";

/// Writes the board of a session that has no lifeline, so is dead, last changed `age` ago.
fn dead_session(state: &Path, sid: &str, age: Duration) -> PathBuf {
    assert_temporary(state);
    let path = state.join(format!("boards/{sid}.json"));
    let board = json!({
        "version": 1,
        "seq": 1,
        "session": {"title": format!("Made up {sid}")},
        "items": {},
        "deliveries": {},
    });
    write_aged(&path, &board.to_string(), age);
    path
}

fn write_aged(path: &Path, content: &str, age: Duration) {
    fs::create_dir_all(path.parent().expect("its directory")).expect("the directory");
    fs::write(path, content).expect("the file is written");
    File::options()
        .write(true)
        .open(path)
        .expect("the file opens")
        .set_modified(SystemTime::now() - age)
        .expect("its time is set");
}

/// Everything below `root`, by path: its type, content or link target, and time of last change.
fn tree(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut tree = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("an entry").path();
            let metadata = fs::symlink_metadata(&path).expect("its metadata");
            let content = if metadata.is_file() {
                format!("{:?}", fs::read(&path).ok())
            } else {
                format!("{:?}", fs::read_link(&path).ok())
            };
            tree.insert(
                path.clone(),
                format!(
                    "{:?} {content} {:?}",
                    metadata.file_type(),
                    metadata.modified().expect("its time")
                ),
            );
            if metadata.is_dir() {
                pending.push(path);
            }
        }
    }
    tree
}

fn assert_failed(output: &Output, message: &str) {
    assert_eq!(output.code, Some(1), "{output:?}");
    assert_eq!(output.stderr, format!("session-board: {message}\n"));
}

/// A server on a board's port that answers the health check as a board server does, every
/// `POST /api/cleanup` with the next of the replies it was given, and keeps what was asked.
struct FakeServer {
    requests: Arc<Mutex<Vec<(String, String)>>>,
}

impl FakeServer {
    fn start(port: u16, replies: Vec<(u16, Value)>) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("the port is free");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        thread::spawn(move || {
            let mut replies = replies.into_iter();
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.expect("a connection"));
                let mut request_line = String::new();
                reader.read_line(&mut request_line).expect("the request");
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).expect("a header");
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        length = value.trim().parse().expect("a length");
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("the body");
                let path = request_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                let (status, reply) = if path == "/health" {
                    (200, json!({"service": "session-board"}))
                } else {
                    seen.lock()
                        .expect("the requests")
                        .push((path, String::from_utf8(body).expect("UTF-8")));
                    replies
                        .next()
                        .unwrap_or_else(|| (500, json!({"error": "not expected"})))
                };
                let reply = reply.to_string();
                let _ = write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });
        Self { requests }
    }

    /// The paths and bodies of the requests other than health checks.
    fn requests(&self) -> Vec<(String, Value)> {
        self.requests
            .lock()
            .expect("the requests")
            .iter()
            .map(|(path, body)| (path.clone(), serde_json::from_str(body).expect("JSON")))
            .collect()
    }
}

fn listed(id: &str, title: &str) -> Value {
    let (kind, name) = id.split_once('/').expect("kind/name");
    json!({
        "id": id,
        "kind": kind,
        "name": name,
        "title": title,
        "lastChanged": "2026-12-01T23:30:00Z",
        "bytes": 100,
    })
}

#[test]
fn without_a_terminal_and_without_yes_nothing_is_removed() {
    let board = Board::without_service();
    let dead = dead_session(board.state(), "gone", 10 * DAY);

    let output = board.sb(&["cleanup"]);

    assert_failed(
        &output,
        "cleanup: nothing was removed: without a terminal it cannot ask; use --yes to remove \
         what is listed",
    );
    assert!(output.stdout.contains("Made up gone"), "{output:?}");
    assert!(dead.exists());
}

#[test]
fn without_a_terminal_and_with_nothing_to_remove_it_succeeds() {
    let board = Board::without_service();
    dead_session(board.state(), "recent", DAY);

    assert_eq!(
        board.sb(&["cleanup"]),
        Output::of(0, "Nothing to remove.\n")
    );
}

#[test]
fn a_dry_run_without_a_server_leaves_no_trace() {
    let board = Board::without_service();
    dead_session(board.state(), "gone", 10 * DAY);
    let before = tree(board.state());

    for args in [
        &["cleanup", "--dry-run"][..],
        &["cleanup", "--dry-run", "--yes"],
    ] {
        let output = board.sb(args);
        assert_eq!(output.code, Some(0), "{output:?}");
        assert_eq!(output.stderr, "");
        assert!(output.stdout.contains("Total: 1 entry, "), "{output:?}");
        assert_eq!(tree(board.state()), before, "{args:?}");
    }
}

#[test]
fn yes_removes_the_dead_sessions_of_the_age_and_no_others() {
    let board = Board::without_service();
    let old = dead_session(board.state(), "old", 10 * DAY);
    let younger = dead_session(board.state(), "younger", 3 * DAY);
    let live = dead_session(board.state(), "live", 10 * DAY);
    let lifeline = board.state().join("lifelines/live");
    write_aged(&lifeline, "", 10 * DAY);
    let held = File::open(&lifeline).expect("the lifeline");
    held.lock().expect("the lifeline is held");

    let output = board.sb(&["cleanup", "--yes"]);
    assert_eq!(output.code, Some(0), "{output:?}");
    assert_eq!(output.stderr, "");
    assert!(output.stdout.contains("\nRemoved:\n"), "{output:?}");
    assert!(!old.exists() && younger.exists() && live.exists());

    let output = board.sb(&["cleanup", "--older-than", "48h", "--yes"]);
    assert_eq!(output.code, Some(0), "{output:?}");
    assert!(!younger.exists() && live.exists());
}

#[test]
fn a_time_is_written_in_the_local_time_zone() {
    let board = Board::without_service();
    let dead = dead_session(board.state(), "gone", Duration::ZERO);
    File::options()
        .write(true)
        .open(dead)
        .expect("the board")
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        .expect("its time is set");

    let output = board.sb_with(&["cleanup", "--dry-run"], "", &[("TZ", "Etc/GMT-2")]);

    assert!(output.stdout.contains("2023-11-15 00:13"), "{output:?}");
}

#[test]
fn a_running_server_does_the_listing_and_the_removal() {
    let board = Board::serving();
    let dead = dead_session(board.state(), "gone", 10 * DAY);
    let _outside = skill_backups(board.home());
    let claude = board.home().join(".claude");
    let before = tree(&claude);

    let listed = board.sb(&["cleanup", "--dry-run"]);
    assert_eq!(listed.code, Some(0), "{listed:?}");
    assert!(listed.stdout.contains("Made up gone"), "{listed:?}");
    assert!(dead.exists());

    let removed = board.sb(&["cleanup", "--yes"]);
    assert_eq!(removed.code, Some(0), "{removed:?}");
    assert_eq!(removed.stderr, "");
    assert!(!dead.exists());
    assert!(
        removed.stdout.contains(&not_removed(board.home())),
        "{removed:?}"
    );
    assert_eq!(tree(&claude), before);
    assert!(
        board.server_log().contains("cleaned up session gone"),
        "{}",
        board.server_log()
    );
}

#[test]
fn a_server_on_another_state_directory_removes_nothing() {
    let board = Board::serving();
    let other = TempDir::new().expect("a state directory");
    assert_temporary(other.path());
    let dead = dead_session(other.path(), "gone", 10 * DAY);
    let served = dead_session(board.state(), "served", 10 * DAY);
    let state = other.path().to_str().expect("UTF-8");

    let output = board.sb_with(&["cleanup", "--yes"], "", &[("SESSION_BOARD_STATE", state)]);

    assert_failed(
        &output,
        &format!(
            "cleanup: nothing was removed: the board server has another state directory: {}",
            board.state().canonicalize().expect("the state").display()
        ),
    );
    assert!(dead.exists() && served.exists());
}

#[test]
fn an_older_server_is_to_be_restarted() {
    let board = Board::without_service();
    let dead = dead_session(board.state(), "gone", 10 * DAY);
    let server = FakeServer::start(board.port, vec![(404, json!({"error": "not found"}))]);

    let output = board.sb(&["cleanup", "--yes"]);

    assert_failed(
        &output,
        "cleanup: nothing was removed: the board server is older than this command and cannot \
         clean up; restart the board service and try again",
    );
    assert_eq!(server.requests().len(), 1);
    assert!(dead.exists());
}

#[test]
fn what_the_server_keeps_and_fails_to_remove_is_said() {
    let board = Board::without_service();
    let server = FakeServer::start(
        board.port,
        vec![
            (
                200,
                json!({
                    "entries": [
                        listed("session/a", "Red \u{1b}[31malert"),
                        listed("session/b", "Back again"),
                        listed("session/c", "Stuck"),
                    ],
                    "bytes": 300,
                    "unclear": [],
                }),
            ),
            (
                200,
                json!({
                    "removed": [listed("session/a", "Red \u{1b}[31malert")],
                    "bytes": 100,
                    "kept": [],
                    "failed": [{"id": "session/c", "error": "denied"}],
                }),
            ),
        ],
    );

    let _outside = skill_backups(board.home());

    let output = board.sb(&["cleanup", "--yes"]);

    assert_eq!(output.code, Some(1), "{output:?}");
    assert_eq!(
        output.stderr,
        "session-board: cleanup: cannot remove session/c: denied\n"
    );
    assert!(!output.stdout.contains('\u{1b}'), "{output:?}");
    assert!(
        output.stdout.contains(&not_removed(board.home())),
        "{output:?}"
    );
    assert!(
        output.stdout.contains("Total: 3 entries, 300 B\n"),
        "{output:?}"
    );
    assert!(
        output
            .stdout
            .ends_with("\nKept:\n  session/b\n    in use now, or no longer there\n"),
        "{output:?}"
    );
    let state = board.state().to_str().expect("UTF-8");
    assert_eq!(
        server.requests(),
        [
            (
                "/api/cleanup".to_owned(),
                json!({"stateDir": state, "olderThanSeconds": 604_800})
            ),
            (
                "/api/cleanup".to_owned(),
                json!({
                    "stateDir": state,
                    "olderThanSeconds": 604_800,
                    "remove": ["session/a", "session/b", "session/c"],
                })
            ),
        ]
    );
}

#[test]
fn a_held_lock_without_a_server_removes_nothing() {
    let board = Board::without_service();
    let dead = dead_session(board.state(), "gone", 10 * DAY);
    let _lock = state_lock::acquire(board.state()).expect("the lock");
    let message = format!(
        "cleanup: nothing was removed: the lock of the state directory {} is held, but no board \
         server answers on port {}",
        board.state().display(),
        board.port
    );

    for args in [&["cleanup", "--dry-run"][..], &["cleanup", "--yes"]] {
        let output = board.sb(args);
        assert_failed(&output, &message);
        assert_eq!(output.stdout, "", "{args:?}");
    }
    assert!(dead.exists());
}

#[test]
fn a_missing_state_directory_is_not_created() {
    for board in [Board::without_service(), Board::serving()] {
        let absent = board.home().join("absent");
        assert_temporary(&absent);
        let state = absent.to_str().expect("UTF-8");

        for args in [&["cleanup", "--dry-run"][..], &["cleanup", "--yes"]] {
            let output = board.sb_with(args, "", &[("SESSION_BOARD_STATE", state)]);
            assert_eq!(output, Output::of(0, "Nothing to remove.\n"), "{args:?}");
            assert!(!absent.exists(), "{args:?}");
        }
    }
}

#[test]
fn the_board_service_is_never_started() {
    let board = Board::new();
    dead_session(board.state(), "gone", 10 * DAY);

    for args in [&["cleanup", "--dry-run"][..], &["cleanup", "--yes"]] {
        assert_eq!(board.sb(args).code, Some(0), "{args:?}");
    }

    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}

#[test]
fn a_cage_is_refused_before_anything_is_read_or_asked() {
    let board = Board::without_service();
    dead_session(board.state(), "gone", 10 * DAY);
    let server = FakeServer::start(board.port, Vec::new());
    let before = tree(board.state());
    let refusal = "cleanup: this runs on the host, not inside a cage: a cage cannot tell which \
                   of the host's sessions are running; run it in a terminal on the host";

    for args in [&["cleanup", "--dry-run"][..], &["cleanup", "--yes"]] {
        let output = board.sb_with(args, "", &[("AGENT_CAGE", "1")]);
        assert_failed(&output, refusal);
        assert_eq!(output.stdout, "", "{args:?}");
    }
    // An unreadable setting would be the first thing found by anything that came before.
    let output = board.sb_with(
        &["cleanup"],
        "",
        &[("AGENT_CAGE", "1"), ("SESSION_BOARD_PORT", "none")],
    );
    assert_failed(&output, refusal);

    assert_eq!(server.requests(), []);
    assert_eq!(tree(board.state()), before);
}

/// Fills `~/.claude` of `home` with two skill backups and with what only looks like one.
/// Returns the directory outside it that a symlink of a backup's name points to.
fn skill_backups(home: &Path) -> TempDir {
    assert_temporary(home);
    let claude = home.join(".claude");
    let outside = TempDir::new().expect("a directory outside");
    fs::write(outside.path().join("large"), vec![0; 1 << 20]).expect("a large file");
    for (backup, length) in [(OLDER_BACKUP, 10), (NEWER_BACKUP, 2048)] {
        let directory = claude.join(backup).join("skills");
        fs::create_dir_all(&directory).expect("a backup");
        fs::write(directory.join("SKILL.md"), vec![b'a'; length]).expect("its file");
    }
    symlink(outside.path(), claude.join(OLDER_BACKUP).join("linked")).expect("a link inside");
    symlink(
        outside.path().join("large"),
        claude.join(OLDER_BACKUP).join("linked-file"),
    )
    .expect("a link to a file inside");
    for name in [
        "board-skill-backup-old",
        "board-skill-backup-20231114T221320Z.old",
    ] {
        fs::create_dir(claude.join(name)).expect("a directory that is no backup");
    }
    fs::write(claude.join("board-skill-backup-20240101T000000Z"), "").expect("a file");
    symlink(
        outside.path(),
        claude.join("board-skill-backup-20250101T000000Z"),
    )
    .expect("a link of a backup's name");
    outside
}

fn not_removed(home: &Path) -> String {
    let claude = home.join(".claude");
    format!(
        "\nNot removed (skill backups, which you can delete by hand):\n  {}\n    10 B\n  {}\n    2.0 KB\n",
        claude.join(OLDER_BACKUP).display(),
        claude.join(NEWER_BACKUP).display()
    )
}

#[test]
fn skill_backups_are_listed_and_never_touched() {
    let board = Board::without_service();
    let _outside = skill_backups(board.home());
    let claude = board.home().join(".claude");
    let before = tree(&claude);
    let section = not_removed(board.home());

    let nothing_else = board.sb(&["cleanup", "--yes"]);
    assert_eq!(
        nothing_else,
        Output::of(0, &format!("Nothing to remove.\n{section}"))
    );
    assert_eq!(tree(&claude), before);

    let dead = dead_session(board.state(), "gone", 10 * DAY);
    let bytes = fs::metadata(&dead).expect("the board").len();
    for args in [&["cleanup", "--dry-run"][..], &["cleanup", "--yes"]] {
        let output = board.sb(args);
        assert_eq!(output.code, Some(0), "{output:?}");
        assert!(
            output
                .stdout
                .contains(&format!("Total: 1 entry, {bytes} B\n{section}")),
            "{output:?}"
        );
        assert_eq!(tree(&claude), before, "{args:?}");
    }
    assert!(!dead.exists());
}

#[test]
fn a_skill_backup_that_cannot_be_read_has_no_size() {
    let board = Board::without_service();
    let backup = board.home().join(".claude").join(OLDER_BACKUP);
    fs::create_dir_all(&backup).expect("a backup");
    fs::set_permissions(&backup, Permissions::from_mode(0o000)).expect("it is closed");
    let readable = fs::read_dir(&backup).is_ok();

    let output = board.sb(&["cleanup", "--dry-run"]);

    fs::set_permissions(&backup, Permissions::from_mode(0o755)).expect("it is opened");
    assert_eq!(output.code, Some(0), "{output:?}");
    // Root reads a directory whatever its mode.
    if !readable {
        assert!(
            output
                .stdout
                .ends_with(&format!("{}\n    size unknown\n", backup.display())),
            "{output:?}"
        );
    }
}

/// Runs `cleanup` on a terminal, types `typed` once it asks, and returns whether the dead session
/// is still there and what the terminal showed.
fn answer(typed: &[u8]) -> (bool, String) {
    let sandbox = Sandbox::new();
    let dead = dead_session(sandbox.state(), "gone", 10 * DAY);
    let terminal = Terminal::new(Size {
        cols: 200,
        rows: 50,
    });
    let mut cleanup = sandbox.start(&terminal, ["cleanup"]);
    terminal.wait_for(QUESTION);
    assert!(
        state_lock::is_held(sandbox.state()).expect("the lock"),
        "no server can start while it asks"
    );

    terminal.write(typed);

    assert_eq!(cleanup.wait().code(), Some(0));
    let kept = dead.exists();
    let end: &[u8] = if kept {
        b"Nothing was removed."
    } else {
        b"Removed:"
    };
    let shown = String::from_utf8_lossy(&terminal.wait_for(end)).into_owned();
    assert!(shown.contains(SERVER_CANNOT_START), "{shown}");
    (kept, shown)
}

#[test]
fn y_and_yes_remove() {
    for typed in [&b"y\r"[..], b"YES\r"] {
        let (kept, shown) = answer(typed);
        assert!(!kept, "{shown}");
    }
}

#[test]
fn anything_else_and_the_end_of_the_input_remove_nothing() {
    for typed in [&b"\r"[..], b"n\r", b"yess\r", b"\x04"] {
        let (kept, shown) = answer(typed);
        assert!(kept, "{typed:?}: {shown}");
    }
}

#[test]
fn skill_backups_stay_after_a_no() {
    let sandbox = Sandbox::new();
    dead_session(sandbox.state(), "gone", 10 * DAY);
    let _outside = skill_backups(sandbox.home());
    let claude = sandbox.home().join(".claude");
    let before = tree(&claude);
    let terminal = Terminal::new(Size {
        cols: 200,
        rows: 50,
    });
    let mut cleanup = sandbox.start(&terminal, ["cleanup"]);
    terminal.wait_for(QUESTION);

    terminal.write(b"n\r");

    assert_eq!(cleanup.wait().code(), Some(0));
    let shown = String::from_utf8_lossy(&terminal.wait_for(b"Nothing was removed.")).into_owned();
    assert!(shown.contains(NEWER_BACKUP), "{shown}");
    assert_eq!(tree(&claude), before);
}
