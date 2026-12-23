//! The mirrored items: which dialog has which item, and how and until when an ended one is shown.

use std::collections::HashSet;

use super::*;
use crate::dialog::{Answer, Question, QuestionOption};
use crate::mirrored_item::Ending;

fn questions() -> Vec<Question> {
    let option = QuestionOption::new("Red", Some("Like a rose")).expect("an option");
    vec![Question::new("Which colour?", vec![option]).expect("a question")]
}

fn answers() -> Vec<Answer> {
    vec![Answer::new("Which colour?", "Red").expect("an answer")]
}

/// The event as one of the call `call_id`.
fn by_call(call_id: &str, event: SessionEvent) -> SessionEvent {
    SessionEvent {
        call_id: Some(call_id.to_owned()),
        ..event
    }
}

fn ask(call_id: &str, ms: i64) -> SessionEvent {
    SessionEvent {
        questions: questions(),
        ..by_call(call_id, tool("PreToolUse", QUESTION, ms))
    }
}

fn answer(call_id: &str, ms: i64) -> SessionEvent {
    SessionEvent {
        answers: answers(),
        ..by_call(call_id, tool("PostToolUse", QUESTION, ms))
    }
}

fn prompt(description: &str, ms: i64) -> SessionEvent {
    SessionEvent {
        description: Line::new(description),
        ..tool("PermissionRequest", "Bash", ms)
    }
}

fn interrupt(reason: Option<&str>, ms: i64) -> SessionEvent {
    SessionEvent {
        reason: reason.map(str::to_owned),
        ..ev("Interrupt", ms)
    }
}

/// The items shown at `ms`. Checks that a session with an open one is blocked.
#[track_caller]
fn items(activity: &SessionActivity, ms: i64) -> Vec<MirroredItem> {
    let shown_then = activity.shown_at(at(ms));
    if shown_then
        .mirrored_items
        .iter()
        .any(|item| item.ended.is_none())
    {
        assert!(shown(activity).starts_with("blocked/"));
    }
    shown_then.mirrored_items
}

#[track_caller]
fn only_item(activity: &SessionActivity, ms: i64) -> MirroredItem {
    let mut items = items(activity, ms);
    assert_eq!(items.len(), 1, "{items:?}");
    items.remove(0)
}

fn how(item: &MirroredItem) -> Option<Ending> {
    item.ended.as_ref().map(|ended| ended.how)
}

/// The description of each prompt shown at `ms` with how it ended.
fn prompts(activity: &SessionActivity, ms: i64) -> Vec<(String, Option<Ending>)> {
    items(activity, ms)
        .iter()
        .map(|item| {
            let description = item.description.as_ref().expect("a description");
            (description.as_str().to_owned(), how(item))
        })
        .collect()
}

#[test]
fn an_item_is_written_with_what_is_known_of_its_dialog() {
    let mut activity = after([ask("call-1", 20)]);
    assert_eq!(
        json!(items(&activity, 20)),
        json!([{
            "id": "dialog:1765782345020-0",
            "kind": "question",
            "openedAt": "2025-12-15T07:05:45.020Z",
            "callId": "call-1",
            "questions": [{
                "question": "Which colour?",
                "options": [{"label": "Red", "description": "Like a rose"}],
            }],
        }])
    );

    activity.apply(&answer("call-1", 30));
    assert_eq!(
        json!(only_item(&activity, 30))["ended"],
        json!({
            "how": "answered",
            "at": "2025-12-15T07:05:45.030Z",
            "answers": [{"question": "Which colour?", "answer": "Red"}],
        })
    );

    let mut activity = after([of("a", prompt("Run the tests", 20))]);
    activity.apply(&interrupt(None, 30));
    assert_eq!(
        json!(items(&activity, 30)),
        json!([{
            "id": "dialog:1765782345020-0",
            "kind": "permission",
            "openedAt": "2025-12-15T07:05:45.020Z",
            "subagent": true,
            "tool": "Bash",
            "description": "Run the tests",
            "ended": {"how": "denied_or_dismissed", "at": "2025-12-15T07:05:45.030Z"},
        }])
    );
}

#[test]
fn a_question_or_plan_and_its_permission_request_are_one_item_in_either_order() {
    for (name, call) in [
        (QUESTION, ask("call-1", 20)),
        (PLAN, by_call("call-1", tool("PreToolUse", PLAN, 20))),
    ] {
        let request = tool("PermissionRequest", name, 21);
        for [first, second] in [[call.clone(), request.clone()], [request, call.clone()]] {
            let mut activity = after([first]);
            let made = only_item(&activity, 30);

            activity.apply(&second);

            let item = only_item(&activity, 30);
            assert_eq!(item.id, made.id);
            assert_eq!(item.opened_at, made.opened_at);
            assert_eq!(item.call_id, call.call_id);
            assert_eq!(item.questions, call.questions);
            assert_eq!((item.tool, item.description), (None, None));
        }
    }
}

