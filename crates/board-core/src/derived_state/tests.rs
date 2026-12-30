use serde_json::json;

use super::*;
use crate::session_event::BatchCall;

mod error_kind;
mod excerpt;
mod mirrored_items;
mod restored_dialogs;
mod standing_dialogs;

const QUESTION: &str = "AskUserQuestion";
const PLAN: &str = "ExitPlanMode";

/// The instant `ms` milliseconds into the tests' second.
fn at(ms: i64) -> Timestamp {
    Timestamp::from_millisecond(1_765_782_345_000 + ms).expect("in range")
}

fn ev(event: &str, ms: i64) -> SessionEvent {
    SessionEvent::new("work", event, at(ms))
}

/// The event as one of the subagent `agent`.
fn of(agent: &str, event: SessionEvent) -> SessionEvent {
    SessionEvent {
        agent_id: Some(agent.to_owned()),
        ..event
    }
}

/// The event as one of the call `call_id`.
fn by_call(call_id: &str, event: SessionEvent) -> SessionEvent {
    SessionEvent {
        call_id: Some(call_id.to_owned()),
        ..event
    }
}

fn tool(event: &str, tool: &str, ms: i64) -> SessionEvent {
    SessionEvent {
        tool: Some(tool.to_owned()),
        ..ev(event, ms)
    }
}

/// A finished batch of `calls`, each its tool, its call id and whether the user refused it.
fn batch(calls: &[(&str, &str, bool)], ms: i64) -> SessionEvent {
    SessionEvent {
        batch: calls
            .iter()
            .map(|(tool, call_id, refused)| {
                BatchCall::new(tool, Some(call_id), *refused).expect("a call")
            })
            .collect(),
        ..ev("PostToolBatch", ms)
    }
}

fn report(ms: i64) -> SessionEvent {
    SessionEvent {
        report: Some(true),
        ..ev("UserPromptSubmit", ms)
    }
}

fn stop_with_background(ms: i64) -> SessionEvent {
    SessionEvent {
        background_running: Some(true),
        ..ev("Stop", ms)
    }
}

fn start(source: &str, ms: i64) -> SessionEvent {
    SessionEvent {
        source: Some(source.to_owned()),
        ..ev("SessionStart", ms)
    }
}

fn described(tool_name: &str, description: &str, ms: i64) -> SessionEvent {
    SessionEvent {
        description: Line::new(description),
        ..tool("PreToolUse", tool_name, ms)
    }
}

fn task(subject: &str, ms: i64) -> SessionEvent {
    SessionEvent {
        subject: Line::new(subject),
        ..ev("TaskCreated", ms)
    }
}

fn after(events: impl IntoIterator<Item = SessionEvent>) -> SessionActivity {
    let mut activity = SessionActivity::default();
    for event in events {
        activity.apply(&event);
    }
    activity
}

/// The derived state as `state/reason`, or `none`.
fn shown(activity: &SessionActivity) -> String {
    activity.derived_state().map_or("none".to_owned(), |state| {
        let stored = serde_json::to_value(state).expect("serialises");
        format!(
            "{}/{}",
            stored["state"].as_str().expect("a state"),
            stored["reason"].as_str().expect("a reason")
        )
    })
}

fn since(activity: &SessionActivity) -> Timestamp {
    activity.derived_state().expect("a derived state").since
}

fn turn_started_at(activity: &SessionActivity) -> Option<Timestamp> {
    activity
        .derived_state()
        .expect("a derived state")
        .turn_started_at
}

fn now(activity: &SessionActivity) -> Option<&str> {
    activity.now().map(|now| now.text.as_str())
}

/// Applies `event` and checks what is shown then, and that the answer, the time and the reason
/// agree with whether that is something else than before.
#[track_caller]
fn step(activity: &mut SessionActivity, event: &SessionEvent, expected: &str) {
    let before = activity.derived_state().copied();
    let shown_before = shown(activity);

    let changed = activity.apply(event);

    assert_eq!(shown(activity), expected, "after {event:?}");
    assert_eq!(changed, activity.derived_state() != before.as_ref());
    if shown_before != expected && expected != "none" {
        assert!(changed);
        assert_eq!(since(activity), event.at);
    } else if let Some(before) = before
        && expected != "none"
    {
        assert_eq!(since(activity), before.since);
    }
}

