//! What the server keeps of the calls of a session's agents: where, for how long and what not.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::common::{Harness, capture_logs, logged};
use axum::http::StatusCode;
use board_core::config::TaskActivitySetting;
use serde_json::{Value, json};

const NAME: &str = "work";
const WORKSPACE: &str = "/w/.jj-workspaces/wombat/sample-phase-2-task-5";
/// A word of the command, of the workspace and of the file of [`events_of_two_agents`].
const PRIVATE: [&str; 3] = ["quokka", "wombat", "numbat"];

fn board(session: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 3,
        "session": session,
        "items": {},
        "deliveries": {},
        "link": {
            "name": NAME,
            "programPid": std::process::id(),
            "location": "cage",
            "cwd": "/work",
        },
    })
}

fn board_with_initiative() -> Value {
    board(&json!({"title": "Work", "initiativeDir": "/work/plan"}))
}

/// The event of `agent` with the fields of `more` added.
fn event(kind: &str, agent: &str, second: u32, more: &Value) -> Value {
    let mut event = json!({
        "name": NAME,
        "event": kind,
        "at": format!("2025-12-15T07:00:{second:02}.000Z"),
        "agentId": agent,
    });
    for (key, value) in more.as_object().expect("an object") {
        event[key] = value.clone();
    }
    event
}

/// A command of agent `a` and an edit of agent `b`, whose events arrive in turns.
fn events_of_two_agents() -> [Value; 6] {
    let command = json!({
        "tool": "Bash",
        "callId": "call-a",
        "description": "Enter the workspace",
        "command": {"text": "quokka enter"},
        "workspaces": [{"directory": WORKSPACE, "how": "entered"}],
    });
    let edit = json!({
        "tool": "Edit",
        "callId": "call-b",
        "file": {"inWorkspace": {"directory": WORKSPACE, "path": "src/numbat.rs"}},
        "workspaces": [{"directory": WORKSPACE, "how": "edited"}],
    });
    let entered = json!({"tool": "Bash", "callId": "call-a", "durationMs": 40, "entered": true});
    let edited = json!({"tool": "Edit", "callId": "call-b", "durationMs": 7});
    [
        event("SubagentStart", "a", 1, &json!({})),
        event("SubagentStart", "b", 2, &json!({})),
        event("PreToolUse", "a", 3, &command),
        event("PreToolUse", "b", 4, &edit),
        event("PostToolUse", "a", 6, &entered),
        event("PostToolUse", "b", 5, &edited),
    ]
}

async fn result(board: &Harness, sid: &str, event: &Value) -> Value {
    let path = format!("/api/sessions/{sid}/events");
    let reply = board.post(&path, event).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    reply.json()["result"].clone()
}

async fn take_all(board: &Harness, sid: &str, events: &[Value]) {
    for event in events {
        assert_eq!(result(board, sid, event).await, "taken", "{event}");
    }
}

/// Another server on the directories of `first`.
fn restarted(first: &Harness, setting: TaskActivitySetting) -> Harness {
    Harness::with_config(|config| {
        config.state_dir = first.dir.path().into();
        config.push.private_directory = Some(first.path("private"));
        config.task_activity = setting;
    })
}

fn mode(path: &Path) -> u32 {
    let metadata = fs::metadata(path).expect("metadata");
    metadata.permissions().mode() & 0o777
}

/// The content of every file below `directory`.
fn everything_in(directory: &Path) -> String {
    let mut text = String::new();
    let mut directories = vec![directory.to_owned()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                directories.push(path);
            } else {
                text.push_str(&String::from_utf8_lossy(&fs::read(path).expect("a file")));
            }
        }
    }
    text
}

#[tokio::test]
async fn the_calls_of_a_session_are_kept_in_one_file_that_only_the_user_can_read() {
    let board = Harness::new();
    board.write_board("s", &board_with_initiative());

    take_all(&board, "s", &events_of_two_agents()).await;

    let file = board.path("private/timelines/s.jsonl");
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(&board.path("private/timelines")), 0o700);
    assert_eq!(mode(&board.path("private")), 0o700);
    let kept = fs::read_to_string(file).expect("a file");
    for word in PRIVATE {
        assert!(kept.contains(word), "{word} not in {kept}");
    }
}

