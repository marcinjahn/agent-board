use jiff::SignedDuration;

use super::*;
use crate::session_event::{BatchCall, Line};
use crate::tool_call::{
    CommandLine, EditedFile, LaunchStatus, LaunchedAgent, WorkspaceMention, WorkspaceUse,
};

const ROOT: &str = "/w/.jj-workspaces/repo";

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_765_782_000 + second).expect("in range")
}

fn plan() -> ActivityPlan {
    let phase = |id: &str, tasks: &[&str]| ActivityPhase {
        id: id.to_owned(),
        tasks: tasks
            .iter()
            .map(|id| ActivityTask {
                id: (*id).to_owned(),
                workspace: None,
            })
            .collect(),
    };
    ActivityPlan {
        slug: "sample".to_owned(),
        phases: vec![phase("2", &["1", "5", "6"]), phase("20", &["1"])],
    }
}

fn task(id: &str) -> TaskId {
    TaskId::new("2", id)
}

fn event(kind: &str, agent: &str, second: i64) -> SessionEvent {
    SessionEvent {
        agent_id: (!agent.is_empty()).then(|| agent.to_owned()),
        ..SessionEvent::new("work", kind, at(second))
    }
}

fn begin(agent: &str, tool: &str, call: &str, second: i64) -> SessionEvent {
    SessionEvent {
        tool: Some(tool.to_owned()),
        call_id: Some(call.to_owned()),
        ..event("PreToolUse", agent, second)
    }
}

fn end(agent: &str, tool: &str, call: &str, second: i64) -> SessionEvent {
    SessionEvent {
        event: "PostToolUse".to_owned(),
        duration_ms: Some(700),
        ..begin(agent, tool, call, second)
    }
}

fn failure(agent: &str, tool: &str, call: &str, second: i64) -> SessionEvent {
    SessionEvent {
        event: "PostToolUseFailure".to_owned(),
        ..end(agent, tool, call, second)
    }
}

fn mention(directory: &str, how: WorkspaceUse) -> Vec<WorkspaceMention> {
    WorkspaceMention::new(directory, how).into_iter().collect()
}

fn command(agent: &str, call: &str, text: &str, second: i64) -> SessionEvent {
    SessionEvent {
        description: Line::new(&format!("Run {text}")),
        command: CommandLine::new(text),
        ..begin(agent, "Bash", call, second)
    }
}

fn enter(agent: &str, directory: &str, second: i64) -> [SessionEvent; 2] {
    let call = format!("enter-{agent}-{second}");
    [
        SessionEvent {
            workspaces: mention(directory, WorkspaceUse::Entered),
            ..command(agent, &call, "enter", second)
        },
        SessionEvent {
            entered: true,
            ..end(agent, "Bash", &call, second)
        },
    ]
}

fn edit(agent: &str, call: &str, directory: &str, path: &str, second: i64) -> SessionEvent {
    SessionEvent {
        workspaces: mention(directory, WorkspaceUse::Edited),
        file: EditedFile::in_workspace(directory, path),
        ..begin(agent, "Edit", call, second)
    }
}

fn launch(by: &str, call: &str, second: i64) -> SessionEvent {
    SessionEvent {
        description: Line::new(&format!("Launch {call}")),
        ..begin(by, "Agent", call, second)
    }
}

fn launched(by: &str, call: &str, agent: &str, status: LaunchStatus, second: i64) -> SessionEvent {
    SessionEvent {
        launched: LaunchedAgent::new(agent, status),
        ..end(by, "Agent", call, second)
    }
}

fn batch(agent: &str, calls: Vec<BatchCall>, second: i64) -> SessionEvent {
    SessionEvent {
        batch: calls,
        ..event("PostToolBatch", agent, second)
    }
}

fn batch_call(tool: &str, call: &str) -> BatchCall {
    BatchCall::new(tool, Some(call), false).expect("a call")
}

fn of(name: &str) -> String {
    format!("{ROOT}/{name}")
}

fn activity(events: impl IntoIterator<Item = SessionEvent>) -> TaskActivity {
    let mut activity = TaskActivity::default();
    for event in events {
        activity.record(&event, FilesAndCommands::Keep);
    }
    activity
}

/// An agent with its start that entered the workspace `name`.
fn agent_in(agent: &str, name: &str, second: i64) -> Vec<SessionEvent> {
    let mut events = vec![event("SubagentStart", agent, second)];
    events.extend(enter(agent, &of(name), second + 1));
    events
}

fn read_back(lines: &[String]) -> TaskActivity {
    TaskActivity::from_lines(lines.iter().map(String::as_str))
}

type Seen = (
    Vec<Option<Tie>>,
    Vec<(TaskAgents, CallCounts, Timeline)>,
    PhaseAgents,
);

/// What is known of all tasks of the plan, at a moment where calls that run do not matter.
fn seen(activity: &TaskActivity) -> Seen {
    let plan = plan();
    let planned = activity.with_plan(&plan);
    let mut agents: Vec<&String> = activity.agents.keys().collect();
    agents.sort();
    (
        agents.iter().map(|id| planned.tie(id).cloned()).collect(),
        ["1", "5", "6"]
            .map(|id| {
                let id = task(id);
                (
                    planned.task_agents(&id),
                    planned.calls(&id),
                    planned.timeline(&id, None),
                )
            })
            .into(),
        planned.phase_agents("2"),
    )
}

/// Checks that both ways to write the activity read back as the same.
fn assert_reads_back(events: &[SessionEvent]) {
    let mut whole = TaskActivity::default();
    let mut lines = Vec::new();
    for event in events {
        whole.record(event, FilesAndCommands::Keep);
        lines.extend(whole.new_lines());
    }
    assert_eq!(whole.new_lines(), [""; 0]);
    assert_eq!(seen(&read_back(&lines)), seen(&whole), "line by line");
    let lines = whole.all_lines();
    assert_eq!(whole.new_lines(), [""; 0]);
    assert_eq!(seen(&read_back(&lines)), seen(&whole), "all at once");
}

fn tie_of(activity: &TaskActivity, agent: &str) -> Option<Tie> {
    activity.with_plan(&plan()).tie(agent).cloned()
}