#[test]
#[expect(clippy::too_many_lines, reason = "one table of every event")]
fn every_event_in_every_state() {
    let states = [
        ("none", vec![]),
        ("working/prompt", vec![ev("UserPromptSubmit", 10)]),
        (
            "blocked/question",
            vec![ev("UserPromptSubmit", 10), tool("PreToolUse", QUESTION, 20)],
        ),
        (
            "blocked/plan",
            vec![ev("UserPromptSubmit", 10), tool("PreToolUse", PLAN, 20)],
        ),
        (
            "blocked/permission",
            vec![
                ev("UserPromptSubmit", 10),
                tool("PermissionRequest", "Bash", 20),
            ],
        ),
        (
            "your_turn/finished",
            vec![ev("UserPromptSubmit", 10), ev("Stop", 20)],
        ),
    ];
    let unchanged = ["="; 6];
    // What is shown after the event, in the order of the states above; "=" is no change.
    let table: Vec<(SessionEvent, [&str; 6])> = vec![
        (
            ev("UserPromptSubmit", 30),
            ["working/prompt", "=", "=", "=", "=", "working/prompt"],
        ),
        (
            report(30),
            ["working/report", "=", "=", "=", "=", "working/report"],
        ),
        (
            ev("Stop", 30),
            [
                "your_turn/finished",
                "your_turn/finished",
                "your_turn/finished",
                "your_turn/finished",
                "your_turn/finished",
                "=",
            ],
        ),
        (
            stop_with_background(30),
            [
                "working/background",
                "=",
                "working/background",
                "working/background",
                "working/background",
                "working/background",
            ],
        ),
        (ev("StopFailure", 30), ["your_turn/error"; 6]),
        (of("a", ev("StopFailure", 30)), unchanged),
        (of("a", ev("SubagentStop", 30)), unchanged),
        (ev("Interrupt", 30), ["your_turn/interrupted"; 6]),
        (of("a", ev("Interrupt", 30)), ["your_turn/interrupted"; 6]),
        (ev("Notification", 30), unchanged),
        (start("startup", 30), ["your_turn/started"; 6]),
        (start("clear", 30), ["your_turn/started"; 6]),
        (start("resume", 30), ["your_turn/started"; 6]),
        (start("compact", 30), unchanged),
        (start("later", 30), unchanged),
        (ev("SessionStart", 30), unchanged),
        (ev("SessionEnd", 30), ["none"; 6]),
        (
            tool("PermissionRequest", "Bash", 30),
            [
                "blocked/permission",
                "blocked/permission",
                "=",
                "=",
                "=",
                "blocked/permission",
            ],
        ),
        (
            of("a", tool("PermissionRequest", "Bash", 30)),
            [
                "blocked/permission",
                "blocked/permission",
                "=",
                "=",
                "=",
                "blocked/permission",
            ],
        ),
        (
            tool("PermissionRequest", QUESTION, 30),
            [
                "blocked/question",
                "blocked/question",
                "=",
                "=",
                "=",
                "blocked/question",
            ],
        ),
        (
            tool("PreToolUse", "Bash", 30),
            [
                "working/call",
                "=",
                "=",
                "=",
                "working/prompt",
                "working/call",
            ],
        ),
        (of("a", tool("PreToolUse", "Bash", 30)), unchanged),
        (
            tool("PreToolUse", QUESTION, 30),
            [
                "blocked/question",
                "blocked/question",
                "=",
                "=",
                "blocked/question",
                "blocked/question",
            ],
        ),
        (
            tool("PreToolUse", PLAN, 30),
            [
                "blocked/plan",
                "blocked/plan",
                "=",
                "=",
                "blocked/plan",
                "blocked/plan",
            ],
        ),
        (
            tool("PostToolUse", QUESTION, 30),
            ["=", "=", "working/prompt", "=", "=", "="],
        ),
        (
            tool("PostToolUse", PLAN, 30),
            ["=", "=", "=", "working/prompt", "=", "="],
        ),
        (ev("PostToolUse", 30), unchanged),
        (ev("PostToolUseFailure", 30), unchanged),
        (ev("PostToolBatch", 30), unchanged),
        (batch(&[("Read", "call-1", false)], 30), unchanged),
        (
            batch(&[("Bash", "call-1", true)], 30),
            ["=", "=", "=", "=", "working/prompt", "="],
        ),
        (of("a", batch(&[("Bash", "call-1", true)], 30)), unchanged),
        (
            ev("TaskCreated", 30),
            ["=", "=", "=", "=", "working/prompt", "="],
        ),
        (
            ev("TaskCompleted", 30),
            ["=", "=", "=", "=", "working/prompt", "="],
        ),
        (ev("Later", 30), unchanged),
    ];

    for (event, expected) in &table {
        for ((state, events), expected) in states.iter().zip(expected) {
            let mut activity = after(events.clone());
            assert_eq!(shown(&activity), *state);
            let expected = if *expected == "=" { state } else { expected };
            step(&mut activity, event, expected);
        }
    }
}

