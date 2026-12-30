//! The kind of API error a turn stopped on: how long it stands and how it is stored.

use super::*;

fn failed(kind: ErrorKind, ms: i64) -> SessionEvent {
    SessionEvent {
        error_kind: Some(kind),
        ..ev("StopFailure", ms)
    }
}

fn kind(activity: &SessionActivity) -> Option<ErrorKind> {
    activity.derived_state().and_then(|state| state.error_kind)
}

fn stored(activity: &SessionActivity) -> Value {
    serde_json::to_value(activity.derived_state()).expect("serialises")
}

#[test]
fn a_stop_shows_its_kind_until_the_next_turn_event() {
    for (next, expected) in [
        (ev("UserPromptSubmit", 30), "working/prompt"),
        (report(30), "working/report"),
        (tool("PreToolUse", "Bash", 30), "working/call"),
        (tool("PreToolUse", QUESTION, 30), "blocked/question"),
        (ev("Stop", 30), "your_turn/finished"),
        (ev("Interrupt", 30), "your_turn/interrupted"),
        (start("resume", 30), "your_turn/started"),
        (ev("SessionEnd", 30), "none"),
    ] {
        let mut activity = after([ev("UserPromptSubmit", 10)]);
        step(
            &mut activity,
            &failed(ErrorKind::RateLimit, 20),
            "your_turn/error",
        );
        assert_eq!(kind(&activity), Some(ErrorKind::RateLimit));

        step(&mut activity, &next, expected);

        assert_eq!(kind(&activity), None, "{expected}");
    }
}

#[test]
fn a_stop_that_names_no_kind_shows_none() {
    let mut activity = after([ev("UserPromptSubmit", 10), ev("StopFailure", 20)]);
    assert_eq!(shown(&activity), "your_turn/error");
    assert_eq!(kind(&activity), None);

    step(
        &mut activity,
        &failed(ErrorKind::BillingError, 30),
        "your_turn/error",
    );
    step(&mut activity, &ev("StopFailure", 40), "your_turn/error");

    assert_eq!(kind(&activity), None);
}

#[test]
fn a_second_stop_brings_its_kind_and_keeps_the_time_of_the_first() {
    let mut activity = after([
        ev("UserPromptSubmit", 10),
        failed(ErrorKind::ServerError, 20),
    ]);

    assert!(activity.apply(&failed(ErrorKind::RateLimit, 30)));

    assert_eq!(kind(&activity), Some(ErrorKind::RateLimit));
    assert_eq!(since(&activity), at(20));
    assert!(!activity.apply(&failed(ErrorKind::RateLimit, 40)));
}

#[test]
fn a_kind_on_any_other_event_is_not_shown() {
    for (event, expected) in [
        (ev("Stop", 20), "your_turn/finished"),
        (ev("Interrupt", 20), "your_turn/interrupted"),
        (ev("UserPromptSubmit", 20), "working/prompt"),
    ] {
        let mut activity = after([ev("UserPromptSubmit", 10)]);
        let event = SessionEvent {
            error_kind: Some(ErrorKind::RateLimit),
            ..event
        };

        step(&mut activity, &event, expected);

        assert_eq!(kind(&activity), None, "{expected}");
    }
}

#[test]
fn a_subagents_stop_sets_neither_a_stop_nor_a_kind_on_the_session() {
    let subagents = || of("a", failed(ErrorKind::RateLimit, 30));

    let mut working = after([ev("UserPromptSubmit", 10)]);
    step(&mut working, &subagents(), "working/prompt");
    assert_eq!(kind(&working), None);

    let mut stopped = after([
        ev("UserPromptSubmit", 10),
        failed(ErrorKind::ServerError, 20),
    ]);
    step(&mut stopped, &subagents(), "your_turn/error");
    assert_eq!(kind(&stopped), Some(ErrorKind::ServerError));
}

#[test]
fn a_stop_beneath_a_dialog_shows_its_kind_once_the_dialog_closes() {
    let mut activity = after([
        ev("UserPromptSubmit", 10),
        of("a", tool("PermissionRequest", "Bash", 20)),
    ]);

    step(
        &mut activity,
        &failed(ErrorKind::RateLimit, 30),
        "blocked/permission",
    );
    assert_eq!(kind(&activity), None);

    step(
        &mut activity,
        &of("a", tool("PreToolUse", "Bash", 40)),
        "your_turn/error",
    );
    assert_eq!(kind(&activity), Some(ErrorKind::RateLimit));
}

#[test]
fn a_kind_is_stored_by_its_name_and_outlasts_a_restart() {
    for error_kind in ErrorKind::ALL {
        let activity = after([ev("UserPromptSubmit", 10), failed(error_kind, 20)]);
        assert_eq!(
            stored(&activity),
            json!({
                "state": "your_turn",
                "reason": "error",
                "errorKind": error_kind.as_str(),
                "since": "2025-12-15T07:05:45.020Z",
                "turnStartedAt": "2025-12-15T07:05:45.010Z",
            })
        );

        let mut restored = SessionActivity::from_stored(&stored(&activity));
        assert_eq!(restored.derived_state(), activity.derived_state());

        // Any event has the state derived anew, here one that leaves it as it is.
        step(
            &mut restored,
            &of("a", tool("PreToolUse", "Read", 30)),
            "your_turn/error",
        );
        assert_eq!(kind(&restored), Some(error_kind));

        step(&mut restored, &ev("UserPromptSubmit", 40), "working/prompt");
        assert_eq!(kind(&restored), None);
    }
}

#[test]
fn a_stored_stop_without_a_readable_kind_reads_as_one_without() {
    let without = json!({
        "state": "your_turn",
        "reason": "error",
        "since": "2025-12-15T07:05:45.020Z",
        "turnStartedAt": "2025-12-15T07:05:45.010Z",
    });
    let activity = SessionActivity::from_stored(&without);
    assert_eq!(shown(&activity), "your_turn/error");
    assert_eq!(since(&activity), at(20));
    assert_eq!(stored(&activity), without);

    for value in [
        json!(null),
        json!("later_kind"),
        json!(""),
        json!(7),
        json!(["rate_limit"]),
    ] {
        let mut state = without.clone();
        state["errorKind"] = value.clone();

        let activity = SessionActivity::from_stored(&state);

        assert_eq!(stored(&activity), without, "{value}");
    }
}

#[test]
fn a_stored_kind_beside_another_condition_is_dropped() {
    let activity = SessionActivity::from_stored(&json!({
        "state": "your_turn",
        "reason": "finished",
        "errorKind": "rate_limit",
        "since": "2025-12-15T07:05:45.020Z",
    }));

    assert_eq!(shown(&activity), "your_turn/finished");
    assert_eq!(kind(&activity), None);
}

#[test]
fn a_member_a_reader_does_not_know_leaves_the_rest_of_the_state_readable() {
    let activity = SessionActivity::from_stored(&json!({
        "state": "your_turn",
        "reason": "error",
        "errorKind": "rate_limit",
        "laterMember": "anything",
        "since": "2025-12-15T07:05:45.020Z",
    }));

    assert_eq!(shown(&activity), "your_turn/error");
    assert_eq!(kind(&activity), Some(ErrorKind::RateLimit));
    assert_eq!(since(&activity), at(20));
}
