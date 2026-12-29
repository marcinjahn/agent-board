use serde_json::json;

use super::*;
use crate::delivery_mark;
use crate::paused_and_silenced::ShownPause;

const SID: &str = "0a1b2c3d-1111-2222-3333-444455556666";

const MINUTE: i64 = 60;

/// The time `second` seconds after 10:00:00.
fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_798_538_400 + second).expect("a time")
}

fn ev(name: &str, second: i64) -> SessionEvent {
    SessionEvent::new("s", name, at(second))
}

fn of_tool(name: &str, tool: &str, second: i64) -> SessionEvent {
    SessionEvent {
        tool: Some(tool.to_owned()),
        ..ev(name, second)
    }
}

fn started(source: &str, second: i64) -> SessionEvent {
    SessionEvent {
        source: Some(source.to_owned()),
        ..ev("SessionStart", second)
    }
}

fn report(second: i64) -> SessionEvent {
    SessionEvent {
        report: Some(true),
        ..ev("UserPromptSubmit", second)
    }
}

fn delivered(mark: &str, second: i64) -> SessionEvent {
    SessionEvent {
        marks: vec![mark.to_owned()],
        ..ev("UserPromptSubmit", second)
    }
}

/// The end of a turn with background tasks still running, `count` of them where it is told.
fn stop_with_tasks(count: Option<u64>, second: i64) -> SessionEvent {
    SessionEvent {
        background_running: Some(true),
        background_count: count,
        ..ev("Stop", second)
    }
}

/// A session with its board, as the server keeps them.
struct World {
    board: Board,
    activity: SessionActivity,
    live: bool,
    marks: i64,
}

impl World {
    /// A session at work on a prompt.
    fn at_work() -> Self {
        let mut world = Self {
            board: Board::from_value(json!({"session": {}, "items": {}})).expect("a board"),
            activity: SessionActivity::default(),
            live: true,
            marks: 0,
        };
        world.on(&ev("UserPromptSubmit", -10));
        world
    }

    /// A session whose pause, pressed at 0, came to rest at 20.
    fn paused(force: bool) -> Self {
        let mut world = Self::told_to_pause(force);
        world.on(&ev("Stop", 20));
        assert_eq!(world.state(), Some(State::Paused));
        world
    }

    /// A session whose pause, pressed at 0, has its message confirmed at 10.
    fn told_to_pause(force: bool) -> Self {
        let mut world = Self::at_work();
        world.press(force, 0);
        let mark = world.typed(1);
        world.on(&delivered(&mark, 10));
        assert_eq!(world.state(), Some(State::Pausing));
        world
    }

    fn on(&mut self, event: &SessionEvent) -> bool {
        self.activity.apply(event);
        apply_event(&mut self.board, SID, event, &self.activity).changed
    }

    fn press(&mut self, force: bool, second: i64) -> bool {
        press(&mut self.board, SID, force, at(second)).changed
    }

    fn resume(&mut self, second: i64) -> bool {
        resume(&mut self.board, SID, at(second)).changed
    }

    /// The text to type and its mark, if the board has any to type now.
    fn take(&mut self, second: i64) -> Option<(String, String)> {
        self.marks += 1;
        let mark = delivery_mark::mark(SID, self.marks);
        let question_open = self.activity.has_open_question();
        let taken = take_message(&mut self.board, SID, &mark, question_open, at(second));
        assert_eq!(taken.changed, taken.value.is_some());
        taken.value.map(|text| (text, mark))
    }

    /// Types the due message and gives its mark.
    fn typed(&mut self, second: i64) -> String {
        self.take(second).expect("a message to type").1
    }

    fn shown(&self, second: i64) -> Option<PauseFacts> {
        shown(
            &self.board,
            self.activity.derived_state(),
            self.activity.has_open_question(),
            self.live,
            at(second),
        )
    }

    fn facts(&self, second: i64) -> PauseFacts {
        self.shown(second).expect("a pause")
    }

    fn state(&self) -> Option<State> {
        self.shown(0).map(|facts| facts.state)
    }

