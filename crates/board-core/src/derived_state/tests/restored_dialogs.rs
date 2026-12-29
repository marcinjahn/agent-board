//! The open dialogs across a restart: what is stored of them, and what closes a restored one.

use super::*;
use crate::dialog::{Question, QuestionOption};

pub(super) fn stored(activity: &SessionActivity) -> Value {
    serde_json::to_value(activity.stored_state()).expect("serialises")
}

/// The activity as a restarted server has it.
pub(super) fn restarted(activity: &SessionActivity) -> SessionActivity {
    SessionActivity::from_stored(&stored(activity))
}

/// The dialogs of each kind, opened at 20 by the call `call-1`, with what is shown of them.
pub(super) fn openings() -> [(SessionEvent, &'static str); 3] {
    let opened = |event, name| by_call("call-1", tool(event, name, 20));
    [
        (opened("PreToolUse", QUESTION), "blocked/question"),
        (opened("PreToolUse", PLAN), "blocked/plan"),
        (opened("PermissionRequest", "Bash"), "blocked/permission"),
    ]
}

/// The event as one of `agent`, or of the main thread without one.
pub(super) fn of_thread(agent: Option<&str>, event: SessionEvent) -> SessionEvent {
    match agent {
        Some(agent) => of(agent, event),
        None => event,
    }
}

fn restarted_after(opening: &SessionEvent) -> SessionActivity {
    restarted(&after([ev("UserPromptSubmit", 10), opening.clone()]))
}

pub(super) fn stop(background_running: Option<bool>, ms: i64) -> SessionEvent {
    SessionEvent {
        background_running,
        ..ev("Stop", ms)
    }
}

#[test]
fn a_restored_dialog_outlasts_the_events_of_other_threads() {
    let all_calls = [
        (QUESTION, "call-1", false),
        (PLAN, "call-1", false),
        ("Bash", "call-1", false),
    ];
    for (opening, blocked) in openings() {
        for (own, others) in [(None, vec![Some("b")]), (Some("a"), vec![None, Some("b")])] {
            let mut activity = restarted_after(&of_thread(own, opening.clone()));
            for other in others {
                for event in [
                    tool("PreToolUse", "Bash", 30),
                    tool("PostToolUse", QUESTION, 30),
                    tool("PostToolUse", PLAN, 30),
                    ev("TaskCreated", 30),
                    ev("TaskCompleted", 30),
                    batch(&all_calls, 30),
                    ev("SubagentStop", 30),
                    ev("StopFailure", 30),
                ] {
                    step(&mut activity, &of_thread(other, event), blocked);
                }
            }
        }
    }
}

#[test]
fn a_restored_dialog_closes_with_the_end_of_a_later_batch_of_its_own_thread() {
    for (opening, blocked) in openings() {
        let name = opening.tool.clone().expect("a tool");
        for own in [None, Some("a")] {
            let opening = of_thread(own, opening.clone());
            for calls in [
                vec![(name.as_str(), "call-1", true), ("Read", "call-2", false)],
                // The batch of the dialog ended unseen, and this one came after it.
                vec![("Read", "call-3", false)],
            ] {
                let mut activity = restarted_after(&opening);

                step(
                    &mut activity,
                    &of_thread(own, batch(&calls, 20)),
                    blocked,
                );
                step(
                    &mut activity,
                    &of_thread(own, batch(&calls, 30)),
                    "working/call",
                );
                assert!(!activity.has_open_dialog());
            }
        }
    }
}

#[test]
fn a_restored_dialog_closes_with_the_end_of_its_own_threads_turn() {
    for (opening, _) in openings() {
        let mut main = restarted_after(&opening);
        step(&mut main, &ev("Stop", 30), "your_turn/finished");

        let mut subagent = restarted_after(&of("a", opening));
        step(
            &mut subagent,
            &of("a", ev("SubagentStop", 30)),
            "working/call",
        );
    }
}

#[test]
fn a_call_beside_the_one_of_a_restored_dialog_does_not_close_it() {
    for (opening, blocked) in openings() {
        let name = opening.tool.clone().expect("a tool");
        for own in [None, Some("a")] {
            let mut activity = restarted_after(&of_thread(own, opening.clone()));
            for event in [
                by_call("call-2", tool("PreToolUse", "Bash", 30)),
                by_call("call-2", tool("PostToolUse", "Bash", 31)),
                by_call("call-2", tool("PostToolUseFailure", "Bash", 32)),
                by_call("call-2", tool("PostToolUse", &name, 33)),
                ev("TaskCreated", 34),
                ev("TaskCompleted", 35),
                // It names no call, so nothing tells that it was read.
                ev("PostToolBatch", 36),
            ] {
                step(&mut activity, &of_thread(own, event), blocked);
            }

            let calls = [(name.as_str(), "call-1", false), ("Bash", "call-2", false)];
            activity.apply(&of_thread(own, batch(&calls, 40)));

            assert!(!activity.has_open_dialog(), "{blocked} of {own:?}");
        }
    }
}

#[test]
fn a_restored_question_or_plan_closes_with_the_end_of_its_call() {
    for (opening, _) in &openings()[..2] {
        let name = opening.tool.as_deref().expect("a tool");
        for end in [
            tool("PostToolUse", name, 30),
            by_call("call-1", tool("PostToolUse", name, 30)),
        ] {
            step(&mut restarted_after(opening), &end, "working/call");
        }
    }
}

#[test]
fn a_restored_dialog_of_a_subagent_goes_when_the_main_turn_ends_with_nothing_in_the_background() {
    for (opening, blocked) in openings() {
        let restarted = || restarted_after(&of("a", opening.clone()));

        for says_nothing_of_it in [stop(Some(true), 30), stop(None, 30), stop(Some(false), 20)] {
            step(&mut restarted(), &says_nothing_of_it, blocked);
        }
        step(
            &mut restarted(),
            &stop(Some(false), 30),
            "your_turn/finished",
        );
    }
}

#[test]
fn a_dialog_seen_to_open_outlasts_a_main_turn_that_ends_with_nothing_in_the_background() {
    for (opening, blocked) in openings() {
        let mut activity = after([ev("UserPromptSubmit", 10), of("a", opening)]);
        step(&mut activity, &stop(Some(false), 30), blocked);
    }
}

#[test]
fn every_dialog_behind_the_shown_one_is_restored() {
    let activity = after([
        ev("UserPromptSubmit", 10),
        of("a", tool("PermissionRequest", "Bash", 20)),
        by_call("call-1", tool("PreToolUse", QUESTION, 21)),
        of("b", by_call("call-2", tool("PreToolUse", PLAN, 22))),
    ]);
    let mut activity = restarted(&activity);
    assert_eq!(shown(&activity), "blocked/permission");
    assert!(activity.has_open_question());

    step(
        &mut activity,
        &of("a", batch(&[("Bash", "call-0", false)], 30)),
        "blocked/question",
    );
    step(
        &mut activity,
        &by_call("call-1", tool("PostToolUse", QUESTION, 40)),
        "blocked/plan",
    );
    assert!(!activity.has_open_question());
    step(
        &mut activity,
        &of("b", batch(&[(PLAN, "call-2", true)], 50)),
        "working/call",
    );
}

#[test]
fn a_restored_dialog_that_is_opened_again_has_an_item_and_the_id_of_its_call() {
    let opening = by_call("call-1", tool("PreToolUse", QUESTION, 20));
    for again in [
        opening.clone(),
        by_call("call-1", tool("PermissionRequest", QUESTION, 25)),
        tool("PermissionRequest", QUESTION, 25),
    ] {
        let mut activity = restarted_after(&opening);
        assert_eq!(activity.shown_at(at(20)).mirrored_items, []);

        step(&mut activity, &again, "blocked/question");

        let items = activity.shown_at(at(30)).mirrored_items;
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(items[0].call_id.as_deref(), Some("call-1"));
        // From here on it is as any dialog seen to open.
        step(
            &mut activity,
            &batch(&[("Read", "call-2", false)], 40),
            "blocked/question",
        );
        step(
            &mut activity,
            &batch(&[(QUESTION, "call-1", true)], 50),
            "working/call",
        );
    }
}

#[test]
fn a_dialog_that_opens_beside_a_restored_one_does_not_replace_it() {
    for (opening, blocked) in openings() {
        let name = opening.tool.as_deref().expect("a tool");
        let second = by_call("call-2", tool(&opening.event, name, 30));
        let mut activity = restarted_after(&opening);

        step(&mut activity, &second, blocked);

        let dialogs = stored(&activity)["openDialogs"].clone();
        assert_eq!(dialogs.as_array().map(Vec::len), Some(2), "{dialogs}");
    }
}

#[test]
fn the_stored_state_lists_the_open_dialogs_without_their_texts() {
    let option = QuestionOption::new("Red", None).expect("an option");
    let ask = SessionEvent {
        questions: vec![Question::new("Which colour?", vec![option]).expect("a question")],
        ..by_call("call-1", tool("PreToolUse", QUESTION, 30))
    };
    let prompt = SessionEvent {
        description: Line::new("Run the tests"),
        ..tool("PermissionRequest", "Bash", 20)
    };
    let mut activity = after([ev("UserPromptSubmit", 10), of("a", prompt)]);

    // The shown state does not change, but what is stored does.
    assert!(!activity.apply(&ask));

    let expected = json!({
        "state": "blocked",
        "reason": "permission",
        "since": "2025-12-15T07:05:45.020Z",
        "turnStartedAt": "2025-12-15T07:05:45.010Z",
        "openDialogs": [
            {
                "kind": "permission",
                "openedAt": "2025-12-15T07:05:45.020Z",
                "agentId": "a",
                "tool": "Bash",
            },
            {
                "kind": "question",
                "openedAt": "2025-12-15T07:05:45.030Z",
                "callId": "call-1",
            },
        ],
    });
    assert_eq!(stored(&activity), expected);
    assert_eq!(stored(&restarted(&activity)), expected);
    let state = DerivedState::deserialize(&expected).expect("the state alone is read too");
    assert_eq!(Some(&state), activity.derived_state());

    let mut shown = expected;
    remove_open_dialogs(&mut shown);
    assert_eq!(shown, json!(activity.derived_state()));
}

#[test]
fn a_state_without_an_open_dialog_is_stored_without_a_list() {
    for activity in [
        after([ev("UserPromptSubmit", 10)]),
        after([ev("UserPromptSubmit", 10), ev("Stop", 20)]),
    ] {
        assert_eq!(stored(&activity), json!(activity.derived_state()));
    }
}

#[test]
fn a_blocked_state_without_a_readable_list_has_one_dialog_of_an_unknown_thread() {
    let state = json!({
        "state": "blocked",
        "reason": "permission",
        "since": "2025-12-15T07:05:45.020Z",
    });
    for list in [
        None,
        Some(json!([])),
        Some(json!(null)),
        Some(json!("question")),
        Some(json!([{"kind": "question"}])),
        Some(json!([{"kind": "later", "openedAt": "2025-12-15T07:05:45.020Z"}])),
    ] {
        let mut file = state.clone();
        if let Some(list) = list {
            file["openDialogs"] = list;
        }
        let mut activity = SessionActivity::from_stored(&file);
        assert_eq!(shown(&activity), "blocked/permission", "{file}");
        assert_eq!(stored(&activity), state);

        // Any thread's next step closes it, since it may be that thread's.
        step(
            &mut activity,
            &of("a", tool("PreToolUse", "Bash", 30)),
            "working/call",
        );
        assert!(!activity.has_open_dialog());
    }
}

#[test]
fn a_list_beside_a_state_that_is_not_blocked_is_ignored() {
    for (state, reason) in [("working", "call"), ("your_turn", "finished")] {
        let activity = SessionActivity::from_stored(&json!({
            "state": state,
            "reason": reason,
            "since": "2025-12-15T07:05:45.020Z",
            "openDialogs": [{"kind": "question", "openedAt": "2025-12-15T07:05:45.020Z"}],
        }));

        assert_eq!(shown(&activity), format!("{state}/{reason}"));
        assert!(!activity.has_open_dialog());
        assert!(stored(&activity).get("openDialogs").is_none());
    }
}

#[test]
fn a_dialog_of_an_unknown_thread_is_kept_as_such_beside_others() {
    let mut activity = restored("blocked", "question");
    activity.apply(&of("a", tool("PermissionRequest", "Bash", 30)));

    let mut activity = restarted(&activity);

    step(
        &mut activity,
        &of("a", batch(&[("Bash", "call-1", false)], 40)),
        "blocked/question",
    );
    step(&mut activity, &tool("PreToolUse", "Bash", 50), "working/call");
}