#[test]
fn an_event_of_an_unknown_name_changes_nothing_whatever_it_carries() {
    let mut activity = after([ev("UserPromptSubmit", 10)]);

    let changed = activity.apply(&SessionEvent {
        event: "Later".to_owned(),
        subject: Line::new("Write the parser"),
        ..tool("PreToolUse", QUESTION, 20)
    });

    assert!(!changed);
    assert_eq!(shown(&activity), "working/prompt");
    assert_eq!(now(&activity), None);
}

#[test]
fn a_turn_goes_on_through_a_background_task_and_its_report() {
    let mut activity = after([ev("UserPromptSubmit", 10)]);

    assert!(!activity.apply(&stop_with_background(20)));
    assert!(!activity.apply(&report(30)));

    assert_eq!(shown(&activity), "working/prompt");
    assert_eq!(since(&activity), at(10));
    assert_eq!(turn_started_at(&activity), Some(at(10)));
}

#[test]
fn the_turns_start_is_kept_until_the_next_turn() {
    let mut activity = SessionActivity::default();
    for (event, expected, started) in [
        (start("startup", 5), "your_turn/started", None),
        (ev("UserPromptSubmit", 10), "working/prompt", Some(10)),
        (tool("PreToolUse", PLAN, 20), "blocked/plan", Some(10)),
        (tool("PostToolUse", PLAN, 30), "working/prompt", Some(10)),
        (ev("Stop", 40), "your_turn/finished", Some(10)),
        (tool("PreToolUse", "Read", 50), "working/call", Some(50)),
    ] {
        step(&mut activity, &event, expected);
        assert_eq!(turn_started_at(&activity), started.map(at));
    }
}

#[test]
fn a_new_reason_for_your_turn_moves_its_time() {
    let mut activity = after([ev("UserPromptSubmit", 10), ev("Stop", 20)]);

    step(&mut activity, &ev("Interrupt", 30), "your_turn/interrupted");

    assert_eq!(since(&activity), at(30));
    assert_eq!(turn_started_at(&activity), Some(at(10)));
}

#[test]
fn a_repeated_call_while_working_is_no_change() {
    let mut activity = SessionActivity::default();

    assert!(activity.apply(&tool("PreToolUse", "Bash", 10)));
    assert!(!activity.apply(&tool("PreToolUse", "Bash", 20)));
    assert_eq!(since(&activity), at(10));
}

#[test]
fn a_compaction_leaves_the_turn_and_an_open_dialog_alone() {
    let mut activity = after([ev("UserPromptSubmit", 10)]);
    step(&mut activity, &start("compact", 20), "working/prompt");
    step(
        &mut activity,
        &tool("PermissionRequest", "Bash", 30),
        "blocked/permission",
    );
    step(&mut activity, &start("compact", 40), "blocked/permission");
    step(&mut activity, &ev("TaskCreated", 50), "working/prompt");
    assert_eq!(turn_started_at(&activity), Some(at(10)));
}

