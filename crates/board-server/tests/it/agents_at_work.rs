//! What a plan says of the agents at work on it, and the routes that tell of a task's and a phase's
//! agents.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::path::Path;

use crate::common::{Harness, Reply};
use axum::http::StatusCode;
use board_core::config::TaskActivitySetting;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tempfile::TempDir;

const SID: &str = "s";
const NAME: &str = "work";
pub(super) const ROOT: &str = "/w/.jj-workspaces/repo";
const PERMISSION: &str = "waits for you: a permission in the terminal";

/// A live session that carries out an initiative with two phases and three tasks in progress.
struct Work {
    board: Harness,
    initiatives: TempDir,
    _lifeline: File,
}

fn write_json(path: &Path, content: &Value) {
    fs::write(path, content.to_string()).expect("a planning file");
}

fn write_initiative(directory: &Path) {
    write_json(
        &directory.join("PHASES.json"),
        &json!({"initiative": "made-up", "phases": [
            {"id": 1, "title": "First", "dir": "one", "status": "in_progress"},
            {"id": 2, "title": "Second", "dir": "two", "status": "in_progress"},
        ]}),
    );
    for (phase, tasks) in [
        (
            "one",
            json!([{"id": 1, "title": "Documents", "status": "in_progress"}]),
        ),
        (
            "two",
            json!([
                {"id": 1, "title": "Search", "status": "in_progress"},
                {"id": 2, "title": "Filters", "status": "in_progress",
                 "workspace": format!("{ROOT}/quokka")},
            ]),
        ),
    ] {
        fs::create_dir(directory.join(phase)).expect("the phase's directory");
        let file = directory.join(phase).join("TASKS.json");
        write_json(&file, &json!({"tasks": tasks}));
    }
}

/// The time this many seconds ago. Those of the tests lie half a minute from a full minute.
fn ago(seconds: i64) -> String {
    (Timestamp::now() - SignedDuration::from_secs(seconds)).to_string()
}

pub(super) fn event(kind: &str, agent: &str, seconds: i64, mut more: Value) -> Value {
    more["name"] = NAME.into();
    more["event"] = kind.into();
    more["at"] = ago(seconds).into();
    more["agentId"] = agent.into();
    more
}

pub(super) fn begin(agent: &str, seconds: i64, call: &str, tool: &str, description: &str) -> Value {
    let more = json!({"tool": tool, "callId": call, "description": description});
    event("PreToolUse", agent, seconds, more)
}

pub(super) fn end(agent: &str, seconds: i64, call: &str, tool: &str) -> Value {
    let more = json!({"tool": tool, "callId": call, "durationMs": 40});
    event("PostToolUse", agent, seconds, more)
}

/// The start of `agent` and its entering of the workspace with this directory name.
pub(super) fn starts_in(agent: &str, workspace: &str, seconds: i64) -> [Value; 3] {
    let call = format!("enter-{agent}");
    let directory = format!("{ROOT}/{workspace}");
    let more = json!({
        "tool": "Bash",
        "callId": call,
        "workspaces": [{"directory": directory, "how": "entered"}],
    });
    let mut ended = end(agent, seconds, &call, "Bash");
    ended["entered"] = true.into();
    [
        event("SubagentStart", agent, seconds, json!({})),
        event("PreToolUse", agent, seconds, more),
        ended,
    ]
}

/// Three agents, one for each task, whose events arrive in no order of their times: `a` runs a
/// command, `b` has edited a file and `c` has reported.
fn three_agents() -> Vec<Value> {
    let mut command = begin("a", 390, "run", "Bash", "Run the page's unit tests");
    command["command"] = json!({"text": "axolotl --all"});
    let mut edit = begin("b", 100, "edit", "Edit", "Change the index");
    let directory = format!("{ROOT}/made-up-phase-2-task-1");
    edit["file"] = json!({"inWorkspace": {"directory": directory, "path": "src/numbat.rs"}});
    let [a_start, a_enters, a_entered] = starts_in("a", "made-up-phase-1-task-1", 500);
    let [b_start, b_enters, b_entered] = starts_in("b", "made-up-phase-2-task-1", 500);
    let [c_start, c_enters, c_entered] = starts_in("c", "quokka", 500);
    vec![
        c_start,
        a_start,
        b_start,
        b_enters,
        a_enters,
        b_entered,
        c_enters,
        edit,
        a_entered,
        end("b", 99, "edit", "Edit"),
        c_entered,
        event("SubagentStop", "c", 210, json!({})),
        command,
    ]
}