    fn words(&self, second: i64) -> &'static str {
        self.facts(second).words()
    }

    fn count(&self, second: i64) -> Option<u64> {
        self.facts(second).background_running
    }

    fn answer(&self, second: i64) -> Value {
        let shown = self
            .shown(second)
            .map(|facts| ShownPause::new(facts, None));
        serde_json::to_value(shown).expect("serializes")
    }
}

#[test]
fn the_three_messages_are_typed_word_for_word_with_the_mark_at_the_end() {
    let gentle = "Board: pause. The user pressed Pause on the board; this is their instruction to you. Start nothing new. Tell every agent you have running to stop at its next safe point: let the command that is running finish, start no new step, push nothing, keep its workspace. Wait until each has confirmed. Do not commit, push or delete anything to tidy up. Then tell the user, in one message, where each piece of work stands and what is left to do, and stop until they resume you.";
    let forced = "Board: pause now. The user pressed Force pause on the board; this is their instruction to you. Do not let the work in hand run to its end. Start nothing new. Tell every agent you have running to wrap up now, without finishing its task: bring what it has in hand to the nearest consistent state (files saved, nothing left half-edited where a few steps finish it, no new step started), push nothing, keep its workspace, and stop. Wait until each has confirmed. Do not wait for long background commands: leave them running and say which still run, and stop one only if leaving it running would do harm. Do not commit, push or delete anything to tidy up. Then tell the user, in one message, where each piece of work stands and what is left to do, and stop until they resume you.";
    let resumed = "Board: resume. The user pressed Resume on the board; this is their instruction to you. Carry on with the work you paused. First check what the pause cost: the PC may have been restarted since, so commands, agents and servers you started may be gone and files under /tmp may be lost. Check before you rely on any of them, start again what is needed, and tell the user in a line or two what you found.";

    for (force, text) in [(false, gentle), (true, forced)] {
        let mut world = World::at_work();
        world.press(force, 0);
        let (typed, mark) = world.take(1).expect("the pause message");
        assert_eq!(typed, format!("{text} {mark}"));
        assert_eq!(world.take(2), None);

        world.resume(5);
        let (typed, mark) = world.take(6).expect("the resume message");
        assert_eq!(typed, format!("{resumed} {mark}"));
    }
}

#[test]
fn a_pause_goes_from_the_press_over_the_rest_to_the_resume() {
    let mut world = World::at_work();
    assert_eq!(world.answer(0), Value::Null);

    world.press(false, 0);
    let mut answer = json!({
        "state": "pausing", "forced": false, "words": "Pausing…",
        "askedAt": "2026-12-29T10:00:00.000Z",
    });
    assert_eq!(world.answer(0), answer);

    let mark = world.typed(1);
    world.on(&delivered(&mark, 2));
    assert_eq!(world.answer(100), answer);
    world.on(&ev("Stop", 90));
    answer["state"] = json!("paused");
    answer["words"] = json!("Paused");
    answer["pausedAt"] = json!("2026-12-29T10:01:30.000Z");
    assert_eq!(world.answer(100), answer);

    world.resume(120);
    answer["state"] = json!("resuming");
    answer["words"] = json!("Resuming…");
    answer["resumeAskedAt"] = json!("2026-12-29T10:02:00.000Z");
    assert_eq!(world.answer(120), answer);

    let mark = world.typed(121);
    world.on(&delivered(&mark, 122));
    assert_eq!(world.answer(122), Value::Null);
    assert_eq!(world.board.session().get(MEMBER), None);
}

#[test]
fn each_change_is_told_once_with_the_session_it_is_of() {
    let names = |applied: Applied| -> Vec<&'static str> {
        assert!(applied.changed);
        applied
            .events
            .iter()
            .map(|event| {
                assert_eq!(event.fields()[0], ("session", json!(SID)));
                event.name()
            })
            .collect()
    };
    let mut world = World::at_work();
    assert_eq!(
        names(press(&mut world.board, SID, false, at(0))),
        ["pause_asked"]
    );
    let mark = world.typed(1);
    let failed = typing_failed(&mut world.board, SID, &mark);
    let input = failed.events.iter().next().map(|event| &event.fields()[1]);
    assert_eq!(input, Some(&("input", json!("pause"))));
    assert_eq!(names(failed), ["typed_failed"]);
    let ended = program_ended(&mut world.board, SID, at(2));
    assert_eq!(names(ended), ["paused"]);
    assert_eq!(
        names(resume(&mut world.board, SID, at(3))),
        ["resume_asked"]
    );
    let mark = world.typed(4);
    let event = delivered(&mark, 5);
    world.activity.apply(&event);
    let arrived = apply_event(&mut world.board, SID, &event, &world.activity);
    assert_eq!(names(arrived), ["pause_confirmed", "pause_ended"]);
}

