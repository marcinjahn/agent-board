use std::collections::BTreeSet;
use std::fs::{self, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use board_core::session_event::Line;
use board_core::task_activity::{ActivityPhase, ActivityTask, AtLeast, TaskSummary, TimelineEvent};
use board_core::tool_call::{
    CommandLine, EditedFile, LaunchStatus, LaunchedAgent, WorkspaceMention, WorkspaceUse,
};
use jiff::Timestamp;
use tempfile::TempDir;

use super::*;
use crate::handlers::new_board;

const SID: &str = "s";
const WORKSPACES: &str = "/w/.jj-workspaces/quokka";

/// Temporary directories, on which one holder after another is opened.
struct Desk {
    dir: TempDir,
}

impl Desk {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("a temporary directory"),
        }
    }

    fn private(&self) -> PathBuf {
        self.dir.path().join("private")
    }

    fn file(&self, sid: &str) -> PathBuf {
        self.private().join(format!("timelines/{sid}.jsonl"))
    }

    fn lines(&self) -> usize {
        let text = fs::read_to_string(self.file(SID)).expect("a file");
        text.lines().count()
    }

    fn store(&self) -> Store {
        Store::new(self.dir.path())
    }

    fn give_board(&self, sid: &str) {
        self.store().save(sid, &new_board()).expect("a board");
    }

    fn open(&self, setting: TaskActivitySetting) -> TaskActivities {
        TaskActivities::open(Some(&self.private()), setting, &self.store())
    }

    /// A holder for which session [`SID`] is new.
    fn open_for_new_session(&self) -> TaskActivities {
        let activities = self.open(TaskActivitySetting::Full);
        self.give_board(SID);
        activities
    }

    fn set_private_mode(&self, mode: u32) {
        fs::set_permissions(self.private(), Permissions::from_mode(mode)).expect("permissions");
    }
}

fn plan() -> ActivityPlan {
    let task = |id: &str| ActivityTask {
        id: id.to_owned(),
        workspace: None,
    };
    ActivityPlan {
        slug: "sample".to_owned(),
        phases: vec![ActivityPhase {
            id: "2".to_owned(),
            tasks: vec![task("5"), task("6")],
        }],
    }
}

fn workspace_of(task: &str) -> String {
    format!("{WORKSPACES}/sample-phase-2-task-{task}")
}

fn event(kind: &str, agent: &str, second: i64) -> SessionEvent {
    let at = Timestamp::from_second(1_765_782_000 + second).expect("in range");
    SessionEvent {
        agent_id: Some(agent.to_owned()),
        ..SessionEvent::new("work", kind, at)
    }
}

/// The begin of a call and its end a second later.
fn call(agent: &str, tool: &str, id: &str, second: i64) -> [SessionEvent; 2] {
    let of_the_call = |kind, second| SessionEvent {
        tool: Some(tool.to_owned()),
        call_id: Some(id.to_owned()),
        ..event(kind, agent, second)
    };
    [
        of_the_call("PreToolUse", second),
        SessionEvent {
            duration_ms: Some(700),
            ..of_the_call("PostToolUse", second + 1)
        },
    ]
}

fn mention(task: &str, how: WorkspaceUse) -> Vec<WorkspaceMention> {
    WorkspaceMention::new(&workspace_of(task), how)
        .into_iter()
        .collect()
}

/// The command with which `agent` enters the workspace of `task`.
fn enter(agent: &str, task: &str, second: i64) -> [SessionEvent; 2] {
    let [begin, end] = call(agent, "Bash", &format!("enter-{agent}"), second);
    [
        SessionEvent {
            description: Line::new("Enter the workspace"),
            command: CommandLine::new("wombat enter"),
            workspaces: mention(task, WorkspaceUse::Entered),
            ..begin
        },
        SessionEvent {
            entered: true,
            ..end
        },
    ]
}

fn edit(agent: &str, task: &str, id: &str, second: i64) -> [SessionEvent; 2] {
    let [begin, end] = call(agent, "Edit", id, second);
    [
        SessionEvent {
            file: EditedFile::in_workspace(&workspace_of(task), "src/numbat.rs"),
            workspaces: mention(task, WorkspaceUse::Edited),
            ..begin
        },
        end,
    ]
}

/// Agents `a` of task 5 and `b` of task 6, and `h` that `a` launched. Their events arrive in
/// another order than they happened in, and every call has ended.
fn events_of_three_agents() -> Vec<SessionEvent> {
    let [enter_a, entered_a] = enter("a", "5", 2);
    let [enter_b, entered_b] = enter("b", "6", 2);
    let [edit, edited] = edit("b", "6", "edit-1", 10);
    let [launch, launched] = call("a", "Agent", "launch-1", 12);
    let launch = SessionEvent {
        description: Line::new("Look for the callers"),
        ..launch
    };
    let launched = SessionEvent {
        launched: LaunchedAgent::new("h", LaunchStatus::AsyncLaunched),
        ..launched
    };
    let [read, was_read] = call("h", "Read", "read-1", 15);
    vec![
        event("SubagentStart", "b", 1),
        event("SubagentStart", "a", 0),
        enter_a,
        enter_b,
        entered_b,
        entered_a,
        launch,
        edited,
        edit,
        read,
        event("SubagentStart", "h", 14),
        launched,
        was_read,
    ]
}

