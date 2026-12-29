//! The dialogs that are not proven over, whether or not they are still shown.

use super::restored_dialogs::{of_thread, openings, restarted, stop, stored};
use super::*;

/// A permission of the main thread that is no longer shown, since another call has started.
fn behind_another_call() -> SessionActivity {
    let activity = after([
        ev("UserPromptSubmit", 10),
        described_permission(20),
        by_call("call-2", tool("PreToolUse", "Bash", 30)),
    ]);
    assert_eq!(shown(&activity), "working/prompt");
    activity
}

fn described_permission(ms: i64) -> SessionEvent {
    SessionEvent {
        description: Line::new("Run the tests"),
        ..tool("PermissionRequest", "Bash", ms)
    }
}

#[test]
fn a_dialog_stands_beside_other_calls_of_its_batch_until_the_batch_ends() {
    for (opening, blocked) in openings() {
        let name = opening.tool.clone().expect("a tool");
        for own in [None, Some("a")] {
            for beside in [
                by_call("call-2", tool("PreToolUse", "Bash", 30)),
                by_call("call-2", tool("PostToolUse", "Bash", 30)),
                by_call("call-2", tool("PermissionRequest", "Bash", 30)),
                ev("TaskCreated", 30),
                ev("TaskCompleted", 30),
            ] {
                let told = format!("{blocked} of {own:?} beside {}", beside.event);
                let live = after([
                    ev("UserPromptSubmit", 10),
                    of_thread(own, opening.clone()),
                    of_thread(own, beside.clone()),
                ]);
                let again = restarted(&live);
                assert_eq!(again.derived_state(), live.derived_state(), "{told}");
                assert_eq!(stored(&again), stored(&live), "{told}");

                for mut activity in [live, again] {
                    assert!(activity.has_open_dialog(), "{told}");
                    let more = by_call("call-3", tool("PreToolUse", "Read", 40));
                    activity.apply(&of_thread(own, more));
                    assert!(activity.has_open_dialog(), "{told}");

                    let calls = [(name.as_str(), "call-1", false), ("Bash", "call-2", false)];
                    activity.apply(&of_thread(own, batch(&calls, 50)));

                    assert!(!activity.has_open_dialog(), "{told}");
                    assert!(stored(&activity).get("openDialogs").is_none(), "{told}");
                }
            }
        }
    }
}

#[test]
fn a_dialog_no_longer_shown_is_over_with_its_threads_turn_or_with_what_ends_every_dialog() {
    let ends = [
        (None, ev("Stop", 40)),
        (None, ev("StopFailure", 40)),
        (Some("a"), of("a", ev("SubagentStop", 40))),
        (Some("a"), of("a", ev("StopFailure", 40))),
        (Some("a"), stop(Some(false), 40)),
    ];
    let of_every_thread = [
        ev("Interrupt", 40),
        ev("SessionEnd", 40),
        start("startup", 40),
        start("clear", 40),
        start("resume", 40),
    ];
    let ends = ends.into_iter().chain(
        [None, Some("a")]
            .into_iter()
            .flat_map(|own| of_every_thread.clone().map(|end| (own, end))),
    );
    for (own, end) in ends {
        let live = after([
            ev("UserPromptSubmit", 10),
            of_thread(own, described_permission(20)),
            of_thread(own, by_call("call-2", tool("PreToolUse", "Bash", 30))),
        ]);
        for mut activity in [restarted(&live), live] {
            assert!(activity.has_open_dialog());

            activity.apply(&end);

            assert!(!activity.has_open_dialog(), "{} of {own:?}", end.event);
        }
    }
}

#[test]
fn a_dialog_no_longer_shown_is_stored_as_such_without_its_text_and_has_no_item() {
    let mut activity = behind_another_call();
    let expected = json!({
        "state": "working",
        "reason": "prompt",
        "since": "2025-12-15T07:05:45.030Z",
        "turnStartedAt": "2025-12-15T07:05:45.010Z",
        "openDialogs": [{
            "kind": "permission",
            "openedAt": "2025-12-15T07:05:45.020Z",
            "tool": "Bash",
            "only": "standing",
        }],
    });
    assert_eq!(stored(&activity), expected);
    assert_eq!(restarted(&activity).shown_at(at(31)).mirrored_items, []);

    // What says nothing of the dialog changes neither the state nor the list.
    assert!(!activity.apply(&by_call("call-2", tool("PostToolUse", "Bash", 40))));
    assert_eq!(stored(&activity), expected);

    // The end of the batch changes the list alone.
    assert!(!activity.apply(&batch(&[("Bash", "call-1", false)], 50)));
    assert_eq!(stored(&activity), json!(activity.derived_state()));
}

#[test]
fn permissions_beside_each_other_all_stand_while_one_is_shown() {
    let activity = after([
        ev("UserPromptSubmit", 10),
        described_permission(20),
        described_permission(30),
    ]);

    for activity in [restarted(&activity), activity] {
        let dialogs = stored(&activity)["openDialogs"].clone();
        let opened_at: Vec<_> = dialogs
            .as_array()
            .expect("a list")
            .iter()
            .filter(|dialog| dialog["only"] != "shown")
            .map(|dialog| dialog["openedAt"].clone())
            .collect();
        assert_eq!(
            opened_at,
            ["2025-12-15T07:05:45.020Z", "2025-12-15T07:05:45.030Z"],
            "{dialogs}"
        );
    }
}

#[test]
fn a_question_may_be_open_after_the_answer_to_another_though_none_is_shown() {
    let live = after([
        ev("UserPromptSubmit", 10),
        by_call("call-1", tool("PreToolUse", QUESTION, 20)),
        by_call("call-2", tool("PostToolUse", QUESTION, 30)),
    ]);
    for mut activity in [restarted(&live), live] {
        assert_eq!(shown(&activity), "working/prompt");
        assert!(!activity.has_open_question());
        assert!(activity.may_have_open_question());

        activity.apply(&by_call("call-1", tool("PostToolUse", QUESTION, 40)));

        assert!(!activity.may_have_open_question());
    }
}