fn says(text: &str, mark: &str) -> Value {
    json!({"text": text, "mark": mark})
}

/// What a task says of a call or a report that has lasted since the event `began`.
fn says_lasting(short: &str, minutes: &str, began: &Value) -> Value {
    let at = began["at"].as_str().expect("a time");
    let at: Timestamp = at.parse().expect("a time");
    let since = Timestamp::from_second(at.as_second()).expect("a time");
    json!({
        "text": format!("{short} · {minutes}"),
        "mark": "running",
        "short": short,
        "since": since.to_string(),
    })
}

fn told_by<'a>(events: &'a [Value], agent: &str, kind: &str) -> &'a Value {
    let mut told = events.iter().rev();
    told.find(|event| event["agentId"] == agent && event["event"] == kind)
        .expect("an event of the agent")
}

fn phase_says(text: &str, mark: &str, short: &str) -> Value {
    json!({"text": text, "mark": mark, "short": short})
}

fn timeline_route(phase: u32, task: u32) -> String {
    format!("/api/sessions/{SID}/initiative/phases/{phase}/tasks/{task}/timeline")
}

fn agents_route(phase: u32) -> String {
    format!("/api/sessions/{SID}/initiative/phases/{phase}/agents")
}

/// The reply, which tells no directory of a workspace.
fn told_json(reply: &Reply) -> Value {
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    for private in [ROOT, "quokka"] {
        assert!(!reply.text().contains(private), "{}", reply.text());
    }
    reply.json()
}

/// Names the initiative in `initiatives` on a board that has a link for the hooks' events.
pub(super) async fn name_initiative(board: &Harness, initiatives: &Path) {
    board.write_board(
        SID,
        &json!({
            "version": 1,
            "seq": 1,
            "session": {"title": "Work"},
            "items": {},
            "deliveries": {},
            "link": {
                "name": NAME,
                "programPid": std::process::id(),
                "location": "cage",
                "cwd": "/work",
            },
        }),
    );
    let directory = initiatives.to_str().expect("a UTF-8 path");
    let path = format!("/api/sessions/{SID}/initiative");
    let reply = board.post(&path, &json!({"directory": directory})).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
}

impl Work {
    async fn new() -> Self {
        Self::over(Harness::new()).await
    }

    async fn over(board: Harness) -> Self {
        let initiatives = tempfile::tempdir().expect("a directory for initiatives");
        write_initiative(initiatives.path());
        name_initiative(&board, initiatives.path()).await;
        let lifelines = board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("the lifelines directory");
        let lifeline = File::create(lifelines.join(SID)).expect("a lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        Self {
            board,
            initiatives,
            _lifeline: lifeline,
        }
    }

    /// Another server on the same directories.
    fn restarted(mut self, setting: TaskActivitySetting) -> (Self, Harness) {
        let next = Harness::with_config(|config| {
            config.state_dir = self.board.dir.path().into();
            config.push.private_directory = Some(self.board.path("private"));
            config.task_activity = setting;
        });
        let first = std::mem::replace(&mut self.board, next);
        // Dropping the first one would remove the directory of the state.
        (self, first)
    }

    async fn take(&self, events: &[Value]) {
        let path = format!("/api/sessions/{SID}/events");
        for event in events {
            let reply = self.board.post(&path, event).await;
            assert_eq!(reply.json()["result"], "taken", "{event}");
        }
    }

    async fn get(&self, path: &str) -> Value {
        told_json(&self.board.get(path).await)
    }

    /// The plan, with which the summary in the board's list agrees.
    async fn plan(&self) -> Value {
        let plan = self.get(&format!("/api/sessions/{SID}/initiative")).await;
        let polled = self.get("/api/board").await;
        let summary = &polled["sessions"][0]["initiative"];
        assert_eq!(summary["stamp"], plan["stamp"]);
        assert_eq!(summary["current"]["says"], plan["phases"][0]["says"]);
        let path = self.initiatives.path().to_str().expect("a UTF-8 path");
        assert!(!plan.to_string().contains(path), "{plan}");
        plan
    }
}