#[test]
fn a_question_or_plan_and_its_permission_request_are_one_dialog() {
    for (name, blocked) in [(QUESTION, "blocked/question"), (PLAN, "blocked/plan")] {
        for (call, request) in [(20, 21), (21, 20)] {
            let mut events = [
                tool("PreToolUse", name, call),
                tool("PermissionRequest", name, request),
            ];
            events.sort_by_key(|event| event.at);
            let mut activity = after([ev("UserPromptSubmit", 10)]);
            step(&mut activity, &events[0], blocked);
            assert!(!activity.apply(&events[1]));
            step(
                &mut activity,
                &tool("PostToolUse", name, 30),
                "working/prompt",
            );
        }
    }
}

#[test]
fn a_dialog_opened_twice_keeps_the_earlier_stamp() {
    let request = of("a", tool("PermissionRequest", "Bash", 30));
    let earlier = of("a", tool("PermissionRequest", "Bash", 20));
    for events in [[request.clone(), earlier.clone()], [earlier, request]] {
        let mut activity = after([ev("UserPromptSubmit", 10)]);
        for event in events {
            activity.apply(&event);
        }
        step(
            &mut activity,
            &of("a", tool("PreToolUse", "Bash", 25)),
            "working/prompt",
        );
    }
}

#[test]
fn a_failed_question_or_plan_closes_at_the_end_of_its_own_threads_turn() {
    let main_ends = [
        (ev("Stop", 30), "your_turn/finished"),
        (stop_with_background(30), "working/background"),
        (ev("StopFailure", 30), "your_turn/error"),
    ];
    let subagent_ends = ["SubagentStop", "StopFailure"];
    for (name, blocked) in [(QUESTION, "blocked/question"), (PLAN, "blocked/plan")] {
        let of_main = || after([ev("UserPromptSubmit", 10), tool("PreToolUse", name, 20)]);
        let of_subagent = || {
            after([
                ev("UserPromptSubmit", 10),
                of("a", tool("PreToolUse", name, 20)),
            ])
        };

        for (end, expected) in &main_ends {
            step(&mut of_main(), end, expected);
            step(&mut of_subagent(), end, blocked);
            for ms in [15, 20] {
                let early = SessionEvent {
                    at: at(ms),
                    ..end.clone()
                };
                step(&mut of_main(), &early, blocked);
            }
        }
        for end in subagent_ends {
            step(&mut of_subagent(), &of("a", ev(end, 30)), "working/prompt");
            step(&mut of_subagent(), &of("b", ev(end, 30)), blocked);
            step(&mut of_main(), &of("a", ev(end, 30)), blocked);
            for ms in [15, 20] {
                step(&mut of_subagent(), &of("a", ev(end, ms)), blocked);
            }
        }
    }
}

#[test]
fn a_question_closes_only_with_a_later_answer_of_its_own_thread() {
    let asked = || {
        after([
            ev("UserPromptSubmit", 10),
            of("a", tool("PreToolUse", QUESTION, 20)),
        ])
    };
    let answer = |ms| tool("PostToolUse", QUESTION, ms);

    step(&mut asked(), &of("a", answer(30)), "working/prompt");
    step(&mut asked(), &of("a", answer(20)), "blocked/question");
    step(&mut asked(), &of("b", answer(30)), "blocked/question");
    step(&mut asked(), &answer(30), "blocked/question");
}

#[test]
fn a_permission_prompt_outlasts_what_says_nothing_of_it() {
    let mut activity = after([
        ev("UserPromptSubmit", 10),
        tool("PermissionRequest", "Bash", 20),
    ]);
    for event in [
        ev("Notification", 30),
        ev("UserPromptSubmit", 31),
        report(32),
        of("a", tool("PreToolUse", "Bash", 33)),
        of("a", ev("TaskCreated", 34)),
        of("a", ev("TaskCompleted", 35)),
        of("a", ev("SubagentStop", 36)),
        of("a", ev("StopFailure", 37)),
    ] {
        step(&mut activity, &event, "blocked/permission");
    }
}