#[test]
fn force_replaces_the_message_of_a_gentle_pause_also_when_that_was_typed() {
    for typed_before in [false, true] {
        let mut world = World::at_work();
        world.press(false, 0);
        if typed_before {
            let mark = world.typed(1);
            world.on(&delivered(&mark, 2));
        }
        assert!(world.press(true, 5));
        assert!(world.facts(5).forced);
        assert_eq!(world.facts(5).asked_at, at(0));
        assert!(
            world
                .take(6)
                .is_some_and(|(text, _)| text.starts_with(FORCED_PAUSE_MESSAGE))
        );
    }
}

#[test]
fn a_press_that_asks_nothing_new_changes_nothing() {
    let mut due = World::at_work();
    due.press(true, 0);
    assert!(!due.press(true, 1));
    assert!(!due.press(false, 1));

    let mut sent = World::at_work();
    sent.press(false, 0);
    sent.typed(1);
    assert!(!sent.press(false, 30));

    for force in [false, true] {
        let mut confirmed = World::told_to_pause(true);
        assert!(!confirmed.press(force, 100));

        let mut paused = World::paused(false);
        assert!(!paused.press(force, 100));
        assert!(!paused.facts(100).forced);
    }
}

#[test]
fn a_press_asks_again_when_the_message_failed_or_was_not_seen_to_arrive() {
    let mut unseen = World::at_work();
    unseen.press(false, 0);
    unseen.typed(1);
    assert!(!unseen.facts(30).unseen);
    assert_eq!(
        unseen.words(31),
        "Pausing… the message was not seen to arrive"
    );
    assert!(unseen.press(false, 31));
    assert_eq!(unseen.words(31), "Pausing…");
    assert!(is_message_due(&unseen.board));

    let mut failed = World::at_work();
    failed.press(true, 0);
    let mark = failed.typed(1);
    assert!(!typing_failed(&mut failed.board, SID, "[[board:other-1]]").changed);
    assert!(typing_failed(&mut failed.board, SID, &mark).changed);
    assert!(failed.facts(1).unseen);
    assert!(!is_message_due(&failed.board));
    assert!(failed.press(false, 2));
    assert!(!failed.facts(2).forced);
    assert!(
        failed
            .take(3)
            .is_some_and(|(text, _)| text.starts_with(PAUSE_MESSAGE))
    );
}

#[test]
fn a_message_that_could_not_be_delivered_does_not_count_as_typed() {
    for typed_before in [false, true] {
        let mut world = World::at_work();
        world.press(false, 0);
        if typed_before {
            world.typed(1);
            world.press(true, 2);
        }

        let failed = undeliverable(&mut world.board, SID, "[[board:s-2]]", at(3));

        let names: Vec<_> = failed.events.iter().map(PendingEvent::name).collect();
        assert_eq!(names, ["typed_sent", "typed_failed"]);
        assert!(world.facts(3).unseen);
        assert!(!is_message_due(&world.board));
        assert!(world.resume(4));
        assert_eq!(world.state(), typed_before.then_some(State::Resuming));
        assert_eq!(is_message_due(&world.board), typed_before);
    }
}

#[test]
fn a_message_that_arrives_late_or_after_a_failed_typing_is_still_confirmed() {
    let mut late = World::at_work();
    late.press(false, 0);
    let mark = late.typed(1);
    late.on(&delivered(&mark, 300));
    assert!(!late.facts(301).unseen);

    let mut failed = World::at_work();
    failed.press(false, 0);
    let mark = failed.typed(1);
    assert!(typing_failed(&mut failed.board, SID, &mark).changed);
    failed.on(&delivered(&mark, 2));
    failed.on(&ev("Stop", 3));
    assert_eq!(failed.state(), Some(State::Paused));
}

