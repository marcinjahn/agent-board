//! The excerpt: which turn's end brings it and how long it is given.

use super::*;

fn finished(text: &str, ms: i64) -> SessionEvent {
    SessionEvent {
        excerpt: Passage::excerpt(text),
        ..ev("Stop", ms)
    }
}

fn excerpt(activity: &SessionActivity) -> Option<String> {
    activity
        .shown_at(at(1000))
        .excerpt
        .map(|text| text.as_str().to_owned())
}

/// A session whose turn finished at 20 with the excerpt "Done."
fn done() -> SessionActivity {
    after([ev("UserPromptSubmit", 10), finished("Done.", 20)])
}

#[test]
fn a_finished_turn_gives_its_excerpt_until_the_turn_moves_on() {
    assert_eq!(excerpt(&done()).as_deref(), Some("Done."));

    for next in [
        ev("UserPromptSubmit", 30),
        report(30),
        tool("PreToolUse", "Bash", 30),
        ev("StopFailure", 30),
        ev("Interrupt", 30),
        start("resume", 30),
        ev("SessionEnd", 30),
        stop_with_background(30),
        ev("Stop", 30),
    ] {
        let mut activity = done();
        activity.apply(&next);
        assert_eq!(excerpt(&activity), None, "after {next:?}");
    }
}

#[test]
fn an_event_that_leaves_the_turn_alone_leaves_the_excerpt() {
    let mut activity = done();
    for event in [
        finished("Older.", 15),
        ev("UserPromptSubmit", 15),
        ev("SessionEnd", 15),
        tool("PreToolUse", "Bash", 20),
        ev("Notification", 30),
        start("compact", 30),
        of("a", tool("PreToolUse", "Bash", 30)),
        of("a", finished("Of a subagent.", 30)),
        of("a", ev("SubagentStop", 30)),
    ] {
        activity.apply(&event);
        assert_eq!(
            excerpt(&activity).as_deref(),
            Some("Done."),
            "after {event:?}"
        );
    }
}

#[test]
fn a_later_finish_brings_its_own_excerpt() {
    let mut activity = done();
    activity.apply(&ev("UserPromptSubmit", 30));
    activity.apply(&finished("Older.", 25));
    assert_eq!(excerpt(&activity), None);

    activity.apply(&finished("Done again.", 40));

    assert_eq!(excerpt(&activity).as_deref(), Some("Done again."));
}

#[test]
fn only_a_turn_that_finished_has_an_excerpt() {
    for end in ["Stop", "StopFailure", "Interrupt"] {
        let event = SessionEvent {
            event: end.to_owned(),
            background_running: Some(end == "Stop"),
            ..finished("Not finished.", 20)
        };
        let mut activity = after([ev("UserPromptSubmit", 10), event]);
        assert_eq!(excerpt(&activity), None, "{end}");

        activity.apply(&of("a", tool("PermissionRequest", "Bash", 30)));
        activity.apply(&of("a", ev("SubagentStop", 40)));
        assert_eq!(excerpt(&activity), None, "{end}");
    }
}

#[test]
fn a_dialog_hides_the_excerpt_while_it_is_open() {
    let mut activity = done();

    activity.apply(&of("a", tool("PermissionRequest", "Bash", 30)));
    assert_eq!(excerpt(&activity), None);

    activity.apply(&of("a", tool("PreToolUse", "Bash", 40)));
    assert_eq!(excerpt(&activity).as_deref(), Some("Done."));
}

#[test]
fn a_restored_turn_has_no_excerpt() {
    assert_eq!(excerpt(&restored("your_turn", "finished")), None);
}