#[test]
fn a_permission_prompt_closes_with_a_later_event_of_its_own_thread() {
    let main = [
        ("PreToolUse", "working/prompt"),
        ("TaskCreated", "working/prompt"),
        ("TaskCompleted", "working/prompt"),
        ("Stop", "your_turn/finished"),
        ("StopFailure", "your_turn/error"),
    ];
    for (name, expected) in main {
        let blocked = || {
            after([
                ev("UserPromptSubmit", 10),
                tool("PermissionRequest", "Bash", 20),
            ])
        };
        step(&mut blocked(), &ev(name, 21), expected);
        step(&mut blocked(), &ev(name, 20), "blocked/permission");
        step(&mut blocked(), &ev(name, 15), "blocked/permission");
    }

    for name in [
        "PreToolUse",
        "TaskCreated",
        "TaskCompleted",
        "Stop",
        "StopFailure",
        "SubagentStop",
    ] {
        let blocked = || {
            after([
                ev("UserPromptSubmit", 10),
                of("a", tool("PermissionRequest", "Bash", 20)),
            ])
        };
        step(&mut blocked(), &of("a", ev(name, 21)), "working/prompt");
        step(&mut blocked(), &of("a", ev(name, 20)), "blocked/permission");
        step(&mut blocked(), &of("b", ev(name, 21)), "blocked/permission");
        step(&mut blocked(), &ev(name, 21), "blocked/permission");
    }
}

#[test]
fn a_subagents_prompt_blocks_while_the_main_turn_goes_on_and_ends() {
    let mut activity = after([ev("UserPromptSubmit", 10)]);
    for (event, expected) in [
        (
            of("a", tool("PermissionRequest", "Bash", 20)),
            "blocked/permission",
        ),
        (tool("PreToolUse", "Read", 30), "blocked/permission"),
        (ev("Stop", 40), "blocked/permission"),
        (
            of("a", tool("PreToolUse", "Bash", 50)),
            "your_turn/finished",
        ),
    ] {
        step(&mut activity, &event, expected);
    }
}

#[test]
fn a_turn_that_starts_beneath_a_dialog_is_a_change() {
    let mut activity = after([
        ev("UserPromptSubmit", 10),
        of("a", tool("PermissionRequest", "Bash", 20)),
        ev("Stop", 30),
    ]);

    assert!(activity.apply(&ev("UserPromptSubmit", 40)));

    assert_eq!(shown(&activity), "blocked/permission");
    assert_eq!(since(&activity), at(20));
    assert_eq!(turn_started_at(&activity), Some(at(40)));
}

#[test]
fn the_earliest_opened_dialog_gives_the_reason() {
    let mut activity = after([
        ev("UserPromptSubmit", 10),
        of("a", tool("PreToolUse", QUESTION, 30)),
    ]);
    step(
        &mut activity,
        &of("b", tool("PermissionRequest", "Bash", 20)),
        "blocked/permission",
    );
    step(
        &mut activity,
        &of("b", ev("SubagentStop", 40)),
        "blocked/question",
    );
    assert_eq!(since(&activity), at(40));
}

#[test]
fn events_that_end_everything_close_the_dialogs_of_every_thread() {
    for (end, expected) in [
        (ev("Interrupt", 40), "your_turn/interrupted"),
        (of("c", ev("Interrupt", 40)), "your_turn/interrupted"),
        (start("startup", 40), "your_turn/started"),
        (start("clear", 40), "your_turn/started"),
        (start("resume", 40), "your_turn/started"),
        (ev("SessionEnd", 40), "none"),
    ] {
        let mut activity = after([
            ev("UserPromptSubmit", 10),
            tool("PreToolUse", QUESTION, 20),
            of("a", tool("PreToolUse", PLAN, 21)),
            of("b", tool("PermissionRequest", "Bash", 22)),
        ]);
        step(&mut activity, &end, expected);
    }
}