#[tokio::test]
async fn tasks_at_work_at_once_say_each_what_their_agent_does() {
    let work = Work::new().await;
    let before = work.plan().await;
    let events = three_agents();

    work.take(&events).await;

    let plan = work.plan().await;
    let phases = &plan["phases"];
    let command = told_by(&events, "a", "PreToolUse");
    assert_eq!(
        phases[0]["tasks"][0]["says"],
        says_lasting("Run the page's unit tests", "6\u{a0}min", command)
    );
    assert_eq!(
        phases[0]["says"],
        phase_says(
            "working: Documents · Run the page's unit tests · 6\u{a0}min",
            "running",
            ""
        )
    );
    assert_eq!(
        phases[1]["tasks"][0]["says"],
        says("edited a file", "running")
    );
    let report = told_by(&events, "c", "SubagentStop");
    assert_eq!(
        phases[1]["tasks"][1]["says"],
        says_lasting(
            "its agent has reported, not recorded yet",
            "3\u{a0}min",
            report
        )
    );
    assert_eq!(
        phases[1]["says"],
        phase_says("working: 2 tasks", "running", "")
    );
    assert_ne!(plan["stamp"], before["stamp"]);
    let text = plan.to_string();
    for private in ["axolotl", "numbat", "lastEventAt", "atLeast"] {
        assert!(!text.contains(private), "{private} in {text}");
    }

    let dialog = event("PermissionRequest", "b", 1, json!({"tool": "Bash"}));
    work.take(&[dialog]).await;

    let waiting = work.plan().await;
    assert_eq!(
        waiting["phases"][1]["says"],
        phase_says(PERMISSION, "waiting", "waits for you: a permission")
    );
    assert_eq!(
        waiting["phases"][1]["tasks"][0]["says"],
        says(PERMISSION, "waiting")
    );
    let timeline = work.get(&timeline_route(2, 1)).await;
    assert_eq!(timeline["waitsOn"]["kind"], "permission");
}

#[tokio::test]
async fn the_timeline_of_a_task_tells_its_agents_calls() {
    let work = Work::new().await;
    work.take(&three_agents()).await;

    let timeline = work.get(&timeline_route(1, 1)).await;

    assert_eq!(timeline["reports"], true);
    assert_eq!(timeline["setting"], "full");
    assert_eq!(timeline["tied"], true);
    assert_eq!(
        timeline["now"]["text"],
        "Run the page's unit tests · 6\u{a0}min"
    );
    assert!(timeline["now"]["since"].is_string(), "{timeline}");
    assert_eq!(timeline["now"].get("short"), None);
    assert!(timeline["lastEventAt"].is_string(), "{timeline}");
    assert_eq!(timeline["waitsOn"], Value::Null);
    assert_eq!(timeline["calls"]["commands"], 2);
    assert_eq!(timeline["calls"]["failedCommands"], 0);
    assert_eq!(timeline["launches"], 1);
    assert_eq!(
        timeline["agents"],
        json!({"taskAgents": 1, "helpers": 0, "sum": 1, "atLeast": []})
    );
    let last = timeline["lines"].as_array().expect("lines").last();
    let last = last.expect("a line");
    assert_eq!(last["kind"], "command");
    assert_eq!(last["text"], "Run the page's unit tests");
    assert_eq!(last["marks"], json!(["running"]));
    assert_eq!(last["command"]["text"], "axolotl --all");
    assert_eq!(timeline["callsNotKept"], 0);
    assert_eq!(timeline["earlier"], Value::Null);
    assert_eq!(
        work.get(&timeline_route(1, 1)).await["stamp"],
        timeline["stamp"]
    );

    let edited = work.get(&timeline_route(2, 1)).await;
    let line = edited["lines"].as_array().expect("lines").last();
    assert_eq!(line.expect("a line")["file"], "src/numbat.rs");
    let reported = work.get(&timeline_route(2, 2)).await;
    assert_eq!(reported["waitsOn"]["kind"], "record");

    work.take(&[end("a", 1, "run", "Bash")]).await;
    let ended = work.get(&timeline_route(1, 1)).await;
    assert_ne!(ended["stamp"], timeline["stamp"]);
}