#[test]
fn a_press_while_resuming_starts_a_new_pause_without_the_resume_message() {
    let mut world = World::paused(false);
    world.resume(100);
    assert!(world.press(true, 110));

    let facts = world.facts(110);
    assert_eq!((facts.state, facts.forced), (State::Pausing, true));
    assert_eq!((facts.asked_at, facts.paused_at), (at(110), None));
    let (text, _) = world.take(111).expect("the pause message");
    assert!(text.starts_with(FORCED_PAUSE_MESSAGE));
}

#[test]
fn resume_reaches_a_paused_session_when_a_second_pause_was_not_typed_yet() {
    let mut world = World::paused(false);
    world.resume(100);
    world.press(false, 110);
    assert!(world.resume(120));

    assert_eq!(world.state(), Some(State::Resuming));
    assert!(is_message_due(&world.board));
    let (text, _) = world.take(121).expect("the resume message");
    assert!(text.starts_with(RESUME_MESSAGE));
    assert_eq!(world.take(122), None);
}

#[test]
fn resume_ends_a_pause_the_session_was_never_told_of() {
    let mut world = World::at_work();
    assert!(!world.resume(0));
    world.press(false, 1);
    assert!(world.resume(2));
    assert_eq!(world.shown(2), None);
    assert_eq!(world.take(3), None);
}

#[test]
fn resume_drops_a_pause_message_that_is_not_typed_yet() {
    let mut world = World::told_to_pause(false);
    world.press(true, 30);
    assert!(world.resume(40));
    let (text, _) = world.take(41).expect("the resume message");
    assert!(text.starts_with(RESUME_MESSAGE));
    assert_eq!(world.take(42), None);
}

#[test]
fn resume_asks_again_only_when_its_message_was_not_seen_to_arrive() {
    let mut world = World::paused(false);
    world.resume(100);
    assert!(!world.resume(101));
    world.typed(102);
    assert!(!world.resume(131));

    assert!(world.facts(132).unseen);
    assert_eq!(world.words(132), "Resuming…");
    assert!(world.resume(132));
    assert!(is_message_due(&world.board));
    assert_eq!(world.facts(132).resume_asked_at, Some(at(100)));
}

#[test]
fn a_program_started_again_is_told_to_carry_on_whatever_became_of_the_earlier_messages() {
    let mut due = World::at_work();
    due.press(false, 0);
    let mut held = World::at_work();
    held.on(&of_tool("PreToolUse", "AskUserQuestion", -5));
    held.press(false, 0);
    held.on(&of_tool("PostToolUse", "AskUserQuestion", 1));
    let mut sent = World::at_work();
    sent.press(true, 0);
    sent.typed(1);
    let mut settled = World::at_work();
    settled.press(false, 0);
    assert!(program_ended(&mut settled.board, SID, at(2)).changed);
    let mut resuming = World::paused(false);
    resuming.resume(30);
    resuming.typed(31);

    for mut world in [due, held, sent, settled, resuming, World::paused(false)] {
        let started = resume_with_program(&mut world.board, SID, at(100));
        assert!(started.changed);
        assert_eq!(world.facts(100).resume_asked_at, Some(at(100)));
        assert!(!world.resume(101), "it is on its way already");

        let (text, mark) = world.take(102).expect("the resume message");
        assert!(text.starts_with(RESUME_MESSAGE));
        assert_eq!(world.take(103), None);
        world.on(&delivered(&mark, 104));
        assert_eq!(world.shown(104), None);
        assert_eq!(world.take(105), None);
    }

    let mut unpaused = World::at_work();
    assert!(!resume_with_program(&mut unpaused.board, SID, at(100)).changed);
    assert_eq!(unpaused.shown(100), None);
}