fn tie_after(events: Vec<SessionEvent>) -> Option<Tie> {
    assert_reads_back(&events);
    tie_of(&activity(events), "a")
}

fn doing(activity: &TaskActivity, second: i64) -> Doing {
    activity.with_plan(&plan()).doing(&task("5"), at(second))
}

fn timeline(activity: &TaskActivity) -> Vec<TimelineEvent> {
    let timeline = activity.with_plan(&plan()).timeline(&task("5"), None);
    timeline.lines.into_iter().map(|line| line.event).collect()
}

fn only_call(activity: &TaskActivity, tool: &str) -> ShownCall {
    let mut calls: Vec<ShownCall> = timeline(activity)
        .into_iter()
        .filter_map(|event| match event {
            TimelineEvent::Call(call) if call.tool.as_deref() == Some(tool) => Some(call),
            _ => None,
        })
        .filter(|call| call.description != Line::new("Run enter"))
        .collect();
    assert_eq!(calls.len(), 1, "{calls:?}");
    calls.remove(0)
}

#[test]
fn an_agent_is_tied_by_the_whole_name_of_the_workspace_it_entered() {
    for (name, tie) in [
        ("sample-phase-2-task-5", Some(Tie::Task(task("5")))),
        ("sample-phase-2-fix-5", Some(Tie::Task(task("5")))),
        ("sample-phase-2-review-6", Some(Tie::Task(task("6")))),
        ("sample-phase-2", Some(Tie::Phase("2".to_owned()))),
        ("sample-phase-20", Some(Tie::Phase("20".to_owned()))),
        (
            "sample-phase-20-task-1",
            Some(Tie::Task(TaskId::new("20", "1"))),
        ),
        ("sample-phase-2-task-50", None),
        ("sample-phase-2-task-7", None),
        ("sample-phase-2-other-5", None),
        ("other-phase-2-task-5", None),
    ] {
        assert_eq!(tie_after(agent_in("a", name, 0)), tie, "{name}");
    }
}

#[test]
fn a_worktree_counts_by_its_directory_name() {
    let [entering, entered] = enter("a", "/code/repo/.worktrees/sample-phase-2-task-5", 0);

    assert_eq!(
        tie_after(vec![entering, entered]),
        Some(Tie::Task(task("5")))
    );
}

#[test]
fn agents_of_two_tasks_at_once_are_each_tied_to_their_own() {
    let mut events = Vec::new();
    for (first, second) in agent_in("a", "sample-phase-2-task-5", 0)
        .into_iter()
        .zip(agent_in("b", "sample-phase-2-task-6", 0))
    {
        events.extend([first, second]);
    }
    assert_reads_back(&events);
    let activity = activity(events);

    assert_eq!(tie_of(&activity, "a"), Some(Tie::Task(task("5"))));
    assert_eq!(tie_of(&activity, "b"), Some(Tie::Task(task("6"))));
}

#[test]
fn an_agent_in_the_workspaces_of_two_tasks_is_tied_to_none() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend(enter("a", &of("sample-phase-2-task-6"), 5));

    assert_eq!(tie_after(events), None);
}

#[test]
fn an_agent_in_the_workspace_of_the_phase_and_of_a_task_coordinates_the_phase() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend(enter("a", &of("sample-phase-2"), 5));

    assert_eq!(tie_after(events), Some(Tie::Phase("2".to_owned())));
}

#[test]
fn a_workspace_that_is_only_named_ties_nothing() {
    let mut events = agent_in("a", "sample-phase-2-review-6", 0);
    events.extend([
        SessionEvent {
            workspaces: mention(&of("sample-phase-2-task-5"), WorkspaceUse::Named),
            ..begin("a", "Read", "r1", 5)
        },
        end("a", "Read", "r1", 6),
    ]);

    assert_eq!(tie_after(events), Some(Tie::Task(task("6"))));
}

#[test]
fn an_enter_without_its_mark_ties_nothing() {
    let [entering, entered] = enter("a", &of("sample-phase-2-task-5"), 0);
    let unmarked = SessionEvent {
        entered: false,
        ..entered
    };

    assert_eq!(tie_after(vec![entering.clone()]), None);
    assert_eq!(tie_after(vec![entering, unmarked]), None);
}

#[test]
fn an_edit_ties_only_when_it_ended_and_did_not_go_wrong() {
    let edit = edit("a", "e1", &of("sample-phase-2-task-5"), "src/a.rs", 0);
    let marked = |change: fn(&mut BatchCall)| {
        let mut call = batch_call("Edit", "e1");
        change(&mut call);
        batch("a", vec![call], 2)
    };
    let tied = Some(Tie::Task(task("5")));
    for (after, tie) in [
        (None, None),
        (Some(end("a", "Edit", "e1", 1)), tied.clone()),
        (Some(marked(|_| {})), tied),
        (Some(failure("a", "Edit", "e1", 1)), None),
        (Some(marked(|call| call.failed = true)), None),
        (Some(marked(|call| call.denied = true)), None),
        (Some(event("SubagentStop", "a", 1)), None),
    ] {
        let events = std::iter::once(edit.clone()).chain(after.clone());
        assert_eq!(tie_after(events.collect()), tie, "{after:?}");
    }
}

#[test]
fn a_recorded_workspace_counts_by_its_path_or_by_the_name_of_a_worktree() {
    for (recorded, used, is_tied) in [
        ("/w/one/custom", "/w/one/custom", true),
        ("/w/one/custom/", "/w/one/custom", true),
        ("/w/one/custom", "/w/two/custom", false),
        ("/code/repo/.worktrees/custom", "/w/two/custom", true),
        ("/w/two/custom", "/code/repo/.worktrees/custom", true),
        ("/code/repo/.worktrees/custom", "/w/two/custom-2", false),
    ] {
        let mut plan = plan();
        plan.phases[0].tasks[1].workspace = Some(recorded.to_owned());
        let mut activity = activity(enter("a", used, 0));

        for activity in [read_back(&activity.all_lines()), activity] {
            let planned = activity.with_plan(&plan);
            let tie = is_tied.then(|| Tie::Task(task("5")));
            assert_eq!(planned.tie("a"), tie.as_ref(), "{recorded} {used}");
            assert_eq!(planned.workspace(&task("5")), Some(recorded));
        }
    }
}