#[test]
fn a_turns_end_and_the_report_right_after_it_apply_in_either_order() {
    let end = ev("Stop", 100);
    let next = report(115);
    for events in [[end.clone(), next.clone()], [next, end]] {
        let mut activity = after([ev("UserPromptSubmit", 10)]);
        for event in events {
            activity.apply(&event);
        }
        assert!(shown(&activity).starts_with("working/"));
    }
}

#[test]
fn a_call_not_later_than_the_last_turn_event_does_not_revive_the_turn() {
    for ms in [15, 20] {
        let mut activity = after([ev("UserPromptSubmit", 10), ev("Stop", 20)]);
        step(
            &mut activity,
            &tool("PreToolUse", "Bash", ms),
            "your_turn/finished",
        );
    }
}

#[test]
fn a_dialog_opens_even_when_a_later_event_came_first() {
    let mut activity = after([ev("UserPromptSubmit", 10), ev("Stop", 30)]);
    step(
        &mut activity,
        &of("a", tool("PermissionRequest", "Bash", 20)),
        "blocked/permission",
    );
}

#[test]
fn an_older_turn_event_closes_only_dialogs_opened_before_it() {
    let mut activity = after([
        ev("UserPromptSubmit", 10),
        tool("PreToolUse", QUESTION, 20),
        ev("UserPromptSubmit", 40),
        of("a", tool("PermissionRequest", "Bash", 35)),
    ]);

    step(&mut activity, &ev("Interrupt", 30), "blocked/permission");
    step(
        &mut activity,
        &of("a", ev("SubagentStop", 50)),
        "working/prompt",
    );
}

#[test]
fn a_late_event_does_not_revive_an_ended_session() {
    let mut activity = after([ev("UserPromptSubmit", 10), ev("SessionEnd", 30)]);
    step(&mut activity, &ev("Stop", 20), "none");
    step(&mut activity, &tool("PreToolUse", "Bash", 20), "none");
    step(&mut activity, &start("resume", 40), "your_turn/started");
    assert_eq!(turn_started_at(&activity), None);
}

#[test]
fn the_stored_form_round_trips() {
    for events in [
        vec![start("startup", 10)],
        vec![ev("UserPromptSubmit", 10)],
        vec![ev("UserPromptSubmit", 10), tool("PreToolUse", PLAN, 20)],
        vec![ev("UserPromptSubmit", 10), ev("StopFailure", 20)],
    ] {
        let activity = after(events);
        let stored = serde_json::to_value(activity.derived_state()).expect("serialises");

        let restored = SessionActivity::from_stored(&stored);

        assert_eq!(restored.derived_state(), activity.derived_state());
        assert_eq!(restored.now(), None);
    }

    let activity = after([ev("UserPromptSubmit", 10), ev("Stop", 20)]);
    assert_eq!(
        serde_json::to_value(activity.derived_state()).expect("serialises"),
        json!({
            "state": "your_turn",
            "since": "2025-12-15T07:05:45.020Z",
            "reason": "finished",
            "turnStartedAt": "2025-12-15T07:05:45.010Z",
        })
    );
}

#[test]
fn an_unreadable_stored_value_counts_as_none() {
    let since = "2025-12-15T07:05:45.020Z";
    for stored in [
        json!(null),
        json!("working"),
        json!({}),
        json!({"state": "working", "reason": "prompt"}),
        json!({"state": "working", "since": since}),
        json!({"state": "working", "since": "yesterday", "reason": "prompt"}),
        json!({"state": "working", "since": since, "reason": "question"}),
        json!({"state": "later", "since": since, "reason": "prompt"}),
        json!({"state": "working", "since": since, "reason": "prompt", "turnStartedAt": 1}),
    ] {
        let mut activity = SessionActivity::from_stored(&stored);
        assert_eq!(activity.derived_state(), None, "{stored}");
        step(&mut activity, &ev("UserPromptSubmit", 0), "working/prompt");
    }
}

