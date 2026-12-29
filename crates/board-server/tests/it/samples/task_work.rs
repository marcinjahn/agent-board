//! The answers that tell what was done for a task and a phase: the timeline, the agents and the
//! changed files.

use std::fs::{self, File};

use super::initiative::write_plan;
use super::{answered, check, live, replace};
use crate::agents_at_work::{ROOT, begin, end, event, name_initiative, starts_in};
use crate::common::Harness;
use crate::task_changes::Project;
use board_core::config::TaskActivitySetting;
use serde_json::{Value, json};
use tempfile::TempDir;

const PHASE: &str = "/api/sessions/s/initiative/phases/2";
/// The workspaces of the plan's tasks "Form", which is completed, and "Errors", in progress.
const FORM: &str = "sign-in-phase-2-task-1";
const ERRORS: &str = "sign-in-phase-2-task-2";

/// A live session at work on the sample plan.
struct Work {
    board: Harness,
    _plan: TempDir,
    _lifeline: File,
}

impl Work {
    async fn over(board: Harness) -> Self {
        let plan = tempfile::tempdir().expect("the initiative's directory");
        write_plan(plan.path());
        name_initiative(&board, plan.path()).await;
        let lifeline = live(&board, "s");
        Self {
            board,
            _plan: plan,
            _lifeline: lifeline,
        }
    }

    async fn take(&self, events: impl IntoIterator<Item = Value>) {
        for event in events {
            let reply = self.board.post("/api/sessions/s/events", &event).await;
            assert_eq!(reply.json()["result"], "taken", "{event}");
        }
    }

    async fn timeline(&self, task: u32) -> Value {
        let path = format!("{PHASE}/tasks/{task}/timeline");
        let mut sample = answered(&self.board.get(&path).await);
        fix_times(&mut sample);
        sample
    }
}

/// Puts fixed values in place of the stamp and of the times, which follow the clock of the test.
fn fix_times(sample: &mut Value) {
    replace(sample, "/stamp", "stamp-1");
    for pointer in ["/lastEventAt", "/now/since", "/waitsOn/since"] {
        if sample.pointer(pointer).is_some() {
            replace(sample, pointer, "2026-03-02T09:30:00.000Z");
        }
    }
    let lines = sample["lines"].as_array().map_or(0, Vec::len);
    for line in 0..lines {
        let at = format!("2026-03-02T09:{line:02}:00.000Z");
        replace(sample, &format!("/lines/{line}/at"), &at);
    }
}

fn edit(agent: &str, seconds: i64, call: &str, workspace: &str, path: &str) -> [Value; 2] {
    let mut begun = begin(agent, seconds, call, "Edit", "");
    let directory = format!("{ROOT}/{workspace}");
    begun["file"] = json!({"inWorkspace": {"directory": directory, "path": path}});
    [begun, end(agent, seconds, call, "Edit")]
}

fn command(agent: &str, seconds: i64, call: &str, description: &str, text: &str) -> Value {
    let mut begun = begin(agent, seconds, call, "Bash", description);
    begun["command"] = json!({"text": text});
    begun
}

/// The end of a batch with one call, which the permission rules or the user kept from running.
fn stopped(agent: &str, seconds: i64, call: &str, how: &str) -> Value {
    let mut batch = json!([{"tool": "Bash", "callId": call}]);
    batch[0][how] = true.into();
    event("PostToolBatch", agent, seconds, json!({"batch": batch}))
}

