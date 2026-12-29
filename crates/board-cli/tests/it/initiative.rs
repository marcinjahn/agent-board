//! The initiative of a session, end to end: a session names a made-up initiative directory with the
//! command, and a real board server reads the files and answers the page from them.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::common::{Board, Output, wait_until};
use serde_json::{Value, json};
use tempfile::TempDir;

/// Far longer than a changed file takes to show, so that a busy machine does not fail a test.
const SHOWN_WITHIN: Duration = Duration::from_secs(30);

/// The position of the phase that is split into tasks, the first one in progress.
const SPLIT: usize = 40;

/// A serving board whose server and commands see temporary directories only.
struct Desk {
    board: Board,
    _runtime: TempDir,
    _projects: TempDir,
}

fn desk(sessions: &[&str]) -> Desk {
    let runtime = tempfile::tempdir().expect("a runtime directory");
    let projects = tempfile::tempdir().expect("a projects directory");
    let board = Board::serving_with(&[
        ("AGENT_BOARD_RUNTIME_DIR", text_of(runtime.path())),
        ("AGENT_BOARD_PROJECTS_DIR", text_of(projects.path())),
    ]);
    for sid in sessions {
        board.session(sid, &json!({"title": sid}));
    }
    Desk {
        board,
        _runtime: runtime,
        _projects: projects,
    }
}