#[test]
fn the_workspace_of_a_task_is_known_from_an_agent_in_its_own_workspace() {
    for (name, known) in [
        ("sample-phase-2-task-5", true),
        ("sample-phase-2-fix-5", false),
        ("sample-phase-2-review-5", false),
    ] {
        let activity = activity(agent_in("a", name, 0));
        let plan = plan();
        let planned = activity.with_plan(&plan);

        let path = known.then(|| of(name));
        assert_eq!(planned.workspace(&task("5")), path.as_deref(), "{name}");
        assert_eq!(planned.workspace(&task("6")), None);
    }
}

#[test]
fn a_recorded_workspace_of_a_fix_or_a_review_is_not_the_tasks() {
    for recorded in [
        of("sample-phase-2-fix-5"),
        of("sample-phase-2-review-5/"),
        "/code/repo/.worktrees/sample-phase-2-fix-6".to_owned(),
    ] {
        let mut plan = plan();
        plan.phases[0].tasks[1].workspace = Some(recorded.clone());

        let alone = TaskActivity::default();
        assert_eq!(
            alone.with_plan(&plan).workspace(&task("5")),
            None,
            "{recorded}"
        );

        let used = activity(agent_in("a", "sample-phase-2-task-5", 0));
        assert_eq!(
            used.with_plan(&plan).workspace(&task("5")),
            Some(of("sample-phase-2-task-5").as_str()),
            "{recorded}"
        );
    }
}

#[test]
fn a_phases_own_workspace_is_told_apart_from_its_tasks() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend(agent_in("b", "sample-phase-2", 10));
    events.extend(agent_in("c", "sample-phase-20", 20));
    let activity = activity(events);
    let plan = plan();
    let planned = activity.with_plan(&plan);

    assert_eq!(
        planned.workspace_of_phase("2"),
        Some(of("sample-phase-2").as_str())
    );
    assert_eq!(
        planned.workspace_of_phase("20"),
        Some(of("sample-phase-20").as_str())
    );
    assert_eq!(
        planned.workspace(&task("5")),
        Some(of("sample-phase-2-task-5").as_str())
    );
    assert_eq!(planned.workspace_of_phase("7"), None);
}

#[test]
fn of_two_workspaces_of_a_phase_the_latest_agents_counts() {
    let worktree = "/code/repo/.worktrees/sample-phase-2";
    let mut events = agent_in("a", "sample-phase-2", 0);
    events.push(event("SubagentStart", "b", 10));
    events.extend(enter("b", worktree, 11));
    let activity = activity(events);
    let plan = plan();

    assert_eq!(
        activity.with_plan(&plan).workspace_of_phase("2"),
        Some(worktree)
    );
}

/// A task agent `a` of task 5 that launched the helper `h` in the background.
fn with_helper() -> Vec<SessionEvent> {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend([
        launch("a", "l1", 10),
        launched("a", "l1", "h", LaunchStatus::AsyncLaunched, 11),
        event("SubagentStart", "h", 12),
        begin("h", "Read", "r1", 13),
        end("h", "Read", "r1", 14),
    ]);
    events
}

#[test]
fn a_helper_takes_over_the_tie_of_its_launcher() {
    let events = with_helper();
    assert_reads_back(&events);
    let activity = activity(events);

    assert_eq!(tie_of(&activity, "h"), Some(Tie::TaskHelper(task("5"))));
    let plan = plan();
    let planned = activity.with_plan(&plan);
    let agents = planned.task_agents(&task("5"));
    assert_eq!((agents.task_agents, agents.helpers), (1, 1));
    assert_eq!(agents.total(), 2);
    assert_eq!(agents.at_least, BTreeSet::new());
    assert_eq!(planned.current_agent(&task("5")), Some("a"));
    assert!(timeline(&activity).contains(&TimelineEvent::HelperBegan {
        agent: "h".to_owned(),
        launched_by: None,
        description: Line::new("Launch l1"),
    }));
}

#[test]
fn a_helper_in_the_foreground_is_linked_when_its_launch_ends() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend([launch("a", "l1", 10), event("SubagentStart", "h", 11)]);
    let mut activity = activity(events.clone());

    assert_eq!(tie_of(&activity, "h"), None);
    let agents = activity.with_plan(&plan()).task_agents(&task("5"));
    assert_eq!(agents.total(), 1);
    assert_eq!(agents.at_least, BTreeSet::from([AtLeast::OpenLaunch]));

    let end = launched("a", "l1", "h", LaunchStatus::Completed, 20);
    activity.record(&end, FilesAndCommands::Keep);
    events.push(end);

    assert_reads_back(&events);
    assert_eq!(tie_of(&activity, "h"), Some(Tie::TaskHelper(task("5"))));
    let agents = activity.with_plan(&plan()).task_agents(&task("5"));
    assert_eq!(agents.total(), 2);
    assert_eq!(agents.at_least, BTreeSet::new());
}

#[test]
fn a_helper_of_a_helper_belongs_to_the_task() {
    let mut events = with_helper();
    events.extend([
        launched("h", "l2", "hh", LaunchStatus::AsyncLaunched, 20),
        event("SubagentStart", "hh", 21),
    ]);
    assert_reads_back(&events);
    let activity = activity(events);

    assert_eq!(tie_of(&activity, "hh"), Some(Tie::TaskHelper(task("5"))));
    let agents = activity.with_plan(&plan()).task_agents(&task("5"));
    assert_eq!((agents.task_agents, agents.helpers), (1, 2));
    let launchers: Vec<_> = timeline(&activity)
        .into_iter()
        .filter_map(|event| match event {
            TimelineEvent::HelperBegan {
                agent, launched_by, ..
            } => Some((agent, launched_by)),
            _ => None,
        })
        .collect();
    assert_eq!(
        launchers,
        [
            ("h".to_owned(), None),
            ("hh".to_owned(), Some("h".to_owned())),
        ]
    );
}