/// An agent at work on the task "Errors", with a helper that reads. Its last command still runs.
fn at_work() -> Vec<Value> {
    let failure = json!({"tool": "Bash", "callId": "lint", "durationMs": 900});
    let mut launched = end("a", 420, "launch", "Agent");
    launched["launched"] = json!({"agentId": "b", "status": "async_launched"});
    let mut events = Vec::from(starts_in("a", ERRORS, 500));
    events.extend(edit("a", 480, "edit-1", ERRORS, "src/errors.ts"));
    events.extend(edit("a", 470, "edit-2", ERRORS, "src/errors.ts"));
    events.extend([
        command("a", 460, "lint", "Check the types", "npm run check"),
        event("PostToolUseFailure", "a", 459, failure),
        begin("a", 421, "launch", "Agent", "Find the texts of the errors"),
        launched,
        event("SubagentStart", "b", 419, json!({})),
        begin("b", 410, "read-1", "Read", ""),
        end("b", 409, "read-1", "Read"),
        begin("b", 408, "read-2", "Grep", ""),
        end("b", 407, "read-2", "Grep"),
        event("SubagentStop", "b", 400, json!({})),
        command("a", 395, "publish", "Publish the page", "npm publish"),
        stopped("a", 394, "publish", "denied"),
        command("a", 393, "clean", "Remove the build", "rm -r dist"),
        stopped("a", 392, "clean", "refused"),
    ]);
    events.extend(edit("a", 391, "edit-3", ERRORS, "tests/errors.test.ts"));
    events.push(command("a", 390, "test", "Run the unit tests", "npm test"));
    events
}

/// An agent that did the task "Form" and reported.
fn finished() -> Vec<Value> {
    let mut events = Vec::from(starts_in("c", FORM, 900));
    events.extend(edit("c", 880, "form-1", FORM, "src/form.ts"));
    events.extend([
        command("c", 870, "form-2", "Run the unit tests", "npm test"),
        end("c", 860, "form-2", "Bash"),
        event("SubagentStop", "c", 850, json!({})),
    ]);
    events
}

#[tokio::test]
async fn task_timelines() {
    let work = Work::over(Harness::new()).await;
    work.take(finished()).await;
    work.take(at_work()).await;

    let sample = work.timeline(2).await;
    check("task-timeline.ts", "TaskTimeline", &sample);
    let sample = work.timeline(1).await;
    check("task-timeline-finished.ts", "TaskTimeline", &sample);
    let sample = work.timeline(4).await;
    check("task-timeline-untied.ts", "TaskTimeline", &sample);
    let mut sample = answered(&work.board.get(&format!("{PHASE}/agents")).await);
    replace(&mut sample, "/stamp", "stamp-1");
    check("phase-agents.ts", "PhaseAgents", &sample);

    let asked = json!({"tool": "Bash", "description": "Install the packages"});
    work.take([event("PermissionRequest", "a", 5, asked)]).await;
    let sample = work.timeline(2).await;
    check("task-timeline-waiting.ts", "TaskTimeline", &sample);
}

#[tokio::test]
async fn task_timeline_with_the_setting_off() {
    let board = Harness::with_config(|config| config.task_activity = TaskActivitySetting::Off);
    let work = Work::over(board).await;
    work.take(at_work()).await;

    let sample = work.timeline(2).await;

    check("task-timeline-off.ts", "TaskTimeline", &sample);
}

#[tokio::test]
async fn changes() {
    let project = Project::new();
    project.write("workspace/logo.bin", "\0made up\0");
    project.write("workspace/src/b.rs", "");
    fs::remove_file(project.path("workspace/Cargo.lock")).expect("removed");
    let project = project.named().await;

    let sample = project.told("phases/1/tasks/2/changes").await;
    check("task-changes.ts", "TaskChangesAnswer", &sample);

    let mut sample = project.told("phases/1/changes").await;
    let commit =
        "https://github.com/example/project/commit/0123456789abcdef0123456789abcdef01234567";
    replace(&mut sample, "/changes/tasks/0/url", commit);
    let compared = "https://github.com/example/project/compare/0123456789abcdef...89abcdef01234567";
    replace(&mut sample, "/changes/compareUrl", compared);
    check("phase-changes.ts", "PhaseChangesAnswer", &sample);

    let sample = project.told("phases/2/changes").await;
    check(
        "phase-changes-unavailable.ts",
        "PhaseChangesAnswer",
        &sample,
    );
}