fn text_of(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

/// An initiative of 52 phases: 40 completed, four in progress and eight not started. The first one
/// in progress has 12 tasks, five of them completed and the last one a reviewed verification.
struct Initiative {
    /// Holds the initiative directory, and whatever a test puts outside of it.
    place: TempDir,
    phases: Vec<Value>,
    tasks: Vec<Value>,
}

impl Initiative {
    fn new() -> Self {
        let phases = (1..=52)
            .map(|id| {
                let status = match id {
                    1..=40 => "completed",
                    41..=44 => "in_progress",
                    _ => "pending",
                };
                json!({
                    "id": id,
                    "title": format!("Phase title {id}"),
                    "dir": format!("phase-{id}"),
                    "status": status,
                    "blockedBy": if id == 1 { vec![] } else { vec![id - 1] },
                })
            })
            .collect();
        let mut tasks: Vec<Value> = (1..=12)
            .map(|id| {
                json!({
                    "id": id,
                    "title": format!("Task title {id}"),
                    "type": "implementation",
                    "model": "opus",
                    "status": if id <= 5 { "completed" } else { "pending" },
                })
            })
            .collect();
        tasks[11]["type"] = json!("verification");
        tasks[11]["review"] = json!({"outcome": "issues_found", "decision": "approved"});
        let initiative = Self {
            place: tempfile::tempdir().expect("a directory for initiatives"),
            phases,
            tasks,
        };
        fs::create_dir_all(initiative.phase_directory(41)).expect("the split phase's directory");
        fs::write(initiative.phases_file(), initiative.phases_text()).expect("the phases");
        fs::write(initiative.tasks_file(), initiative.tasks_text()).expect("the tasks");
        initiative
    }

    fn directory(&self) -> PathBuf {
        self.place.path().join("walk")
    }

    fn phase_directory(&self, id: usize) -> PathBuf {
        self.directory().join(format!("phase-{id}"))
    }

    fn phases_file(&self) -> PathBuf {
        self.directory().join("PHASES.json")
    }

    fn tasks_file(&self) -> PathBuf {
        self.phase_directory(41).join("TASKS.json")
    }

    fn phases_text(&self) -> String {
        json!({"initiative": "made-up", "phases": self.phases}).to_string()
    }

    fn tasks_text(&self) -> String {
        json!({"tasks": self.tasks}).to_string()
    }
}

impl Desk {
    fn name(&self, sid: &str, initiative: &Initiative) {
        let directory = initiative.directory();
        let output = self
            .board
            .sb(&["initiative", "--session", sid, text_of(&directory)]);
        assert_eq!(output, Output::of(0, ""));
    }

    /// The summary in the board's reply to the page, `Null` when the session has none.
    fn summary(&self, sid: &str) -> Value {
        self.board.page_session(sid)["initiative"].clone()
    }

    fn plan(&self, sid: &str) -> Value {
        self.board
            .api("GET", &format!("sessions/{sid}/initiative"), None)
    }

    fn plan_status(&self, sid: &str) -> u16 {
        let path = format!("/api/sessions/{sid}/initiative");
        let (status, _) = self.board.http("GET", &path, None).expect("a reply");
        status
    }

    /// The summary once it is as `wanted`, asking for it as the page does until then.
    fn summary_once(&self, sid: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let mut summary = Value::Null;
        let shown = wait_until(SHOWN_WITHIN, || {
            summary = self.summary(sid);
            wanted(&summary)
        });
        assert!(shown, "the summary stays {summary}");
        summary
    }
}

#[test]
fn a_named_initiative_is_answered_with_its_summary_and_plan() {
    let desk = desk(&["s"]);
    let initiative = Initiative::new();

    desk.name("s", &initiative);

    let summary = desk.summary("s");
    let plan = desk.plan("s");
    assert_eq!(
        summary,
        json!({
            "slug": "made-up",
            "stamp": plan["stamp"],
            "total": 52,
            "counts": {"completed": 40, "in_progress": 4, "pending": 8},
            "groups": {"waiting": 0, "work": 4, "next": 8, "completed": 40},
            "current": {
                "id": "41", "title": "Phase title 41", "done": 5, "total": 12, "split": true,
                "changed": plan["phases"][SPLIT]["changed"],
                "says": {
                    "text": "next: Task 6 Task title 6", "mark": "open", "short": "next: Task 6",
                },
            },
            "currentCount": 4,
            "problem": null,
        })
    );
    let phases = plan["phases"].as_array().expect("the phases");
    assert_eq!(phases.len(), 52);
    for (index, phase) in phases.iter().enumerate() {
        assert_eq!(phase["id"], (index + 1).to_string());
        assert_eq!(phase["status"], initiative.phases[index]["status"]);
        assert_eq!(phase["problem"], Value::Null);
        assert_eq!(phase["tasks"].is_array(), index == SPLIT, "{phase}");
    }
    let tasks = phases[SPLIT]["tasks"].as_array().expect("the tasks");
    assert_eq!(tasks.len(), 12);
    assert_eq!(
        tasks[11],
        json!({
            "id": "12",
            "title": "Task title 12",
            "type": "verification",
            "model": "opus",
            "status": "pending",
            "blockedBy": [],
            "outcome": "issues_found",
            "decision": "approved",
            "startedAt": null,
            "completedAt": null,
            "description": null,
            "says": {"text": "ready\u{a0}·\u{a0}its session has ended", "mark": "open"},
        })
    );
}

#[test]
fn changed_planning_files_show_in_the_replies() {
    let desk = desk(&["s"]);
    let mut initiative = Initiative::new();
    desk.name("s", &initiative);

    initiative.tasks[5]["status"] = json!("completed");
    fs::write(initiative.tasks_file(), initiative.tasks_text()).expect("rewritten in place");
    desk.summary_once("s", |summary| summary["current"]["done"] == 6);
    assert_eq!(
        desk.plan("s")["phases"][SPLIT]["tasks"][5]["status"],
        "completed"
    );

    initiative.tasks[6]["status"] = json!("completed");
    let written = initiative.phase_directory(41).join("TASKS.json.new");
    fs::write(&written, initiative.tasks_text()).expect("written beside");
    fs::rename(written, initiative.tasks_file()).expect("renamed over the tasks");
    desk.summary_once("s", |summary| summary["current"]["done"] == 7);
    assert_eq!(
        desk.plan("s")["phases"][SPLIT]["tasks"][6]["status"],
        "completed"
    );

    let address = "https://github.com/made-up/walks/pull/41";
    initiative.phases[SPLIT]["status"] = json!("completed");
    initiative.phases[SPLIT]["prUrl"] = json!(address);
    fs::write(initiative.phases_file(), initiative.phases_text()).expect("the phases");
    let summary = desk.summary_once("s", |summary| summary["current"]["id"] == "42");
    assert_eq!(
        summary["counts"],
        json!({"completed": 41, "in_progress": 3, "pending": 8})
    );
    assert_eq!(summary["currentCount"], 3);
    let phase = desk.plan("s")["phases"][SPLIT].clone();
    assert_eq!(phase["status"], "completed");
    assert_eq!(phase["prUrl"], address);
}

#[test]
fn a_half_written_file_leaves_the_last_plan_with_a_problem_until_it_is_whole() {
    let desk = desk(&["s"]);
    let initiative = Initiative::new();
    desk.name("s", &initiative);
    let whole = desk.plan("s");
    let text = initiative.phases_text();

    fs::write(initiative.phases_file(), &text[..text.len() / 2]).expect("half of the phases");
    let summary = desk.summary_once("s", |summary| !summary["problem"].is_null());
    assert_eq!(
        summary["problem"]["reason"],
        "PHASES.json is not valid JSON"
    );
    assert!(summary["problem"]["since"].is_string(), "{summary}");
    assert_eq!(summary["total"], 52);
    let plan = desk.plan("s");
    assert_eq!(plan["problem"], summary["problem"]);
    assert_eq!(plan["phases"], whole["phases"]);

    fs::write(initiative.phases_file(), text).expect("the whole phases");
    desk.summary_once("s", |summary| summary["problem"].is_null());
    let mut mended = desk.plan("s");
    // The file was written again, so only when it changed, and the stamp over that, may differ.
    for told_anew in ["changed", "stamp"] {
        mended[told_anew] = whole[told_anew].clone();
    }
    assert_eq!(mended, whole);
}

#[test]
fn a_restarted_server_reads_the_plan_of_a_named_initiative() {
    let desk = desk(&["s"]);
    let initiative = Initiative::new();
    desk.name("s", &initiative);
    let summary = desk.summary("s");
    let plan = desk.plan("s");

    desk.board.stop_serving();
    desk.board.start_serving();

    assert_eq!(
        desk.summary_once("s", |summary| !summary.is_null()),
        summary
    );
    assert_eq!(desk.plan("s"), plan);
}

#[test]
fn a_session_that_takes_its_initiative_back_leaves_it_to_the_others() {
    let desk = desk(&["one", "two"]);
    let initiative = Initiative::new();
    desk.name("one", &initiative);
    desk.name("two", &initiative);
    let summary = desk.summary("two");

    let taken_back = desk.board.sb(&["initiative", "--session", "one", "--none"]);

    assert_eq!(taken_back, Output::of(0, ""));
    assert_eq!(desk.summary("one"), Value::Null);
    assert_eq!(desk.plan_status("one"), 404);
    assert_eq!(desk.summary("two"), summary);
    assert_eq!(desk.plan("two")["stamp"], summary["stamp"]);
}

#[test]
fn a_tasks_file_that_links_out_of_the_initiative_is_in_no_reply() {
    const MARKER: &str = "text-from-outside-the-initiative";
    let desk = desk(&["s"]);
    let initiative = Initiative::new();
    let outside = initiative.place.path().join("outside.json");
    let tasks = json!({"tasks": [{"id": 1, "title": MARKER, "status": MARKER}]});
    fs::write(&outside, tasks.to_string()).expect("a file outside");
    fs::create_dir(initiative.phase_directory(42)).expect("a phase's directory");
    symlink(&outside, initiative.phase_directory(42).join("TASKS.json")).expect("a symlink");

    desk.name("s", &initiative);

    let plan = desk.plan("s");
    let phase = &plan["phases"][SPLIT + 1];
    assert_eq!(phase["problem"], "TASKS.json is not a regular file");
    assert_eq!(phase["tasks"], Value::Null);
    for reply in [
        plan,
        desk.board.api("GET", "board", None),
        desk.board.api("GET", "sessions/s", None),
        desk.board.show("s"),
    ] {
        assert!(!reply.to_string().contains(MARKER), "{reply}");
    }
}

#[test]
fn sessions_that_name_no_initiative_are_answered_without_one() {
    let desk = desk(&["one", "two"]);

    let polled = desk.board.api("GET", "board", None);

    let sessions = polled["sessions"].as_array().expect("the sessions");
    assert_eq!(sessions.len(), 2);
    for reply in sessions.iter().cloned().chain([
        desk.board.api("GET", "sessions/one", None),
        desk.board.show("one"),
    ]) {
        assert_eq!(reply.get("initiative"), None, "{reply}");
    }
    assert_eq!(desk.plan_status("one"), 404);
}