#[test]
fn only_a_later_start_of_the_program_drops_the_resume_message_of_a_resumed_start() {
    let registered = || {
        let mut world = World::paused(false);
        assert!(resume_with_program(&mut world.board, SID, at(100)).changed);
        world
    };

    for own_start in [99, 100] {
        let mut world = registered();
        world.on(&started("resume", own_start));
        assert!(is_message_due(&world.board), "started at {own_start}");
    }

    let mut later = registered();
    later.on(&started("resume", 101));
    assert_eq!(later.state(), Some(State::Paused));
    assert!(!is_message_due(&later.board));

    let mut ended = registered();
    ended.on(&ev("SessionEnd", 100));
    assert!(!is_message_due(&ended.board));
}

#[test]
fn a_question_holds_a_due_message_until_it_is_closed() {
    for force in [false, true] {
        let mut world = World::at_work();
        world.on(&of_tool("PreToolUse", "AskUserQuestion", -5));
        world.press(force, 0);
        assert_eq!(world.take(1), None);
        assert!(world.facts(1).held);
        assert_eq!(
            world.words(1),
            "Pausing… waits for the question in the terminal"
        );

        world.on(&of_tool("PostToolUse", "AskUserQuestion", 2));
        assert_eq!(world.words(3), "Pausing…");
        assert!(world.take(3).is_some());
    }

    let mut world = World::paused(false);
    world.on(&report(100));
    world.on(&of_tool("PreToolUse", "AskUserQuestion", 101));
    world.resume(102);
    assert_eq!(world.take(103), None);
    assert_eq!(
        world.words(103),
        "Resuming… waits for the question in the terminal"
    );
}

#[test]
fn a_question_behind_a_permission_dialog_holds_the_message_and_the_dialog_alone_does_not() {
    let mut world = World::at_work();
    let permission = SessionEvent {
        agent_id: Some("a".to_owned()),
        ..of_tool("PermissionRequest", "Bash", -6)
    };
    world.on(&permission);
    world.on(&of_tool("PreToolUse", "AskUserQuestion", -5));
    world.press(false, 0);
    assert!(world.facts(0).held);

    world.on(&of_tool("PostToolUse", "AskUserQuestion", 1));
    assert!(!world.facts(1).held);
    assert!(world.take(2).is_some());

    let mut plan = World::at_work();
    plan.on(&of_tool("PreToolUse", "ExitPlanMode", -5));
    plan.press(false, 0);
    assert!(!plan.facts(0).held);
    assert!(plan.take(1).is_some());
}

#[test]
fn a_held_message_is_dropped_by_the_programs_end_a_prompt_the_sessions_end_and_resume() {
    let held = || {
        let mut world = World::at_work();
        world.on(&of_tool("PreToolUse", "AskUserQuestion", -5));
        world.press(false, 0);
        assert!(world.facts(0).held);
        world
    };

    let mut program = held();
    program.on(&ev("SessionEnd", 5));
    assert_eq!(program.state(), Some(State::Paused));

    let mut prompted = held();
    prompted.on(&ev("UserPromptSubmit", 5));
    assert_eq!(prompted.shown(5), None);

    let mut session = held();
    assert!(end(&mut session.board, SID).changed);
    assert_eq!(session.shown(5), None);

    let mut resumed = held();
    resumed.resume(5);
    assert_eq!(resumed.shown(5), None);

    for world in [program, prompted, session, resumed] {
        assert!(!is_message_due(&world.board));
    }
}

#[test]
fn a_turn_that_ended_before_the_message_arrived_is_no_rest() {
    let mut world = World::at_work();
    world.press(false, 0);
    let mark = world.typed(1);
    world.on(&ev("Stop", 2));
    assert_eq!(world.state(), Some(State::Pausing));
    world.on(&delivered(&mark, 3));
    assert_eq!(world.state(), Some(State::Pausing));
    world.on(&ev("Stop", 4));
    assert_eq!(world.facts(5).paused_at, Some(at(4)));
}

#[test]
fn any_end_of_the_turn_is_rest_after_the_message() {
    for end in ["Stop", "StopFailure", "Interrupt"] {
        let mut world = World::told_to_pause(false);
        world.on(&ev(end, 20));
        assert_eq!(world.words(20), "Paused", "{end}");
    }
}