#[tokio::test]
async fn a_long_description_is_whole_on_the_rows_and_in_the_timeline() {
    let work = Work::new().await;
    let whole = "ż".repeat(200);
    let shown = format!("{whole} · 6\u{a0}min");
    let mut events = starts_in("a", "made-up-phase-1-task-1", 500).to_vec();
    events.push(begin("a", 390, "run", "Bash", &whole));
    work.take(&events).await;

    let plan = work.plan().await;
    let timeline = work.get(&timeline_route(1, 1)).await;

    let command = told_by(&events, "a", "PreToolUse");
    assert_eq!(
        plan["phases"][0]["tasks"][0]["says"],
        says_lasting(&whole, "6\u{a0}min", command)
    );
    assert_eq!(
        plan["phases"][0]["says"],
        phase_says(&format!("working: Documents · {shown}"), "running", "")
    );
    assert_eq!(timeline["now"]["text"], shown.as_str());
    let last = timeline["lines"].as_array().expect("lines").last();
    assert_eq!(last.expect("a line")["text"], whole.as_str());

    let more = json!({"tool": "Bash", "description": whole});
    work.take(&[event("PermissionRequest", "a", 1, more)]).await;

    let waiting = work.get(&timeline_route(1, 1)).await;
    assert_eq!(waiting["waitsOn"]["description"], whole.as_str());
}

#[tokio::test]
async fn the_agents_of_a_phase_are_counted() {
    let work = Work::new().await;
    work.take(&three_agents()).await;

    let mut counted = work.get(&agents_route(2)).await;

    let stamp = counted.as_object_mut().expect("an object").remove("stamp");
    assert_eq!(
        counted,
        json!({
            "coordinatingAgents": 0,
            "agentsOfTasks": 2,
            "helpers": 0,
            "sum": 2,
            "atLeast": [],
        })
    );
    work.take(&starts_in("d", "made-up-phase-2", 5)).await;
    let coordinated = work.get(&agents_route(2)).await;
    assert_eq!(coordinated["coordinatingAgents"], 1);
    assert_eq!(coordinated["sum"], 3);
    assert_ne!(Some(&coordinated["stamp"]), stamp.as_ref());
}

#[tokio::test]
async fn with_task_activity_off_rows_still_tell_and_lines_hold_no_command_or_file() {
    let off = Harness::with_config(|config| config.task_activity = TaskActivitySetting::Off);
    let work = Work::over(off).await;
    let events = three_agents();
    work.take(&events).await;

    let plan = work.plan().await;
    let command = told_by(&events, "a", "PreToolUse");
    assert_eq!(
        plan["phases"][0]["tasks"][0]["says"],
        says_lasting("Run the page's unit tests", "6\u{a0}min", command)
    );
    for (phase, private) in [(1, "axolotl"), (2, "numbat")] {
        let timeline = work.get(&timeline_route(phase, 1)).await;
        assert_eq!(timeline["setting"], "off");
        assert_eq!(timeline["tied"], true);
        assert!(!timeline.to_string().contains(private), "{timeline}");
    }
    assert_eq!(work.get(&agents_route(2)).await["sum"], 2);
}

#[tokio::test]
async fn a_restarted_server_tells_of_the_agents_and_not_that_an_open_call_runs() {
    let work = Work::new().await;
    work.take(&three_agents()).await;

    let (work, _first) = work.restarted(TaskActivitySetting::Full);

    let plan = work.plan().await;
    assert_eq!(
        plan["phases"][1]["tasks"][0]["says"],
        says("edited a file", "running")
    );
    let timeline = work.get(&timeline_route(1, 1)).await;
    let last = timeline["lines"].as_array().expect("lines").last();
    assert_eq!(last.expect("a line")["marks"], json!(["unknown"]));
    assert_eq!(work.get(&agents_route(2)).await["sum"], 2);
}

#[tokio::test]
async fn a_phase_says_that_nothing_works_on_it_ten_minutes_after_its_session_stopped() {
    let work = Work::new().await;
    let turn = |kind: &str, seconds: i64| json!({"name": NAME, "event": kind, "at": ago(seconds)});
    let short = "its session is idle";
    let idle = phase_says("its session is idle · Documents", "other", short);

    work.take(&starts_in("a", "made-up-phase-1-task-1", 1530))
        .await;
    work.take(&[turn("Stop", 690)]).await;
    let plan = work.plan().await;
    let sentence = &plan["phases"][0]["says"];
    let text = sentence["text"].as_str().expect("a text");
    assert!(
        text.starts_with("nothing has worked on this since "),
        "{text}"
    );
    assert!(text.ends_with(" · Task 1 Documents"), "{text}");
    assert_eq!(sentence["mark"], "warn");
    assert_eq!(
        plan["phases"][1]["says"],
        phase_says("its session is idle · Search and 1 more", "other", short)
    );

    work.take(&[turn("UserPromptSubmit", 600)]).await;
    assert_eq!(
        work.plan().await["phases"][0]["says"],
        phase_says(
            "nothing heard for 25\u{a0}min · Documents",
            "other",
            "nothing heard for 25\u{a0}min"
        )
    );

    work.take(&[turn("Stop", 510)]).await;
    assert_eq!(work.plan().await["phases"][0]["says"], idle);
}