#[test]
fn a_helper_of_an_agent_in_the_workspaces_of_two_tasks_has_no_tie() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(launched("a", "l1", "b", LaunchStatus::AsyncLaunched, 10));
    events.extend(agent_in("b", "sample-phase-2-task-5", 11));
    events.extend(enter("b", &of("sample-phase-2-task-6"), 13));
    events.extend([
        launched("b", "l2", "c", LaunchStatus::AsyncLaunched, 14),
        event("SubagentStart", "c", 15),
    ]);
    assert_reads_back(&events);
    let activity = activity(events);

    assert_eq!(tie_of(&activity, "b"), None);
    assert_eq!(tie_of(&activity, "c"), None);
    let plan = plan();
    let planned = activity.with_plan(&plan);
    let of_task_5 = planned.task_agents(&task("5"));
    assert_eq!((of_task_5.task_agents, of_task_5.helpers), (1, 0));
    assert_eq!(planned.task_agents(&task("6")).total(), 0);
}

#[test]
fn a_circle_of_launches_ties_nothing() {
    let activity = activity([
        launched("x", "l1", "y", LaunchStatus::AsyncLaunched, 0),
        launched("y", "l2", "x", LaunchStatus::AsyncLaunched, 1),
    ]);

    assert_eq!(tie_of(&activity, "x"), None);
    assert_eq!(tie_of(&activity, "y"), None);
}

#[test]
fn a_phase_counts_its_coordinators_the_agents_of_its_tasks_and_untied_helpers() {
    let mut events = agent_in("c", "sample-phase-2", 0);
    events.extend(with_helper());
    events.extend([
        launched("c", "l3", "a", LaunchStatus::AsyncLaunched, 20),
        launched("c", "l4", "k", LaunchStatus::AsyncLaunched, 21),
        event("SubagentStart", "k", 22),
        launched("", "l5", "c", LaunchStatus::AsyncLaunched, 23),
        launched("", "l6", "m", LaunchStatus::AsyncLaunched, 24),
        event("SubagentStart", "m", 25),
    ]);
    assert_reads_back(&events);
    let activity = activity(events);

    assert_eq!(
        tie_of(&activity, "k"),
        Some(Tie::PhaseHelper("2".to_owned()))
    );
    assert_eq!(tie_of(&activity, "m"), None);
    let agents = activity.with_plan(&plan()).phase_agents("2");
    assert_eq!(
        agents,
        PhaseAgents {
            coordinating_agents: 1,
            agents_of_tasks: 2,
            helpers: 1,
            at_least: BTreeSet::new(),
        }
    );
    assert_eq!(agents.total(), 4);
}

#[test]
fn a_task_launched_again_counts_each_of_its_agents() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(event("SubagentStop", "a", 5));
    events.extend([
        launch("", "l1", 9),
        launched("", "l1", "b", LaunchStatus::AsyncLaunched, 10),
    ]);
    events.extend(agent_in("b", "sample-phase-2-fix-5", 10));
    assert_reads_back(&events);
    let activity = activity(events);

    let plan = plan();
    let planned = activity.with_plan(&plan);
    assert_eq!(planned.task_agents(&task("5")).task_agents, 2);
    assert_eq!(planned.current_agent(&task("5")), Some("b"));
    let again: Vec<_> = timeline(&activity)
        .into_iter()
        .filter(|event| matches!(event, TimelineEvent::LaunchedAgain { .. }))
        .collect();
    assert_eq!(
        again,
        [TimelineEvent::LaunchedAgain {
            agent: "b".to_owned(),
            description: Line::new("Launch l1"),
        }]
    );
}

#[test]
fn a_resumed_agent_counts_once_and_its_turn_goes_on() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(event("SubagentStop", "a", 5));
    let stopped = activity(events.clone());
    assert_eq!(
        doing(&stopped, 6),
        Doing::Reported {
            agent: "a".to_owned(),
            since: at(5),
        }
    );

    events.push(event("SubagentStart", "a", 9));
    assert_reads_back(&events);
    let resumed = activity(events);
    assert!(matches!(doing(&resumed, 10), Doing::Called(_)));
    let agents = resumed.with_plan(&plan()).task_agents(&task("5"));
    assert_eq!(agents.total(), 1);
    assert_eq!(
        timeline(&resumed).last(),
        Some(&TimelineEvent::Resumed {
            agent: "a".to_owned()
        })
    );
}

fn orders(events: &[SessionEvent]) -> Vec<Vec<SessionEvent>> {
    if events.is_empty() {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for first in 0..events.len() {
        let mut rest = events.to_vec();
        let event = rest.remove(first);
        for mut order in orders(&rest) {
            order.insert(0, event.clone());
            all.push(order);
        }
    }
    all
}

#[test]
fn the_events_of_a_call_come_to_the_same_in_every_order_and_twice() {
    let begins = agent_in("a", "sample-phase-2-task-5", 0);
    let mut in_batch = batch_call("Bash", "c1");
    in_batch.details.description = Line::new("Run tests");
    let call = [
        command("a", "c1", "tests", 10),
        failure("a", "Bash", "c1", 12),
        batch("a", vec![in_batch], 13),
        event("SubagentStop", "a", 14),
    ];
    let expected = seen(&activity(begins.iter().chain(&call).cloned()));
    for order in orders(&call) {
        let twice = order
            .iter()
            .flat_map(|event| [event.clone(), event.clone()]);
        let again = order.iter().chain(&order).cloned();
        for events in [twice.collect::<Vec<_>>(), again.collect()] {
            let activity = activity(begins.iter().cloned().chain(events));
            assert_eq!(seen(&activity), expected, "{order:?}");
        }
    }

    let activity = activity(begins.into_iter().chain(call));
    let call = only_call(&activity, "Bash");
    assert_eq!(call.outcome, Outcome::Failed);
    assert_eq!((call.began, call.ended), (Some(at(10)), Some(at(12))));
    assert_eq!(call.duration_ms, Some(700));
    assert_eq!(call.command, CommandLine::new("tests"));
    let calls = activity.with_plan(&plan()).calls(&task("5"));
    assert_eq!((calls.commands, calls.failed_commands), (2, Some(1)));
}

#[test]
fn a_call_that_ends_with_two_events_is_one_entry() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend([
        command("a", "c1", "push", 10),
        end("a", "Bash", "c1", 11),
        SessionEvent {
            pull_request: crate::pull_request::PullRequest::from_url(
                "https://github.com/example-owner/example-repo/pull/42",
            ),
            ..end("a", "Bash", "c1", 12)
        },
    ]);

    let call = only_call(&activity(events), "Bash");

    assert_eq!((call.ended, call.times), (Some(at(11)), 1));
}