fn restored(state: &str, reason: &str) -> SessionActivity {
    SessionActivity::from_stored(&json!({
        "state": state,
        "since": time::format_millis(at(20)),
        "reason": reason,
        "turnStartedAt": time::format_millis(at(10)),
    }))
}

#[test]
fn a_restored_turn_goes_on_from_its_stamp() {
    let working = || restored("working", "prompt");
    step(&mut working(), &ev("Stop", 15), "working/prompt");
    step(&mut working(), &ev("Stop", 30), "your_turn/finished");

    let your_turn = || restored("your_turn", "finished");
    for ms in [15, 20] {
        step(
            &mut your_turn(),
            &tool("PreToolUse", "Bash", ms),
            "your_turn/finished",
        );
    }
    step(&mut your_turn(), &ev("Interrupt", 15), "your_turn/finished");
    let mut activity = your_turn();
    step(
        &mut activity,
        &tool("PreToolUse", "Bash", 30),
        "working/call",
    );
    assert_eq!(turn_started_at(&activity), Some(at(30)));
}

#[test]
fn a_restored_question_stays_open_over_events_that_do_not_tell_of_its_end() {
    let mut activity = restored("blocked", "question");
    let calls = [(QUESTION, "call-1", true), ("Bash", "call-2", true)];
    for event in [
        tool("PostToolUse", QUESTION, 20),
        of("a", tool("PreToolUse", "Bash", 21)),
        of("a", tool("PostToolUse", "Bash", 22)),
        of("a", tool("PostToolUseFailure", "Bash", 23)),
        of("a", ev("TaskCreated", 24)),
        of("a", ev("TaskCompleted", 25)),
        of("a", ev("StopFailure", 26)),
        of("a", ev("SubagentStop", 27)),
        ev("Notification", 30),
        ev("UserPromptSubmit", 31),
        report(32),
        ev("Later", 33),
        batch(&calls, 34),
        of("a", batch(&calls, 35)),
        start("compact", 36),
        ev("TaskCreated", 37),
        ev("TaskCompleted", 38),
        tool("PermissionRequest", "Bash", 39),
        tool("PostToolUse", "Bash", 40),
        tool("PostToolUseFailure", "Bash", 41),
    ] {
        step(&mut activity, &event, "blocked/question");
        assert!(activity.has_open_question(), "after {event:?}");
    }
}

#[test]
fn a_restored_question_closes_with_its_end_or_the_next_step_of_the_main_thread() {
    for (event, expected) in [
        (tool("PostToolUse", QUESTION, 40), "working/call"),
        (tool("PostToolUseFailure", QUESTION, 40), "working/call"),
        (of("a", tool("PostToolUse", QUESTION, 40)), "working/call"),
        (
            of("a", tool("PostToolUseFailure", QUESTION, 40)),
            "working/call",
        ),
        (tool("PreToolUse", "Bash", 40), "working/call"),
        (ev("Stop", 40), "your_turn/finished"),
        (ev("StopFailure", 40), "your_turn/error"),
        (ev("Interrupt", 40), "your_turn/interrupted"),
        (start("resume", 40), "your_turn/started"),
        (ev("SessionEnd", 40), "none"),
    ] {
        let mut activity = restored("blocked", "question");
        step(&mut activity, &event, expected);
        assert!(!activity.has_open_question(), "after {event:?}");
    }
}

