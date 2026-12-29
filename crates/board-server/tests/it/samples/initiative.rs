//! The answer that tells the plan of an initiative.

use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::{answered, check, replace, text_at, until};
use crate::common::Harness;
use serde_json::{Value, json};
use tempfile::TempDir;

const VIEW: &str = "/api/sessions/s/initiative";
/// 2026-03-02T09:30:00Z, after the epoch.
const CHANGED: Duration = Duration::from_mins(29_540_730);

/// Writes `text` with the same modification time on every run.
pub(super) fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
    fs::write(path, text).expect("a plan file");
    let file = File::options().write(true).open(path).expect("a plan file");
    file.set_modified(SystemTime::UNIX_EPOCH + CHANGED)
        .expect("a modification time");
}

/// Writes an initiative whose phases and tasks have every mark, and with entries the
/// server leaves out.
pub(super) fn write_plan(directory: &Path) {
    let phases = json!({"initiative": "sign-in", "phases": [
        {"id": 1, "title": "Tokens", "dir": "one", "status": "completed", "blockedBy": [],
         "upstreamGate": null, "branch": "tokens", "prUrl": "https://git.example/app/pull/1",
         "commitUrl":
             "https://github.com/made-up/app/commit/0123456789abcdef0123456789abcdef01234567",
         "startedAt": "2026-02-23T08:15:00Z", "completedAt": "2026-02-24T16:40:00Z",
         "description": "Sessions are kept by tokens that expire."},
        {"id": 2, "title": "Login page", "dir": "two", "status": "in_progress", "blockedBy": [1],
         "upstreamGate": "the tokens are live", "branch": "login-page",
         "startedAt": "2026-03-02T08:00:00Z",
         "description": "You can sign in on a page of your own. It says what went wrong."},
        {"id": 3, "title": "Log-out", "dir": "three", "status": "pending", "blockedBy": [2]},
        {"id": 4, "title": "Audit", "dir": "four", "status": "pending"},
        {"id": 5, "title": "Old sessions", "dir": "five", "status": "completed"},
        {"id": 6, "title": "Passkeys", "dir": "six", "status": "on_hold", "branch": 7},
        {"id": 7},
        "not a phase",
    ]});
    write(&directory.join("PHASES.json"), &phases.to_string());
    let tasks = json!({"tasks": [
        {"id": 1, "title": "Form", "type": "implementation", "model": "opus",
         "status": "completed", "blockedBy": [],
         "review": {"outcome": "issues_found", "decision": "approved"},
         "startedAt": "2026-03-02T08:00:00Z", "completedAt": "2026-03-02T08:45:00Z",
         "description": "The fields to sign in with.",
         "result": "The form is in place, with a field for the name and one for the password. \
             18 unit tests pass."},
        {"id": 2, "title": "Errors", "type": "implementation", "model": "sonnet",
         "status": "in_progress", "blockedBy": [1], "startedAt": "2026-03-02T08:45:00Z"},
        {"id": 3, "title": "Texts", "type": "decision", "status": "pending", "blockedBy": [2]},
        {"id": 4, "title": "Colours", "status": "pending"},
        {"id": 5, "title": "Animation", "status": "on_hold", "model": 5},
        {"id": 6},
        "not a task",
    ]});
    write(&directory.join("two/TASKS.json"), &tasks.to_string());
    let tasks = json!({"tasks": [{"id": 1, "title": "Sweep", "status": "pending"}]});
    write(&directory.join("five/TASKS.json"), &tasks.to_string());
    let tasks = json!({"splitStartedAt": "2026-03-02T09:00:00Z", "tasks": []});
    write(&directory.join("three/TASKS.json"), &tasks.to_string());
}

/// Breaks the tasks of the second phase and then the phases, each after it was read whole, and
/// returns the plan that is still told.
async fn break_plan(board: &Harness, directory: &Path) -> Value {
    write(&directory.join("two/TASKS.json"), "{");
    until(board, VIEW, |plan| !plan["phases"][1]["problem"].is_null()).await;
    write(&directory.join("PHASES.json"), "{");
    until(board, VIEW, |plan| !plan["problem"].is_null()).await
}

/// A board on which the session `s` names the initiative in the directory returned with it.
async fn board(write_plan: impl FnOnce(&Path)) -> (Harness, TempDir) {
    let directory = tempfile::tempdir().expect("the initiative's directory");
    write_plan(directory.path());
    let board = Harness::new();
    let session = json!({"version": 1, "seq": 1, "session": {}, "items": {}, "deliveries": {}});
    board.write_board("s", &session);
    let named = board
        .post(VIEW, &json!({"directory": directory.path()}))
        .await;
    answered(&named);
    (board, directory)
}

#[tokio::test]
async fn view_detail() {
    let (board, directory) = board(write_plan).await;
    until(&board, VIEW, |plan| plan["phases"][1]["tasks"].is_array()).await;

    let mut sample = break_plan(&board, directory.path()).await;

    replace(&mut sample, "/stamp", "stamp-1");
    replace(&mut sample, "/problem/since", "2026-03-02T10:00:20.000Z");
    replace(&mut sample, "/problem/readAt", "2026-03-02T10:00:10.000Z");
    let since = "/phases/1/problemSince";
    replace(&mut sample, since, "2026-03-02T10:00:10.000Z");
    replace(&mut sample, "/phases/1/readAt", "2026-03-02T10:00:00.000Z");
    let since = "/phases/6/problemSince";
    replace(&mut sample, since, "2026-03-02T10:00:00.000Z");
    // The clock time is that of the machine's own zone.
    let ready = "/phases/1/tasks/3/says/text";
    let text = text_at(&mut sample, ready);
    assert!(
        text.starts_with("ready since ") && text.ends_with("\u{a0}·\u{a0}its session has ended"),
        "{text}"
    );
    let text = "ready since 2026-03-02 08:00\u{a0}·\u{a0}its session has ended";
    replace(&mut sample, ready, text);
    check("view-detail.ts", "InitiativeDetail", &sample);
}

#[tokio::test]
async fn view_detail_smallest() {
    let (board, _directory) = board(|directory| {
        let phases = json!({"initiative": "sign-in", "phases": []});
        write(&directory.join("PHASES.json"), &phases.to_string());
    })
    .await;

    let mut sample = answered(&board.get(VIEW).await);

    replace(&mut sample, "/stamp", "stamp-1");
    check("view-detail-smallest.ts", "InitiativeDetail", &sample);
}