#[tokio::test]
async fn a_restarted_server_adds_to_the_file_and_removes_those_without_a_board() {
    let first = Harness::new();
    first.write_board("s", &board_with_initiative());
    let events = events_of_two_agents();
    let (before, after) = events.split_at(4);
    take_all(&first, "s", before).await;
    let file = first.path("private/timelines/s.jsonl");
    let kept = fs::read_to_string(&file).expect("a file");
    let gone = first.path("private/timelines/gone.jsonl");
    fs::copy(&file, &gone).expect("a file without a board");

    let second = restarted(&first, TaskActivitySetting::Full);
    assert!(!gone.exists());
    assert_eq!(fs::read_to_string(&file).expect("a file"), kept);

    take_all(&second, "s", after).await;
    let added = fs::read_to_string(&file).expect("a file");
    assert!(added.starts_with(&kept) && added != kept, "{added}");
}

#[tokio::test]
async fn a_session_without_an_initiative_leaves_no_file() {
    let board_server = Harness::new();
    board_server.write_board("s", &board(&json!({"title": "Work"})));

    take_all(&board_server, "s", &events_of_two_agents()).await;

    assert!(!board_server.path("private/timelines").exists());
}

#[tokio::test]
async fn an_event_that_is_not_taken_is_not_kept() {
    let board = Harness::new();
    board.write_board("s", &board_with_initiative());
    for mut event in events_of_two_agents() {
        event["name"] = "other".into();
        assert_eq!(result(&board, "s", &event).await, "dropped");
        assert_eq!(result(&board, "unknown", &event).await, "no_link");
    }
    assert!(!board.path("private/timelines").exists());
}

#[tokio::test]
async fn events_that_name_neither_an_agent_nor_a_call_are_taken() {
    let board = Harness::new();
    board.write_board("s", &board_with_initiative());
    let named = |kind: &str, second: u32| {
        json!({
            "name": NAME,
            "event": kind,
            "at": format!("2025-12-15T07:00:{second:02}.000Z"),
        })
    };
    let mut call = named("PreToolUse", 2);
    call["tool"] = "Bash".into();
    call["description"] = "Run the tests".into();

    take_all(
        &board,
        "s",
        &[named("UserPromptSubmit", 1), call, named("Stop", 3)],
    )
    .await;

    let state = &board.read_board("s")["session"]["derivedState"]["state"];
    assert!(state.is_string(), "{state}");
}

#[tokio::test]
async fn switched_off_no_path_and_no_command_is_on_disk() {
    let first = Harness::new();
    first.write_board("s", &board_with_initiative());
    take_all(&first, "s", &events_of_two_agents()).await;
    let file = first.path("private/timelines/s.jsonl");
    assert!(file.exists());

    let second = restarted(&first, TaskActivitySetting::Off);
    assert!(!file.exists());
    take_all(&second, "s", &events_of_two_agents()).await;

    assert!(!file.exists());
    let stored = everything_in(first.dir.path());
    assert!(stored.contains("session_event"), "{stored}");
    for word in PRIVATE {
        assert!(!stored.contains(word), "{word} in {stored}");
    }
}

#[tokio::test]
async fn neither_the_event_log_nor_the_board_nor_the_log_holds_a_file_a_command_or_a_workspace() {
    capture_logs();
    let board = Harness::new();
    board.write_board("s", &board_with_initiative());

    take_all(&board, "s", &events_of_two_agents()).await;

    let log = fs::read_to_string(board.path("events.jsonl")).expect("the event log");
    assert!(log.contains("session_event"), "{log}");
    for text in [log, board.read_board("s").to_string(), logged()] {
        for word in PRIVATE {
            assert!(!text.contains(word), "{word} in {text}");
        }
    }
}

#[tokio::test]
async fn a_file_that_cannot_be_written_fails_no_event_and_is_logged_once() {
    const SID: &str = "unwritable-timeline";
    capture_logs();
    let board = Harness::new();
    board.write_board(SID, &board_with_initiative());
    let private = board.path("private");
    fs::create_dir_all(&private).expect("a directory");
    // A directory that others can read is refused.
    fs::set_permissions(&private, Permissions::from_mode(0o755)).expect("permissions");

    take_all(&board, SID, &events_of_two_agents()).await;

    assert!(!board.path("private/timelines").exists());
    let log = logged();
    let told: Vec<_> = log.lines().filter(|line| line.contains(SID)).collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].contains("cannot keep the task activity"),
        "{told:?}"
    );
    for word in PRIVATE.iter().chain(&["Enter the workspace"]) {
        assert!(!told[0].contains(word), "{word} in {told:?}");
    }
}