#[tokio::test]
async fn with_task_activity_off_no_phase_says_that_nothing_works_on_it() {
    let off = Harness::with_config(|config| config.task_activity = TaskActivitySetting::Off);
    let work = Work::over(off).await;
    work.take(&starts_in("a", "made-up-phase-1-task-1", 1530))
        .await;
    work.take(&[json!({"name": NAME, "event": "Stop", "at": ago(690)})])
        .await;

    assert_eq!(
        work.plan().await["phases"][0]["says"],
        phase_says(
            "its session is idle · Documents",
            "other",
            "its session is idle"
        )
    );
}

#[tokio::test]
async fn a_session_that_reports_nothing_has_the_plain_sentences() {
    let work = Work::new().await;

    let plan = work.plan().await;
    let timeline = work.get(&timeline_route(1, 1)).await;

    assert_eq!(
        plan["phases"][0]["says"],
        phase_says("working: Documents", "running", "")
    );
    assert_eq!(timeline["reports"], false);
    assert_eq!(timeline["tied"], false);
    assert_eq!(timeline["now"], says("in progress", "running"));
    assert_eq!(timeline["lines"], json!([]));
    assert_eq!(timeline.get("lastEventAt"), None);
    assert_eq!(work.get(&agents_route(1)).await["sum"], 0);
}

#[tokio::test]
async fn events_that_name_no_agent_tie_nothing() {
    let work = Work::new().await;
    let named = |kind: &str, seconds: i64| json!({"name": NAME, "event": kind, "at": ago(seconds)});
    let mut call = named("PreToolUse", 390);
    call["tool"] = "Bash".into();
    call["description"] = "Run the tests".into();

    work.take(&[named("UserPromptSubmit", 400), call]).await;

    let plan = work.plan().await;
    assert_eq!(
        plan["phases"][0]["tasks"][0]["says"],
        says("in progress", "running")
    );
    assert_eq!(
        plan["phases"][1]["says"],
        phase_says("working: Search and 1 more", "running", "")
    );
    let timeline = work.get(&timeline_route(1, 1)).await;
    assert_eq!(timeline["reports"], true);
    assert_eq!(timeline["tied"], false);
}

#[tokio::test]
async fn a_long_timeline_is_told_in_parts() {
    let work = Work::new().await;
    let mut events: Vec<Value> = starts_in("a", "made-up-phase-1-task-1", 1_000).into();
    events.extend((0..501).map(|step| {
        let description = format!("Step {step}");
        let call = format!("call-{step}");
        begin("a", 900 - step, &call, "Bash", &description)
    }));
    work.take(&events).await;

    let latest = work.get(&timeline_route(1, 1)).await;
    let cursor = latest["earlier"].as_str().expect("a cursor");
    let path = format!("{}?before={cursor}", timeline_route(1, 1));
    let earlier = work.get(&path).await;

    let lines = latest["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), 500);
    assert_eq!(lines[0]["text"], "Step 1");
    assert_eq!(lines[499]["text"], "Step 500");
    let lines = earlier["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["text"], "Step 0");
    assert_eq!(earlier["earlier"], Value::Null);
}

#[tokio::test]
async fn what_cannot_be_told_is_refused() {
    let work = Work::new().await;
    let bad_cursor = format!("{}?before=nonsense", timeline_route(1, 1));

    let reply = work.board.get(&bad_cursor).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.text());
    for path in [
        timeline_route(9, 1),
        timeline_route(1, 9),
        agents_route(9),
        "/api/sessions/unknown/initiative/phases/1/agents".to_owned(),
        "/api/sessions/unknown/initiative/phases/1/tasks/1/timeline".to_owned(),
    ] {
        let reply = work.board.get(&path).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
    }
    let taken_back = json!({"directory": null});
    let initiative = format!("/api/sessions/{SID}/initiative");
    work.board.post(&initiative, &taken_back).await;
    for path in [timeline_route(1, 1), agents_route(1)] {
        let reply = work.board.get(&path).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
    }
}