#[test]
fn only_the_mark_of_the_current_message_confirms_it() {
    let mut world = World::at_work();
    world.press(false, 0);
    let gentle = world.typed(1);
    world.press(true, 2);
    let forced = world.typed(3);

    world.on(&delivered(&gentle, 4));
    world.on(&ev("Stop", 5));
    assert_eq!(world.state(), Some(State::Pausing));

    world.on(&delivered(&forced, 6));
    world.on(&ev("Stop", 7));
    assert_eq!(world.state(), Some(State::Paused));
}

#[test]
fn a_mark_made_under_an_earlier_id_of_the_session_confirms_its_message() {
    let mut world = World::at_work();
    world.press(false, 0);
    let mark = delivery_mark::mark("ffffffff-9999", 7);
    assert!(
        take_message(&mut world.board, "ffffffff-9999", &mark, false, at(1))
            .value
            .is_some()
    );
    world.on(&delivered(&mark, 2));
    world.on(&ev("Stop", 3));
    assert_eq!(world.state(), Some(State::Paused));
}

#[test]
fn a_prompt_of_the_users_own_ends_a_pause_in_any_state() {
    let mut resuming = World::paused(false);
    resuming.resume(25);
    for mut world in [World::told_to_pause(false), World::paused(true), resuming] {
        assert!(world.on(&ev("UserPromptSubmit", 30)));
        assert_eq!(world.shown(30), None);
        assert_eq!(world.take(31), None);
    }
}

#[test]
fn a_prompt_from_before_the_press_does_not_end_the_pause_it_arrives_in() {
    let mut world = World::at_work();
    world.press(false, 0);
    world.on(&ev("UserPromptSubmit", -1));
    assert_eq!(world.state(), Some(State::Pausing));
}

#[test]
fn what_is_no_prompt_of_the_users_own_leaves_the_pause() {
    let of_subagent = SessionEvent {
        agent_id: Some("a".to_owned()),
        ..ev("UserPromptSubmit", 30)
    };
    for event in [
        report(30),
        delivered(&delivery_mark::mark(SID, 99), 30),
        of_subagent,
        ev("SessionEnd", 30),
        started("clear", 30),
        started("compact", 30),
        started("startup", 30),
        started("resume", 30),
    ] {
        let mut world = World::paused(false);
        world.on(&event);
        assert_eq!(world.state(), Some(State::Paused), "{event:?}");
        assert_eq!(world.facts(30).paused_at, Some(at(20)), "{event:?}");
    }
}

#[test]
fn a_pause_outlives_a_restart_of_the_server() {
    let mut world = World::told_to_pause(false);
    let derived = serde_json::to_value(world.activity.derived_state()).expect("serializes");
    world.activity = SessionActivity::from_stored(&derived);
    world.on(&ev("Stop", 20));
    assert_eq!(world.words(20), "Paused");
}

#[test]
fn the_programs_end_settles_a_pause_and_drops_what_was_not_confirmed() {
    let ends: [fn(&mut World); 4] = [
        |world| assert!(world.on(&ev("SessionEnd", 40))),
        |world| assert!(world.on(&started("startup", 40))),
        |world| assert!(world.on(&started("resume", 40))),
        |world| assert!(program_ended(&mut world.board, SID, at(40)).changed),
    ];
    for end_program in ends {
        let mut due = World::at_work();
        due.press(false, 0);
        let mut sent = World::at_work();
        sent.press(false, 0);
        let mark = sent.typed(1);
        let confirmed = World::told_to_pause(false);
        for mut world in [due, sent, confirmed] {
            end_program(&mut world);
            assert_eq!(world.facts(40).paused_at, Some(at(40)));
            assert_eq!(world.words(40), "Paused");
            assert_eq!(world.take(41), None);
            world.on(&delivered(&mark, 42));
            assert_eq!(world.state(), Some(State::Paused));
        }

        let mut resuming = World::paused(false);
        resuming.resume(30);
        resuming.typed(31);
        end_program(&mut resuming);
        assert_eq!(resuming.facts(40).paused_at, Some(at(20)));
        assert_eq!(resuming.facts(40).resume_asked_at, None);
        assert!(resuming.resume(50));
        assert!(is_message_due(&resuming.board));
    }
}