#[test]
fn a_restored_plan_or_permission_closes_at_the_next_event_that_can_follow_it() {
    let calls = [
        (QUESTION, "call-1", true),
        (PLAN, "call-2", true),
        ("Bash", "call-3", true),
    ];
    for reason in ["plan", "permission"] {
        let blocked = format!("blocked/{reason}");
        let waiting = || {
            let mut activity = restored("blocked", reason);
            for event in [
                ev("Notification", 30),
                ev("UserPromptSubmit", 31),
                report(32),
                ev("Later", 33),
                batch(&calls, 34),
                of("a", batch(&calls, 35)),
                ev("PostToolUse", 20),
            ] {
                step(&mut activity, &event, &blocked);
            }
            activity
        };

        for name in [
            "PreToolUse",
            "PostToolUse",
            "PostToolUseFailure",
            "TaskCreated",
            "TaskCompleted",
            "SubagentStop",
        ] {
            for event in [ev(name, 40), of("a", ev(name, 40))] {
                let mut activity = waiting();
                activity.apply(&event);
                assert!(shown(&activity).starts_with("working/"), "{event:?}");
                assert_eq!(since(&activity), at(40));
                assert_eq!(turn_started_at(&activity), Some(at(10)));
            }
        }
        step(&mut waiting(), &ev("Stop", 40), "your_turn/finished");
        step(&mut waiting(), &ev("StopFailure", 40), "your_turn/error");
        step(
            &mut waiting(),
            &ev("Interrupt", 40),
            "your_turn/interrupted",
        );
        step(&mut waiting(), &start("resume", 40), "your_turn/started");
        step(&mut waiting(), &start("compact", 40), "working/report");
        step(&mut waiting(), &ev("SessionEnd", 40), "none");
    }
}

#[test]
fn a_restored_dialog_gives_way_to_a_new_one() {
    let mut activity = restored("blocked", "permission");
    step(
        &mut activity,
        &of("a", tool("PreToolUse", QUESTION, 30)),
        "blocked/question",
    );
    step(
        &mut activity,
        &of("a", tool("PostToolUse", QUESTION, 40)),
        "working/call",
    );
}

#[test]
fn a_question_is_open_from_its_call_to_its_answer_also_behind_another_dialog() {
    let mut activity = after([
        ev("UserPromptSubmit", 10),
        of("a", tool("PermissionRequest", "Bash", 20)),
    ]);
    assert!(!activity.has_open_question());

    activity.apply(&tool("PreToolUse", QUESTION, 30));
    assert_eq!(shown(&activity), "blocked/permission");
    assert!(activity.has_open_question());

    activity.apply(&tool("PostToolUse", QUESTION, 40));
    assert_eq!(shown(&activity), "blocked/permission");
    assert!(!activity.has_open_question());
}

#[test]
fn a_restored_block_by_a_question_alone_counts_as_an_open_question() {
    for (reason, is_open) in [("question", true), ("plan", false), ("permission", false)] {
        let activity = restored("blocked", reason);
        assert_eq!(activity.has_open_question(), is_open, "{reason}");
    }
    assert!(!restored("working", "prompt").has_open_question());
}

#[test]
fn now_is_the_latest_description_or_subject_of_any_thread() {
    let mut activity = SessionActivity::default();
    for (event, expected) in [
        (tool("PreToolUse", "Bash", 5), None),
        (
            described("Bash", "Run the tests", 10),
            Some("Run the tests"),
        ),
        (task("Write the parser", 20), Some("Write the parser")),
        (described("Bash", "Older", 15), Some("Write the parser")),
        (
            of("a", described("Agent", "Review the parser", 30)),
            Some("Review the parser"),
        ),
        (task("Older", 25), Some("Review the parser")),
        (
            described("Read", "Not shown", 40),
            Some("Review the parser"),
        ),
        (ev("Stop", 50), Some("Review the parser")),
        (ev("SessionEnd", 60), None),
    ] {
        activity.apply(&event);
        assert_eq!(now(&activity), expected, "after {event:?}");
    }
}

#[test]
fn now_is_shown_with_its_time() {
    let activity = after([task("Write the parser", 10)]);

    assert_eq!(
        serde_json::to_value(activity.now()).expect("serialises"),
        json!({"text": "Write the parser", "at": "2025-12-15T07:05:45.010Z"})
    );
}

#[test]
fn a_turn_begins_when_the_start_of_the_main_turn_moves() {
    let of = |started: &str| json!({"state": "working", "turnStartedAt": started});
    let (first, second) = (of("first"), of("second"));

    assert!(begins_turn(None, Some(&first)));
    assert!(begins_turn(Some(&first), Some(&second)));
    assert!(!begins_turn(Some(&first), Some(&first)));
    assert!(!begins_turn(Some(&first), None));
    assert!(!begins_turn(None, Some(&json!({"state": "idle"}))));
}