#[test]
fn an_interrupted_call_did_not_fail() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend([
        command("a", "c1", "tests", 10),
        SessionEvent {
            interrupted: true,
            ..failure("a", "Bash", "c1", 11)
        },
    ]);
    let activity = activity(events);

    assert_eq!(only_call(&activity, "Bash").outcome, Outcome::Interrupted);
    let calls = activity.with_plan(&plan()).calls(&task("5"));
    assert_eq!(calls.failed_commands, Some(0));
}

#[test]
fn a_batch_ends_the_open_calls_begun_before_it_without_a_claim() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend([
        command("a", "c1", "tests", 10),
        batch("a", Vec::new(), 12),
        launch("a", "l1", 12),
    ]);
    let activity = activity(events);

    let call = only_call(&activity, "Bash");
    assert_eq!(call.outcome, Outcome::Unknown);
    assert_eq!((call.ended, call.duration_ms), (None, None));
    assert_eq!(only_call(&activity, "Agent").outcome, Outcome::Running);
}

#[test]
fn a_call_is_done_by_its_own_end_and_not_known_from_its_batch_alone() {
    let directory = of("sample-phase-2-task-5");
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.extend([
        edit("a", "e1", &directory, "src/a.rs", 10),
        command("a", "c1", "tests", 10),
        end("a", "Edit", "e1", 11),
        batch(
            "a",
            vec![batch_call("Edit", "e1"), batch_call("Bash", "c1")],
            12,
        ),
    ]);
    assert_reads_back(&events);
    let activity = activity(events);

    let ended = only_call(&activity, "Edit");
    assert_eq!((ended.outcome, ended.ended), (Outcome::Done, Some(at(11))));
    let named = only_call(&activity, "Bash");
    assert_eq!((named.outcome, named.ended), (Outcome::Unknown, None));
}

#[test]
fn a_failed_edit_and_a_denied_call_are_known_from_their_batch() {
    let mut failed = batch_call("Edit", "e1");
    failed.failed = true;
    failed.details.file = EditedFile::in_workspace(ROOT, "src/a.rs");
    let mut denied = batch_call("Bash", "c1");
    denied.denied = true;
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(batch("a", vec![failed, denied], 10));
    assert_reads_back(&events);
    let shown = timeline(&activity(events));

    let calls: Vec<_> = shown
        .iter()
        .filter_map(|event| match event {
            TimelineEvent::Call(call) => Some((call.tool.as_deref()?, call.outcome)),
            _ => None,
        })
        .collect();
    assert_eq!(
        calls,
        [
            ("Bash", Outcome::Done),
            ("Edit", Outcome::Failed),
            ("Bash", Outcome::Denied)
        ]
    );
}

#[test]
fn the_first_answer_that_applies_says_what_the_agents_do() {
    let permission = SessionEvent {
        tool: Some("Bash".to_owned()),
        description: Line::new("Run tests"),
        ..event("PermissionRequest", "h", 30)
    };
    let mut activity = activity([]);
    let mut then = |events: Vec<SessionEvent>, second: i64| {
        for event in events {
            activity.record(&event, FilesAndCommands::Keep);
        }
        doing(&activity, second)
    };
    let command_of = |doing: Doing| match doing {
        Doing::Runs(call) => call.description.map(|line| line.as_str().to_owned()),
        other => panic!("{other:?}"),
    };

    assert_eq!(then(Vec::new(), 0), Doing::NothingKnown);
    assert_eq!(
        then(with_helper(), 15),
        Doing::ReadAndSearched {
            agent: "h".to_owned(),
            calls: 1,
        }
    );
    // 10 minutes after the last event, at 14.
    assert!(matches!(
        then(Vec::new(), 613),
        Doing::ReadAndSearched { .. }
    ));
    assert_eq!(then(Vec::new(), 614), Doing::Silent { since: at(14) });
    // The current agent's command goes before one that began later, and a silence after both.
    let own = then(vec![command("a", "c1", "tests", 20)], 21);
    assert_eq!(command_of(own).as_deref(), Some("Run tests"));
    let own = then(vec![command("h", "c2", "lint", 25)], 5000);
    assert_eq!(command_of(own).as_deref(), Some("Run tests"));
    let helpers = then(vec![end("a", "Bash", "c1", 26)], 27);
    assert_eq!(command_of(helpers).as_deref(), Some("Run lint"));
    // The current agent has reported, though its helper still runs a command.
    let reported = Doing::Reported {
        agent: "a".to_owned(),
        since: at(28),
    };
    assert_eq!(then(vec![event("SubagentStop", "a", 28)], 29), reported);
    let waits = then(vec![permission.clone()], 5000);
    let Doing::WaitsForPermission { agent, dialog } = waits else {
        panic!("{waits:?}");
    };
    assert_eq!((agent.as_str(), dialog.since), ("h", at(30)));
    assert_eq!(dialog.description, Line::new("Run tests"));
    // The agent's next event by stamp closes the dialog, whatever comes in after it.
    assert!(matches!(
        then(vec![begin("h", "Read", "r0", 29)], 31),
        Doing::WaitsForPermission { .. }
    ));
    assert_eq!(then(vec![end("h", "Bash", "c2", 31)], 32), reported);
    assert_eq!(then(vec![permission], 32), reported);
}

#[test]
fn a_launch_runs_until_its_agent_is_known() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(launch("a", "l1", 10));
    let mut activity = activity(events);
    assert!(matches!(doing(&activity, 11), Doing::Runs(call) if call.agent == "a"));

    let end = launched("a", "l1", "h", LaunchStatus::AsyncLaunched, 12);
    activity.record(&end, FilesAndCommands::Keep);

    let Doing::Called(call) = doing(&activity, 13) else {
        panic!("not a call");
    };
    assert_eq!(call.launched.as_deref(), Some("h"));
}