fn record(activities: &TaskActivities, events: &[SessionEvent]) {
    for event in events {
        activities.record(SID, event);
    }
}

fn summary_of(activities: &TaskActivities, sid: &str, task: &str) -> TaskSummary {
    activities.summary(sid, &plan()).tasks[&TaskId::new("2", task)].clone()
}

fn timeline_of(activities: &TaskActivities, task: &str) -> Timeline {
    activities.timeline(SID, &plan(), &TaskId::new("2", task), None)
}

/// Every answer about [`SID`].
fn answers(activities: &TaskActivities) -> (Arc<PlanSummary>, [Timeline; 2]) {
    (
        activities.summary(SID, &plan()),
        ["5", "6"].map(|task| timeline_of(activities, task)),
    )
}

/// The answers of a holder that took `events` without a restart or a failure.
fn answers_after(events: &[SessionEvent]) -> (Arc<PlanSummary>, [Timeline; 2]) {
    let desk = Desk::new();
    let activities = desk.open_for_new_session();
    record(&activities, events);
    answers(&activities)
}

#[test]
fn a_restarted_server_gives_the_same_answers() {
    let desk = Desk::new();
    let first = desk.open_for_new_session();
    record(&first, &events_of_three_agents());

    let told = answers(&first);
    let (of_5, of_6) = (summary_of(&first, SID, "5"), summary_of(&first, SID, "6"));
    assert_eq!((of_5.agents.task_agents, of_5.agents.helpers), (1, 1));
    assert!(of_5.agents.at_least.is_empty(), "{of_5:?}");
    assert_eq!((of_5.calls.commands, of_5.calls.reads_and_searches), (1, 1));
    assert_eq!((of_6.calls.commands, of_6.calls.edits), (1, 1));
    assert_eq!(of_6.workspace, Some(workspace_of("6")));

    assert_eq!(answers(&desk.open(TaskActivitySetting::Full)), told);
}

#[test]
fn a_summary_follows_the_events_and_the_plan() {
    let desk = Desk::new();
    let activities = desk.open_for_new_session();
    record(&activities, &events_of_three_agents());
    assert_eq!(summary_of(&activities, SID, "6").calls.edits, 1);

    record(&activities, &edit("b", "6", "edit-2", 20));
    assert_eq!(summary_of(&activities, SID, "6").calls.edits, 2);

    let other = ActivityPlan {
        slug: "other".to_owned(),
        ..plan()
    };
    let summary = activities.summary(SID, &other);
    assert_eq!(summary.tasks[&TaskId::new("2", "6")].calls.edits, 0);
}