#[test]
fn how_an_item_ended_follows_from_the_event_that_closed_its_dialog() {
    let question = || ask("call-1", 20);
    let plan = || by_call("call-1", tool("PreToolUse", PLAN, 20));
    let bash = || prompt("Run the tests", 20);
    let denied = Some("permission_denied");
    let table = vec![
        (question(), answer("call-1", 30), Ending::Answered),
        (
            question(),
            tool("PostToolUse", QUESTION, 30),
            Ending::Answered,
        ),
        (question(), answer("call-2", 30), Ending::Closed),
        (question(), interrupt(denied, 30), Ending::Dismissed),
        (question(), interrupt(None, 30), Ending::Dismissed),
        (question(), interrupt(Some("stop"), 30), Ending::Closed),
        (question(), ev("Stop", 30), Ending::Closed),
        (question(), ev("StopFailure", 30), Ending::Closed),
        (question(), ev("SessionEnd", 30), Ending::Closed),
        (question(), start("startup", 30), Ending::Closed),
        (
            plan(),
            by_call("call-1", tool("PostToolUse", PLAN, 30)),
            Ending::Approved,
        ),
        (
            plan(),
            by_call("call-2", tool("PostToolUse", PLAN, 30)),
            Ending::Closed,
        ),
        (plan(), interrupt(denied, 30), Ending::Rejected),
        (plan(), interrupt(None, 30), Ending::Rejected),
        (plan(), interrupt(Some("stop"), 30), Ending::Closed),
        (plan(), ev("Stop", 30), Ending::Closed),
        (plan(), start("clear", 30), Ending::Closed),
        (bash(), interrupt(denied, 30), Ending::DeniedOrDismissed),
        (bash(), interrupt(None, 30), Ending::DeniedOrDismissed),
        (bash(), interrupt(Some("stop"), 30), Ending::Closed),
        (bash(), tool("PreToolUse", "Bash", 30), Ending::Closed),
        (bash(), ev("TaskCreated", 30), Ending::Closed),
        (bash(), ev("TaskCompleted", 30), Ending::Closed),
        (bash(), ev("Stop", 30), Ending::Closed),
        (bash(), ev("SessionEnd", 30), Ending::Closed),
        (bash(), start("resume", 30), Ending::Closed),
    ];
    for (opening, end, expected) in table {
        let mut activity = after([ev("UserPromptSubmit", 10), opening.clone()]);
        let open = only_item(&activity, 25);
        assert_eq!(open.ended, None);

        activity.apply(&end);

        let item = only_item(&activity, 30);
        assert_eq!(item.id, open.id);
        let ended = item.ended.expect("ended");
        assert_eq!(ended.how, expected, "{opening:?} ended by {end:?}");
        assert_eq!(ended.at, at(30));
        let answers = if expected == Ending::Answered {
            end.answers
        } else {
            Vec::new()
        };
        assert_eq!(ended.answers, answers);
    }
}

#[test]
fn an_item_outlasts_what_says_nothing_of_its_dialog() {
    for opening in [
        ask("call-1", 20),
        by_call("call-1", tool("PreToolUse", PLAN, 20)),
        prompt("Run the tests", 20),
    ] {
        let mut activity = after([ev("UserPromptSubmit", 10), opening.clone()]);
        let made = only_item(&activity, 30);
        for event in [
            ev("Notification", 30),
            ev("UserPromptSubmit", 30),
            report(30),
            start("compact", 30),
            of("a", tool("PreToolUse", "Bash", 30)),
            of("a", answer("call-1", 30)),
            of("a", ev("SubagentStop", 30)),
            // Not later than the opening.
            opening,
            answer("call-1", 20),
            tool("PreToolUse", "Bash", 20),
            ev("Stop", 20),
            ev("Interrupt", 20),
            ev("SessionEnd", 20),
        ] {
            activity.apply(&event);
            assert_eq!(only_item(&activity, 30), made, "after {event:?}");
        }
    }
}

#[test]
fn a_subagents_item_ends_with_the_subagents_turn() {
    for opening in [ask("call-1", 20), prompt("Run the tests", 20)] {
        let mut activity = after([ev("UserPromptSubmit", 10), of("a", opening)]);

        activity.apply(&ev("Stop", 30));
        let item = only_item(&activity, 30);
        assert!(item.subagent);
        assert_eq!(item.ended, None);

        activity.apply(&of("a", ev("SubagentStop", 40)));
        assert_eq!(how(&only_item(&activity, 40)), Some(Ending::Closed));
    }
}

#[test]
fn an_interrupt_ends_the_items_of_every_thread() {
    let mut activity = after([
        ask("call-1", 20),
        of("a", tool("PreToolUse", PLAN, 21)),
        of("b", prompt("Run the tests", 22)),
    ]);

    activity.apply(&interrupt(Some("permission_denied"), 30));

    let ends: Vec<_> = items(&activity, 30).iter().map(how).collect();
    assert_eq!(
        ends,
        [
            Some(Ending::Dismissed),
            Some(Ending::Rejected),
            Some(Ending::DeniedOrDismissed)
        ]
    );
}