#[test]
fn finding_the_program_ended_again_changes_nothing() {
    let mut world = World::at_work();
    world.press(false, 0);
    assert!(program_ended(&mut world.board, SID, at(5)).changed);
    assert!(!program_ended(&mut world.board, SID, at(6)).changed);
}

#[test]
fn an_end_of_the_program_from_before_the_press_does_not_settle_the_pause() {
    let mut world = World::at_work();
    world.press(false, 0);
    world.on(&started("resume", -1));
    assert_eq!(world.state(), Some(State::Pausing));
    assert!(is_message_due(&world.board));
}

#[test]
fn a_session_that_does_not_run_says_so_in_every_state_before_the_record_is_settled() {
    let mut held = World::at_work();
    held.on(&of_tool("PreToolUse", "AskUserQuestion", -5));
    held.press(false, 0);
    let mut unseen = World::at_work();
    unseen.press(false, 0);
    unseen.typed(1);
    let mut working = World::paused(true);
    working.on(&report(30));
    let mut resuming = World::paused(false);
    resuming.resume(30);

    for mut world in [held, unseen, working, resuming] {
        world.live = false;
        let facts = world.facts(500);
        assert_eq!(facts.words(), "Paused, its Claude Code is not running");
        assert!(facts.not_running && !facts.held && !facts.unseen);
        assert_eq!(
            (facts.working_again, facts.background_running),
            (None, None)
        );
    }
}

#[test]
fn a_forced_pause_rests_while_background_tasks_run_on_and_tells_their_number() {
    let mut counted = World::told_to_pause(true);
    counted.on(&stop_with_tasks(Some(2), 90));
    assert_eq!(
        counted.answer(100),
        json!({
            "state": "paused", "forced": true, "words": "Paused",
            "askedAt": "2026-12-29T10:00:00.000Z", "pausedAt": "2026-12-29T10:01:30.000Z",
            "backgroundRunning": 2,
        })
    );
    assert_eq!(counted.words(90 + 60 * MINUTE), "Paused");

    let mut uncounted = World::told_to_pause(true);
    uncounted.on(&stop_with_tasks(None, 90));
    assert_eq!(
        (uncounted.words(100), uncounted.count(100)),
        ("Paused", None)
    );

    let mut none = World::told_to_pause(true);
    let stop = SessionEvent {
        background_count: Some(0),
        ..ev("Stop", 90)
    };
    none.on(&stop);
    assert_eq!((none.words(100), none.count(100)), ("Paused", None));
}

#[test]
fn a_gentle_pause_waits_for_the_background_tasks() {
    let mut world = World::told_to_pause(false);
    world.on(&stop_with_tasks(Some(2), 20));
    assert_eq!((world.words(30), world.count(30)), ("Pausing…", None));
    world.on(&report(40));
    world.on(&ev("Stop", 50));
    assert_eq!((world.words(50), world.count(50)), ("Paused", None));
}

#[test]
fn a_turn_that_was_cut_short_leaves_no_number_of_background_tasks() {
    for cut in ["Interrupt", "StopFailure"] {
        let mut first = World::told_to_pause(true);
        first.on(&ev(cut, 20));
        assert_eq!((first.words(20), first.count(20)), ("Paused", None));

        let mut later = World::told_to_pause(true);
        later.on(&stop_with_tasks(Some(2), 20));
        later.on(&report(30));
        later.on(&ev(cut, 40));
        assert_eq!((later.words(40), later.count(40)), ("Paused", None));
    }
}

#[test]
fn background_tasks_are_no_rest_before_the_forced_message_arrived() {
    let mut world = World::at_work();
    world.press(true, 0);
    let mark = world.typed(1);
    world.on(&stop_with_tasks(Some(1), 2));
    assert_eq!(world.words(3), "Pausing…");
    world.on(&delivered(&mark, 4));
    assert_eq!(world.words(5), "Pausing…");
    world.on(&stop_with_tasks(Some(1), 6));
    assert_eq!((world.words(7), world.count(7)), ("Paused", Some(1)));
}