#[test]
fn a_line_cut_off_by_a_crash_is_skipped_and_the_next_one_stands_on_its_own() {
    let desk = Desk::new();
    let before = events_of_three_agents();
    let after = edit("b", "6", "edit-2", 20);
    record(&desk.open_for_new_session(), &before);
    OpenOptions::new()
        .append(true)
        .open(desk.file(SID))
        .and_then(|mut file| file.write_all(br#"{"v":1,"kind":"ent"#))
        .expect("half a line");

    let restarted = desk.open(TaskActivitySetting::Full);
    assert_eq!(answers(&restarted), answers_after(&before));
    record(&restarted, &after);

    let everything = [before, after.to_vec()].concat();
    assert_eq!(
        answers(&desk.open(TaskActivitySetting::Full)),
        answers_after(&everything)
    );
}

#[test]
fn a_file_with_far_more_lines_than_needed_is_written_anew() {
    const READS: u16 = 1_010;
    let desk = Desk::new();
    let activities = desk.open_for_new_session();
    record(&activities, &[event("SubagentStart", "a", 0)]);
    record(&activities, &enter("a", "5", 1));

    // The oldest of so many reads are kept as one entry, so that most lines are of no use.
    for number in 0..READS {
        let second = 10 + 2 * i64::from(number);
        record(
            &activities,
            &call("a", "Read", &format!("read-{number}"), second),
        );
    }

    assert!(desk.lines() < 100, "{} lines", desk.lines());
    let mode = fs::metadata(desk.file(SID))
        .expect("a file")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let calls = summary_of(&activities, SID, "5").calls;
    assert_eq!(calls.reads_and_searches, u64::from(READS));
    assert_eq!(
        answers(&desk.open(TaskActivitySetting::Full)),
        answers(&activities)
    );
}

#[test]
fn switched_off_it_keeps_no_file_no_path_and_no_command() {
    let desk = Desk::new();
    record(&desk.open_for_new_session(), &events_of_three_agents());
    assert!(desk.file(SID).exists());

    let activities = desk.open(TaskActivitySetting::Off);
    assert!(activities.is_off());
    assert!(!desk.file(SID).exists());
    record(&activities, &events_of_three_agents());

    assert!(!desk.file(SID).exists());
    let of_6 = summary_of(&activities, SID, "6");
    assert_eq!((of_6.agents.task_agents, of_6.calls.edits), (1, 1));
    assert_eq!(of_6.agents.at_least, BTreeSet::from([AtLeast::BegunAnew]));
    let told = format!("{:?}", answers(&activities));
    assert!(told.contains("Enter the workspace"), "{told}");
    for private in ["quokka", "wombat", "numbat"] {
        assert!(!told.contains(private), "{private} in {told}");
    }
}

#[test]
fn what_cannot_be_written_is_answered_from_memory_and_written_once_it_can_be() {
    let events = events_of_three_agents();
    let (before, rest) = events.split_at(5);
    let (meanwhile, after) = rest.split_at(4);
    let desk = Desk::new();
    let activities = desk.open_for_new_session();
    record(&activities, before);
    let written = desk.lines();

    desk.set_private_mode(0o755);
    record(&activities, meanwhile);
    assert_eq!(desk.lines(), written);
    assert_eq!(
        answers(&activities),
        answers_after(&[before, meanwhile].concat())
    );

    desk.set_private_mode(0o700);
    record(&activities, after);
    assert_eq!(answers(&activities), answers_after(&events));
    assert_eq!(
        answers(&desk.open(TaskActivitySetting::Full)),
        answers_after(&events)
    );
}

#[test]
fn without_a_private_directory_a_session_from_before_the_start_says_at_least() {
    let desk = Desk::new();
    desk.give_board(SID);
    let activities = TaskActivities::open(None, TaskActivitySetting::Full, &desk.store());

    for event in events_of_three_agents() {
        activities.record(SID, &event);
        activities.record("new", &event);
    }

    let known = summary_of(&activities, SID, "5").agents;
    assert_eq!((known.task_agents, known.helpers), (1, 1));
    assert_eq!(known.at_least, BTreeSet::from([AtLeast::BegunAnew]));
    let new = summary_of(&activities, "new", "5").agents;
    assert_eq!((new.task_agents, new.helpers), (1, 1));
    assert!(new.at_least.is_empty(), "{new:?}");
}

#[test]
fn a_start_removes_the_files_of_sessions_without_a_board() {
    let desk = Desk::new();
    let activities = desk.open_for_new_session();
    for event in events_of_three_agents() {
        activities.record(SID, &event);
        activities.record("gone", &event);
    }
    assert!(desk.file("gone").exists());

    desk.open(TaskActivitySetting::Full);

    assert!(desk.file(SID).exists());
    assert!(!desk.file("gone").exists());
}

#[test]
fn a_session_handed_over_to_another_id_keeps_what_is_known_of_its_agents() {
    let desk = Desk::new();
    let activities = desk.open_for_new_session();
    record(&activities, &events_of_three_agents());
    let known = |activities: &TaskActivities, sid: &str| {
        ["5", "6"].map(|task| format!("{:?}", summary_of(activities, sid, task)))
    };
    let before = known(&activities, SID);
    desk.give_board("t");

    activities.hand_over(SID, "t");
    activities.remove(SID);

    assert_eq!(known(&activities, "t"), before);
    assert!(!desk.file(SID).exists());
    let reopened = desk.open(TaskActivitySetting::Full);
    assert_eq!(known(&reopened, "t"), before);
}

#[test]
fn a_removed_session_is_forgotten_with_its_file() {
    let desk = Desk::new();
    record(&desk.open_for_new_session(), &events_of_three_agents());
    let activities = desk.open(TaskActivitySetting::Full);
    let has_call = |timeline: &Timeline| {
        let mut lines = timeline.lines.iter();
        lines.any(|line| matches!(line.event, TimelineEvent::Call(_)))
    };
    assert!(has_call(&timeline_of(&activities, "5")));

    activities.remove(SID);

    assert!(!desk.file(SID).exists());
    assert_eq!(timeline_of(&activities, "5"), Timeline::default());
    let of_5 = summary_of(&activities, SID, "5").agents;
    assert_eq!(of_5.total(), 0);
    assert!(
        !of_5.at_least.contains(&AtLeast::BegunAnew),
        "nothing of a new session was missed: {of_5:?}"
    );
    // A question makes no file.
    assert!(!desk.file(SID).exists());
}