#[test]
fn a_later_prompt_of_a_thread_takes_the_place_of_the_open_one() {
    let mut activity = after([ev("UserPromptSubmit", 10), prompt("First", 20)]);
    let first = only_item(&activity, 20);

    step(&mut activity, &prompt("Second", 30), "blocked/permission");

    assert_eq!(since(&activity), at(20));
    let both = items(&activity, 30);
    assert_eq!(both[0].id, first.id);
    assert_ne!(both[1].id, first.id);
    assert_eq!(both[1].opened_at, at(30));
    let expected = [
        ("First".to_owned(), Some(Ending::Closed)),
        ("Second".to_owned(), None),
    ];
    assert_eq!(prompts(&activity, 30), expected);

    for ms in [25, 30] {
        activity.apply(&prompt("Not later", ms));
        assert_eq!(prompts(&activity, 30), expected);
    }
}

#[test]
fn a_refusal_from_before_an_item_was_opened_is_not_its_own() {
    let mut activity = after([prompt("First", 20), prompt("Second", 30)]);

    activity.apply(&interrupt(Some("permission_denied"), 25));

    let second = &items(&activity, 30)[1];
    let ended = second.ended.as_ref().expect("ended");
    assert_eq!((ended.how, ended.at), (Ending::Closed, at(30)));
}

#[test]
fn prompts_of_two_threads_are_two_items() {
    let mut activity = after([prompt("Main", 20), of("a", prompt("Subagent", 30))]);
    assert_eq!(
        prompts(&activity, 30),
        [("Main".to_owned(), None), ("Subagent".to_owned(), None)]
    );

    activity.apply(&tool("PreToolUse", "Bash", 40));

    assert_eq!(
        prompts(&activity, 40),
        [
            ("Main".to_owned(), Some(Ending::Closed)),
            ("Subagent".to_owned(), None)
        ]
    );
}

#[test]
fn a_later_call_of_a_thread_takes_the_place_of_the_open_question_or_plan() {
    for (name, blocked) in [(QUESTION, "blocked/question"), (PLAN, "blocked/plan")] {
        let call = |id: &str, ms| by_call(id, tool("PreToolUse", name, ms));
        let mut activity = after([ev("UserPromptSubmit", 10), call("call-1", 20)]);

        activity.apply(&call("call-1", 25));
        assert_eq!(only_item(&activity, 25).ended, None);

        step(&mut activity, &call("call-2", 30), blocked);
        activity.apply(&call("call-3", 28));
        activity.apply(&tool("PermissionRequest", name, 31));

        assert_eq!(since(&activity), at(20));
        let shown: Vec<_> = items(&activity, 31)
            .iter()
            .map(|item| (item.call_id.clone().expect("a call id"), how(item)))
            .collect();
        assert_eq!(
            shown,
            [
                ("call-1".to_owned(), Some(Ending::Closed)),
                ("call-2".to_owned(), None)
            ]
        );
    }
}

#[test]
fn an_ended_item_is_shown_for_a_minute() {
    let mut activity = after([
        prompt("Run the tests", 20),
        tool("PreToolUse", "Bash", 1000),
    ]);

    // The clock that asks may be behind the event's stamp.
    for ms in [990, 1000, 60_999] {
        assert_eq!(only_item(&activity, ms).ended.expect("ended").at, at(1000));
    }
    assert_eq!(items(&activity, 61_000), []);

    activity.apply(&ev("Notification", 61_000));
    assert_eq!(items(&activity, 1000), [], "it is forgotten");
}

#[test]
fn an_open_item_is_shown_however_old_it_is() {
    let activity = after([prompt("Run the tests", 20), ev("Notification", 9_000_000)]);

    assert_eq!(only_item(&activity, 9_000_000).ended, None);
}

#[test]
fn the_latest_five_ended_items_are_shown_beside_the_open_ones() {
    let mut activity = SessionActivity::default();
    for n in 0..8 {
        activity.apply(&prompt(&n.to_string(), 20 + n));
    }

    let shown: Vec<_> = prompts(&activity, 100);

    let expected: Vec<_> = (2..8)
        .map(|n| (n.to_string(), (n < 7).then_some(Ending::Closed)))
        .collect();
    assert_eq!(shown, expected);
}

#[test]
fn items_opened_in_the_same_millisecond_have_their_own_ids_and_keep_their_order() {
    let mut activity = after([
        prompt("Main", 20),
        of("a", prompt("Subagent", 20)),
        of("b", prompt("Other", 20)),
    ]);
    let ids = |activity: &SessionActivity| -> Vec<String> {
        items(activity, 30)
            .into_iter()
            .map(|item| item.id)
            .collect()
    };
    let before = ids(&activity);
    assert_eq!(before.iter().collect::<HashSet<_>>().len(), 3);

    activity.apply(&of("a", ev("SubagentStop", 30)));

    assert_eq!(ids(&activity), before);
}

#[test]
fn a_restored_dialog_has_no_item_and_the_next_prompt_makes_one() {
    let mut activity = restored("blocked", "permission");
    assert_eq!(items(&activity, 20), []);

    activity.apply(&prompt("Run the tests", 30));

    assert_eq!(prompts(&activity, 30), [("Run the tests".to_owned(), None)]);
}