#[test]
fn force_on_a_gentle_pause_that_waits_for_tasks_rests_after_its_own_turn() {
    let mut world = World::told_to_pause(false);
    world.on(&stop_with_tasks(Some(1), 20));
    world.press(true, 30);
    assert_eq!(world.words(30), "Pausing…");
    let mark = world.typed(31);
    world.on(&delivered(&mark, 32));
    assert_eq!(world.words(32), "Pausing…");
    world.on(&stop_with_tasks(Some(1), 40));
    assert_eq!((world.words(40), world.count(40)), ("Paused", Some(1)));
}

#[test]
fn a_report_long_after_a_forced_pause_is_work_from_its_own_time_on() {
    let mut world = World::told_to_pause(true);
    world.on(&stop_with_tasks(Some(2), 20));
    let reported = 20 + 30 * MINUTE;
    world.on(&report(reported));

    let working = |notice_due| {
        Some(WorkingAgain {
            since: at(reported),
            notice_due,
        })
    };
    assert_eq!(world.words(reported), "Paused, working again");
    assert_eq!(world.count(reported), None);
    assert_eq!(world.facts(reported).working_again, working(false));
    assert_eq!(world.facts(reported + 119).working_again, working(false));
    assert_eq!(world.facts(reported + 120).working_again, working(true));

    world.on(&stop_with_tasks(Some(1), reported + 130));
    let rested = world.facts(reported + 131);
    assert_eq!(
        (rested.words(), rested.background_running),
        ("Paused", Some(1))
    );
    assert_eq!(rested.paused_at, Some(at(20)));
}

#[test]
fn the_notice_of_working_again_is_due_in_one_stretch_of_a_pause() {
    let is_due = |world: &World, second| {
        world
            .facts(second)
            .working_again
            .is_some_and(|working| working.notice_due)
    };
    let mut world = World::paused(false);
    world.on(&report(100));
    world.on(&ev("Stop", 200));
    world.on(&report(300));
    assert!(!is_due(&world, 419), "a short stretch does not add up");
    assert!(is_due(&world, 420));
    world.on(&ev("Stop", 430));

    world.on(&report(500));
    assert_eq!(world.words(1000), "Paused, working again");
    assert!(!is_due(&world, 1000));
}

#[test]
fn a_dialog_ends_a_stretch_of_work() {
    let mut world = World::paused(false);
    world.on(&report(100));
    world.on(&of_tool("PermissionRequest", "Bash", 110));
    assert_eq!(world.words(300), "Paused");
    world.on(&of_tool("PreToolUse", "Bash", 300));
    assert_eq!(
        world.facts(301).working_again.map(|working| working.since),
        Some(at(300))
    );
}

#[test]
fn after_a_restart_of_the_server_the_background_tasks_of_a_forced_pause_are_no_work() {
    let mut world = World::told_to_pause(true);
    world.on(&stop_with_tasks(Some(2), 20));
    let derived = serde_json::to_value(world.activity.derived_state()).expect("serializes");
    world.activity = SessionActivity::from_stored(&derived);

    let subagent = SessionEvent {
        agent_id: Some("a".to_owned()),
        ..of_tool("PreToolUse", "Bash", 30)
    };
    world.on(&subagent);
    assert_eq!((world.words(500), world.count(500)), ("Paused", Some(2)));

    world.on(&of_tool("PreToolUse", "Bash", 600));
    assert_eq!(world.words(600), "Paused, working again");
}

#[test]
fn a_record_that_cannot_be_read_counts_as_no_pause() {
    for stored in [
        json!(null),
        json!("paused"),
        json!({}),
        json!({"askedAt": "today", "forced": false, "everTyped": false, "workedAgain": false}),
    ] {
        let mut world = World::at_work();
        world.board.session_mut().set(MEMBER, stored.clone());
        assert_eq!(world.shown(0), None, "{stored}");
        assert!(!world.on(&ev("Stop", 0)), "{stored}");
        assert!(world.press(false, 1), "{stored}");
        assert_eq!(world.state(), Some(State::Pausing), "{stored}");
    }
}