#[test]
fn an_edit_that_came_last_is_told_with_its_file() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    let directory = of("sample-phase-2-task-5");
    events.extend([
        edit("a", "e1", &directory, "src/a.rs", 10),
        end("a", "Edit", "e1", 11),
    ]);

    let Doing::Called(call) = doing(&activity(events), 12) else {
        panic!("not a call");
    };

    assert_eq!(call.file, EditedFile::in_workspace(&directory, "src/a.rs"));
}

#[test]
fn an_agent_without_a_call_is_not_known_to_do_anything() {
    let mut events = with_helper();
    events.truncate(5);
    let whole = activity(events);
    let plan = plan();

    assert!(matches!(doing(&whole, 12), Doing::Called(_)));
    let planned = whole.with_plan(&plan);
    assert_eq!(planned.doing(&task("6"), at(12)), Doing::NothingKnown);
    assert_eq!(planned.current_agent(&task("6")), None);
}

#[test]
fn a_count_says_why_it_can_be_short() {
    let start_missing = enter("a", &of("sample-phase-2-task-5"), 0).to_vec();
    let mut mostly_known = start_missing.clone();
    mostly_known.push(event("SubagentStart", "b", 5));
    for (events, reasons) in [
        (
            start_missing,
            BTreeSet::from([AtLeast::NotEveryCallReported, AtLeast::StartNotSeen]),
        ),
        (mostly_known, BTreeSet::from([AtLeast::StartNotSeen])),
    ] {
        assert_reads_back(&events);
        let agents = activity(events).with_plan(&plan()).task_agents(&task("5"));
        assert_eq!((agents.total(), agents.at_least), (1, reasons));
    }

    let mut anew = TaskActivity::begun_anew();
    for event in agent_in("a", "sample-phase-2-task-5", 0) {
        anew.record(&event, FilesAndCommands::Keep);
    }
    for activity in [read_back(&anew.new_lines()), anew] {
        let agents = activity.with_plan(&plan()).task_agents(&task("5"));
        assert_eq!(agents.at_least, BTreeSet::from([AtLeast::BegunAnew]));
    }
}

#[test]
fn a_session_reports_every_call_once_an_event_says_so() {
    for (event, reports) in [
        (event("SubagentStart", "a", 0), true),
        (begin("a", "Read", "c", 0), true),
        (begin("", "Read", "c", 0), true),
        (end("a", "Agent", "c", 0), true),
        (failure("a", "Agent", "c", 0), true),
        (begin("a", "Bash", "c", 0), false),
        (begin("a", "Agent", "c", 0), false),
        (begin("a", "AskUserQuestion", "c", 0), false),
        (begin("a", "ExitPlanMode", "c", 0), false),
        (end("a", "Bash", "c", 0), false),
        (end("a", "ExitPlanMode", "c", 0), false),
        (failure("a", "Bash", "c", 0), false),
        (event("PostToolUse", "a", 0), false),
        (event("SubagentStop", "a", 0), false),
    ] {
        let mut events = enter("a", &of("sample-phase-2-task-5"), 1).to_vec();
        events.push(event.clone());
        let activity = activity(events);
        assert_eq!(activity.reports_every_call(), reports, "{event:?}");
        let calls = activity.with_plan(&plan()).calls(&task("5"));
        assert_eq!(calls.failed_commands.is_some(), reports, "{event:?}");
    }
}

#[test]
fn calls_of_the_main_session_are_no_entries() {
    let events = [
        command("", "c1", "tests", 0),
        end("", "Bash", "c1", 1),
        batch("", vec![batch_call("Read", "r1")], 2),
    ];

    assert!(activity(events).entries.is_empty());
}

#[test]
fn a_batch_that_could_not_be_read_stands_in_the_timeline_once() {
    let unreadable = SessionEvent {
        unreadable: true,
        ..event("PostToolBatch", "", 5)
    };
    let mut events = with_helper();
    events.extend([unreadable.clone(), unreadable]);
    assert_reads_back(&events);

    let shown = timeline(&activity(events));

    let marks = shown
        .iter()
        .filter(|event| **event == TimelineEvent::BatchUnreadable);
    assert_eq!(marks.count(), 1);
}

#[test]
fn runs_of_reads_and_of_edits_of_one_file_are_one_line_each() {
    let directory = of("sample-phase-2-task-5");
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    for (n, tool) in ["Read", "Grep", "Glob", "Read"].into_iter().enumerate() {
        let second = 10 + i64::try_from(n).expect("small");
        let call = format!("r{n}");
        events.extend([
            begin("a", tool, &call, second),
            end("a", tool, &call, second),
        ]);
    }
    // What another agent does meanwhile breaks no run.
    events.extend(enter("b", &directory, 12));
    for (n, path) in ["a.rs", "a.rs", "b.rs", "a.rs"].into_iter().enumerate() {
        let second = 20 + i64::try_from(n).expect("small");
        let call = format!("e{n}");
        events.extend([
            edit("a", &call, &directory, path, second),
            end("a", "Edit", &call, second),
        ]);
    }
    events.extend([
        command("a", "c1", "tests", 30),
        end("a", "Bash", "c1", 31),
        command("a", "c2", "tests", 32),
        end("a", "Bash", "c2", 33),
    ]);
    assert_reads_back(&events);

    let lines: Vec<String> = timeline(&activity(events))
        .into_iter()
        .filter_map(|event| match event {
            TimelineEvent::Reads(run) => Some(format!("{} {}", run.reads, run.searches)),
            TimelineEvent::Call(call) if call.agent == "a" => {
                Some(format!("{} {}", call.tool?, call.times))
            }
            _ => None,
        })
        .collect();

    assert_eq!(
        lines,
        [
            "Bash 1", "2 2", "Edit 2", "Edit 1", "Edit 1", "Bash 1", "Bash 1"
        ]
    );
}

fn commands(agent: &str, numbers: std::ops::Range<usize>, second: i64) -> Vec<SessionEvent> {
    numbers
        .flat_map(|n| {
            let second = second + i64::try_from(n).expect("small");
            let call = format!("{agent}-{n}");
            [
                command(agent, &call, &call, second),
                end(agent, "Bash", &call, second),
            ]
        })
        .collect()
}

#[test]
fn earlier_lines_are_reached_page_by_page_while_new_ones_come_in() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    // With the command that entered the workspace, 700 lines.
    events.extend(commands("a", 0..699, 10));
    let mut activity = activity(events);
    let plan = plan();
    let first = activity.with_plan(&plan).timeline(&task("5"), None);
    assert_eq!(first.lines.len(), MAX_LINES);
    let cursor = first.earlier.expect("more lines");
    let cursor: Cursor = cursor.to_string().parse().expect("a cursor");
    let earlier =
        |activity: &TaskActivity| activity.with_plan(&plan).timeline(&task("5"), Some(cursor));
    let before = earlier(&activity);

    for event in commands("a", 699..750, 10) {
        activity.record(&event, FilesAndCommands::Keep);
    }

    let after = earlier(&activity);
    assert_eq!(after, before);
    assert_eq!((after.lines.len(), after.earlier), (200, None));
    assert!(after.lines.last().expect("a line").at < first.lines[0].at);
    for text in ["", "1.2", "1.2.3.4", "a.0.1"] {
        assert!(text.parse::<Cursor>().is_err(), "{text}");
    }
}

#[test]
fn over_the_bound_of_an_agent_reads_become_one_entry_and_then_the_oldest_go() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    for n in 0..20 {
        let call = format!("r{n}");
        events.extend([begin("a", "Read", &call, 5), end("a", "Read", &call, 5)]);
    }
    events.extend(commands("a", 0..MAX_AGENT_ENTRIES - 10, 10));
    assert_reads_back(&events);
    let mut activity = activity(events);
    let count = |activity: &TaskActivity| {
        let calls = activity.with_plan(&plan()).calls(&task("5"));
        (calls.reads_and_searches, calls.commands)
    };
    let not_kept = |activity: &TaskActivity| {
        let timeline = activity.with_plan(&plan()).timeline(&task("5"), None);
        timeline.calls_not_kept
    };

    assert_eq!(count(&activity), (20, 991));
    assert_eq!(not_kept(&activity), 0);
    assert_eq!(activity.entries.len(), 992);

    let more = commands("a", MAX_AGENT_ENTRIES - 10..MAX_AGENT_ENTRIES + 10, 10);
    let mut lines = activity.all_lines();
    for event in &more {
        activity.record(event, FilesAndCommands::Keep);
        lines.extend(activity.new_lines());
    }

    assert_eq!(count(&activity), (20, 1011));
    assert_eq!(activity.entries.len(), MAX_AGENT_ENTRIES);
    // The command that entered the workspace, the 20 reads and ten more commands.
    assert_eq!(not_kept(&activity), 31);
    assert_eq!(tie_of(&activity, "a"), Some(Tie::Task(task("5"))));
    assert_eq!(seen(&read_back(&lines)), seen(&activity));

    // A late event of a call that went does not bring it back.
    activity.record(
        &batch("a", vec![batch_call("Bash", "a-0")], 5000),
        FilesAndCommands::Keep,
    );
    assert_eq!(count(&activity), (20, 1011));
}

#[test]
fn over_the_bound_of_a_session_the_oldest_go_and_a_running_command_stays() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(command("a", "c1", "tests", 5));
    for n in 0..6 {
        events.extend(commands(&format!("b{n}"), 0..900, 10 + n * 1000));
    }
    let mut activity = activity(events);

    assert_eq!(activity.entries.len(), MAX_ENTRIES);
    assert!(matches!(doing(&activity, 6000), Doing::Runs(_)));
    let calls = activity.with_plan(&plan()).calls(&task("5"));
    assert_eq!(calls.commands, 2);
    let lines = activity.all_lines();
    assert_eq!(seen(&read_back(&lines)).2, seen(&activity).2);
}

#[test]
fn an_agent_beyond_the_bound_is_not_known_and_the_count_says_so() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    let others = |numbers: std::ops::Range<usize>| {
        numbers.map(|n| event("SubagentStart", &format!("b{n}"), 5))
    };
    events.extend(others(1..MAX_AGENTS));
    let mut activity = activity(events);
    let agents = |activity: &TaskActivity| activity.with_plan(&plan()).task_agents(&task("5"));
    assert_eq!(agents(&activity).at_least, BTreeSet::new());

    for event in others(MAX_AGENTS..MAX_AGENTS + 1) {
        activity.record(&event, FilesAndCommands::Keep);
    }

    assert_eq!(activity.agents.len(), MAX_AGENTS);
    let reasons = BTreeSet::from([AtLeast::TooManyAgents]);
    assert_eq!(agents(&activity).at_least, reasons);
    assert_eq!(agents(&read_back(&activity.all_lines())).at_least, reasons);
}

#[test]
fn a_call_read_back_without_its_end_does_not_run_and_its_end_still_joins_it() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(command("a", "c1", "tests", 10));
    let mut before = activity(events);
    assert!(matches!(doing(&before, 11), Doing::Runs(_)));

    let mut after = read_back(&before.new_lines());

    let Doing::Called(call) = doing(&after, 11) else {
        panic!("not a call");
    };
    assert_eq!(call.outcome, Outcome::LostSight);
    assert_eq!(doing(&after, 610), Doing::Silent { since: at(10) });
    after.record(&end("a", "Bash", "c1", 20), FilesAndCommands::Keep);
    let call = only_call(&after, "Bash");
    assert_eq!((call.outcome, call.ended), (Outcome::Done, Some(at(20))));
    assert_eq!(call.command, CommandLine::new("tests"));
}

#[test]
fn a_call_read_back_that_was_over_already_is_not_lost_sight_of() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(command("a", "c1", "tests", 10));
    events.push(batch("a", Vec::new(), 12));

    let after = read_back(&activity(events).all_lines());

    assert_eq!(only_call(&after, "Bash").outcome, Outcome::Unknown);
}

#[test]
fn a_launch_read_back_without_its_end_can_have_an_agent_that_is_not_counted() {
    let mut events = agent_in("a", "sample-phase-2-task-5", 0);
    events.push(launch("a", "l1", 10));

    let after = read_back(&activity(events).all_lines());

    assert_eq!(only_call(&after, "Agent").outcome, Outcome::LostSight);
    let agents = after.with_plan(&plan()).task_agents(&task("5"));
    assert!(agents.at_least.contains(&AtLeast::OpenLaunch));
}

#[test]
fn an_unreadable_line_is_skipped() {
    let mut whole = activity(with_helper());
    let mut lines = whole.new_lines();
    let half = lines[1][..lines[1].len() / 2].to_owned();
    for (place, line) in [
        half.as_str(),
        "",
        "[]",
        r#"{"v":2,"kind":"every_call_reported"}"#,
        r#"{"v":1,"kind":"later","n":1}"#,
        r#"{"kind":"entry","n":1}"#,
        r#"{"v":1,"kind":"entry","n":"one","entry":{}}"#,
    ]
    .into_iter()
    .enumerate()
    {
        lines.insert(place * 2, line.to_owned());
    }

    assert_eq!(seen(&read_back(&lines)), seen(&whole));
    let of_other_versions = read_back(&[r#"{"v":2,"kind":"every_call_reported"}"#.to_owned()]);
    assert!(!of_other_versions.reports_every_call());
}

#[test]
fn lines_are_single_objects_and_those_of_agents_hold_no_path_and_no_text() {
    let mut whole = activity(with_helper());

    for line in whole.new_lines() {
        let object: serde_json::Value = serde_json::from_str(&line).expect("an object");
        assert_eq!(object["v"], 1);
        assert!(!line.contains('\n'));
        if object["kind"] == "agent" {
            assert!(!line.contains('/'), "{line}");
            assert!(!line.contains("Launch l1"), "{line}");
        }
    }
}

#[test]
fn without_files_and_commands_everything_else_is_kept() {
    let directory = of("sample-phase-2-task-5");
    let mut in_batch = batch_call("Bash", "c1");
    in_batch.details.command = CommandLine::new("secret-command");
    let events = [
        edit("a", "e1", &directory, "secret-file", 0),
        end("a", "Edit", "e1", 1),
        batch("a", vec![in_batch], 2),
        command("a", "c2", "secret-command", 3),
    ];
    let mut activity = TaskActivity::default();
    for event in &events {
        activity.record(event, FilesAndCommands::Drop);
    }

    assert_eq!(tie_of(&activity, "a"), Some(Tie::Task(task("5"))));
    let calls = activity.with_plan(&plan()).calls(&task("5"));
    assert_eq!((calls.edits, calls.commands), (1, 2));
    let Doing::Runs(call) = doing(&activity, 4) else {
        panic!("nothing runs");
    };
    assert_eq!(call.command, None);
    assert!(call.description.is_some());
    // Also what no answer shows.
    let held = format!("{activity:?}");
    assert!(!held.contains(ROOT), "{held}");
    assert!(!held.contains("secret-file"), "{held}");
    assert_eq!(activity.with_plan(&plan()).workspace(&task("5")), None);
}

#[test]
fn a_summary_says_the_same_as_the_single_questions_at_any_moment() {
    let mut events = with_helper();
    events.extend(agent_in("b", "sample-phase-2-task-6", 20));
    events.extend([command("b", "c1", "x", 22), end("b", "Bash", "c1", 23)]);
    let activity = activity(events);
    let plan = plan();
    let planned = activity.with_plan(&plan);

    let summary = planned.summary();

    assert_eq!(summary.tasks.len(), 4);
    for (id, task) in &summary.tasks {
        for second in [24, 5_000] {
            assert_eq!(task.doing.at(at(second)), planned.doing(id, at(second)));
        }
        assert_eq!(task.agents, planned.task_agents(id));
        assert_eq!(task.calls, planned.calls(id));
        assert_eq!(task.workspace.as_deref(), planned.workspace(id));
    }
    assert_eq!(summary.phases["2"], planned.phase_agents("2"));
    assert_eq!(summary.tasks[&task("6")].agents.total(), 1);
}

#[test]
fn the_work_of_a_phase_is_that_of_every_agent_tied_to_it() {
    let work = |activity: &TaskActivity, phase: &str| {
        let summary = activity.with_plan(&plan()).summary();
        summary.work[phase].all
    };
    let heard = |second| AgentsWork {
        heard: Some(at(second)),
        ..AgentsWork::default()
    };
    let mut events = agent_in("c", "sample-phase-2", 0);
    // The helper of an agent of a task is heard of last.
    events.extend(with_helper());
    assert_eq!(work(&activity(events.clone()), "2"), heard(14));
    assert_eq!(work(&activity(events.clone()), "20"), AgentsWork::default());

    events.extend([
        command("c", "c1", "tests", 20),
        command("a", "c2", "build", 25),
    ]);
    let mut running = activity(events.clone());
    let runs = AgentsWork {
        has_running_call: true,
        ..heard(25)
    };
    assert_eq!(work(&running, "2"), runs);
    let lost = AgentsWork {
        lost_sight_of: Some(at(25)),
        ..heard(25)
    };
    assert_eq!(work(&read_back(&running.all_lines()), "2"), lost);

    events.extend([
        end("c", "Bash", "c1", 30),
        end("a", "Bash", "c2", 31),
        event("SubagentStart", "untied", 40),
    ]);
    assert_eq!(work(&activity(events), "2"), heard(31));
}

#[test]
fn the_work_on_the_tasks_of_a_phase_leaves_out_its_coordinating_agents_and_their_helpers() {
    let mut events = with_helper();
    events.extend(agent_in("c", "sample-phase-2", 20));
    events.extend([
        launch("c", "l2", 22),
        launched("c", "l2", "k", LaunchStatus::AsyncLaunched, 23),
        event("SubagentStart", "k", 24),
        command("k", "k1", "tests", 25),
    ]);

    let work = activity(events).with_plan(&plan()).summary().work["2"];

    let of_tasks = AgentsWork {
        heard: Some(at(14)),
        ..AgentsWork::default()
    };
    let all = AgentsWork {
        heard: Some(at(25)),
        has_running_call: true,
        ..AgentsWork::default()
    };
    assert_eq!(work, PhaseWork { all, of_tasks });
}

#[test]
fn a_silence_lasts_ten_minutes() {
    assert_eq!(SILENT_AFTER, SignedDuration::from_secs(600));
}
