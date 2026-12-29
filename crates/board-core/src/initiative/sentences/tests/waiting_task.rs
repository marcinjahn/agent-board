//! What the row of a task shows that waits or could start, and that neither its phase nor its
//! timeline goes by what the row shows instead of the task's own sentence.

use super::agents_at_work::{after, begin, end, enters, event, worked};
use super::*;
use crate::task_activity::Timeline;

const VOTE: &str = "Waits for the vote on the shelves";
const VOTE_SHOWN: &str = "Waits for the vote on the shelves\u{a0}·\u{a0}since 13:30";
const PERMISSION: &str = "waits for you: a permission in the terminal";

/// `time` of the day the plan is told on, at 12:00, which is 14:00 in the zone of the session.
fn today(time: &str) -> String {
    format!("2026-03-02T{time}Z")
}

/// A phase in progress with `tasks` and with `fields` of its own.
fn phase_with(fields: &Value, tasks: &Value) -> Value {
    let mut phases = in_progress(tasks);
    let phase = phases[0].as_object_mut().unwrap();
    phase.extend(fields.as_object().unwrap().clone());
    phases
}

/// A phase in progress that says since 11:30 that it waits for a vote.
fn voting(tasks: &Value) -> Value {
    phase_with(
        &json!({"now": {"text": VOTE, "since": today("11:30:00")}}),
        tasks,
    )
}

/// A phase in progress since `time`.
fn started(time: &str, tasks: &Value) -> Value {
    phase_with(&json!({"startedAt": today(time)}), tasks)
}

fn item(task: Option<&str>, title: &str) -> OpenItem {
    OpenItem {
        phase: "9".to_owned(),
        task: task.map(str::to_owned),
        title: title.to_owned(),
    }
}

fn asking(session: SessionFacts, items: &[OpenItem]) -> SessionFacts {
    SessionFacts {
        open_items: items.to_vec(),
        ..session
    }
}

fn in_condition(condition: Option<Condition>) -> SessionFacts {
    SessionFacts {
        condition,
        ..working()
    }
}

#[track_caller]
fn assert_rows(phases: &Value, session: &SessionFacts, expected: &[(&str, &str)]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|(text, mark)| says(text, mark))
        .collect();
    let rows = task_sentences(phases, session, &nothing_known());
    assert_eq!(rows, expected, "{phases}");
}

mod now_line {
    use super::*;

    #[test]
    fn it_is_shown_on_the_first_ready_task_only() {
        let phases = voting(&json!([
            {"id": 1, "status": "completed", "completedAt": today("11:00:00")},
            {"id": 2, "status": "pending", "blockedBy": [3]},
            {"id": 3, "status": "pending", "blockedBy": [1]},
            {"id": 4, "status": "pending", "blockedBy": [1]},
        ]));
        for (session, second) in [
            (working(), "ready since 13:00"),
            (
                ended(),
                "ready since 13:00\u{a0}·\u{a0}its session has ended",
            ),
        ] {
            assert_rows(
                &phases,
                &session,
                &[
                    ("done", "done"),
                    ("waiting for Task 3", "waiting"),
                    (VOTE_SHOWN, "waiting"),
                    (second, "open"),
                ],
            );
        }
    }

    #[test]
    fn it_is_shown_on_every_task_in_progress_and_then_on_no_ready_one() {
        let phases = voting(&json!([
            {"id": 1, "status": "pending"},
            {"id": 2, "status": "in_progress"},
            {"id": 3, "status": "in_progress"},
        ]));
        let session = after(&phases, &worked("a", 2, "11:20:00"));
        assert_rows(
            &phases,
            &session,
            &[
                ("ready", "open"),
                (VOTE_SHOWN, "waiting"),
                (VOTE_SHOWN, "waiting"),
            ],
        );
    }

    #[test]
    fn it_is_not_shown_once_it_does_not_hold() {
        let ready = json!({"id": 1, "status": "pending"});
        let same_second = json!([
            ready, {"id": 2, "status": "completed", "startedAt": today("11:30:00")},
        ]);
        assert_rows(
            &voting(&same_second),
            &working(),
            &[("ready", "open"), ("done", "done")],
        );

        let ahead = phase_with(
            &json!({"now": {"text": VOTE, "since": today("12:00:01")}}),
            &json!([ready]),
        );
        assert_rows(&ahead, &working(), &[("ready", "open")]);

        let phases = voting(&json!([{"id": 1, "status": "in_progress"}]));
        let session = after(&phases, &worked("a", 1, "11:55:00"));
        assert_rows(&phases, &session, &[("used Bash", "running")]);
    }

    #[test]
    fn checks_that_are_not_green_come_before_it() {
        let mut phases = voting(&json!([
            {"id": 1, "type": "delivery", "status": "in_progress"},
        ]));
        phases[0]["commitUrl"] = COMMIT.into();
        for (checks, text, mark) in [
            (Checks::Failing, "CI failed", "warn"),
            (Checks::Passing, VOTE_SHOWN, "waiting"),
        ] {
            let rows = task_sentences(&phases, &working(), &commit(checks));
            assert_eq!(rows, [says(text, mark)]);
        }
    }

    #[test]
    fn a_ready_task_of_the_user_takes_it_from_the_others_only_when_it_comes_first() {
        let user_task = json!({"id": 1, "type": "user", "status": "pending"});
        let ready = json!({"id": 2, "status": "pending"});
        let asks = ("waits for you", "waiting");
        assert_rows(
            &voting(&json!([user_task, ready])),
            &working(),
            &[asks, ("ready", "open")],
        );
        assert_rows(
            &voting(&json!([ready, user_task])),
            &working(),
            &[(VOTE_SHOWN, "waiting"), asks],
        );
    }

    #[test]
    fn its_text_is_trimmed_and_loses_one_full_stop() {
        for (text, shown) in [
            (" Waits for the paint. ", "Waits for the paint"),
            ("Waits for the paint..", "Waits for the paint."),
            ("waits for you to paint", "waits for you to paint"),
        ] {
            let line = json!({"now": {"text": text, "since": today("11:30:00")}});
            let phases = phase_with(&line, &json!([{"id": 1, "status": "pending"}]));
            let shown = format!("{shown}\u{a0}·\u{a0}since 13:30");
            assert_rows(&phases, &working(), &[(&shown, "waiting")]);
        }
    }

    #[test]
    fn one_of_another_day_has_its_date() {
        let line = json!({"now": {"text": VOTE, "since": "2026-03-01T11:30:00Z"}});
        let phases = phase_with(&line, &json!([{"id": 1, "status": "pending"}]));
        let shown = format!("{VOTE}\u{a0}·\u{a0}since 2026-03-01 13:30");
        assert_rows(&phases, &working(), &[(&shown, "waiting")]);
    }

    #[test]
    fn a_phase_that_is_not_in_progress_does_not_show_it() {
        let mut phases = voting(&json!([
            {"id": 1, "status": "in_progress"}, {"id": 2, "status": "pending"},
        ]));
        for status in ["pending", "completed", "on_hold"] {
            phases[0]["status"] = status.into();
            assert_rows(
                &phases,
                &working(),
                &[("in progress", "running"), ("not started", "open")],
            );
        }
    }

    #[test]
    fn the_stamp_changes_once_it_does_not_hold() {
        let stamp = |changed_at: &str| {
            let phases = json!([
                {"id": 9, "status": "in_progress", "problem": "TASKS.json is missing",
                    "now": {"text": VOTE, "since": today("11:30:00")},
                    "tasks": [{"id": 1, "status": "in_progress"}]},
            ]);
            let session = after(&phases, &worked("a", 1, changed_at));
            let told = told(&phases, &session, &nothing_known());
            assert_eq!(told["phases"][0]["says"]["text"], "TASKS.json is missing");
            told["stamp"].clone()
        };
        assert_eq!(stamp("11:20:00"), stamp("11:21:00"));
        assert_ne!(stamp("11:20:00"), stamp("11:55:00"));
    }
}

mod open_item {
    use super::*;

    #[test]
    fn one_that_names_the_task_is_shown_whole_and_before_the_line() {
        let title = "Choose the drawers ".repeat(20);
        let shown = format!("waits for you: {title}");
        for status in ["pending", "in_progress"] {
            let phases = voting(&json!([{"id": 1, "status": status}]));
            for session in [working(), idle(), ended()] {
                let session = asking(session, &[item(Some("1"), &title)]);
                assert_rows(&phases, &session, &[(&shown, "waiting")]);
            }
        }
    }

    #[test]
    fn of_several_the_first_is_shown() {
        let phases = in_progress(&json!([{"id": 1, "status": "pending"}]));
        let items = [
            item(None, "Name the library"),
            item(Some("1"), "Choose the drawers"),
            item(Some("1"), "Choose the cards"),
        ];
        assert_rows(
            &phases,
            &asking(working(), &items),
            &[("waits for you: Choose the drawers", "waiting")],
        );
    }

    #[test]
    fn one_that_does_not_name_a_task_that_can_go_on_is_not_shown() {
        let tasks = json!([
            {"id": 1, "status": "in_progress"},
            {"id": 2, "status": "pending", "blockedBy": [1]},
            {"id": 3, "status": "pending"},
            {"id": 4, "status": "on_hold"},
        ]);
        let expected = [
            ("in progress", "running"),
            ("waiting for Task 1", "waiting"),
            ("ready", "open"),
            ("on hold", "other"),
        ];
        let mut of_another_phase = item(Some("3"), "Choose");
        of_another_phase.phase = "8".to_owned();
        let items = [
            item(None, "Choose"),
            item(Some("2"), "Choose"),
            item(Some("4"), "Choose"),
            of_another_phase,
        ];
        assert_rows(&in_progress(&tasks), &asking(working(), &items), &expected);
    }

    #[test]
    fn one_that_was_handed_back_is_not_shown() {
        let phases = in_progress(&json!([{"id": 1, "status": "pending"}]));
        let session = SessionFacts {
            handed_back: vec![HandedBackItem {
                phase: "9".to_owned(),
                task: "1".to_owned(),
                act: UserAct::Answered,
                is_open: true,
            }],
            ..working()
        };
        assert_rows(&phases, &session, &[("ready", "open")]);
    }

    #[test]
    fn a_phase_that_is_not_in_progress_does_not_show_it() {
        let phases = json!([
            {"id": 9, "status": "pending", "tasks": [{"id": 1, "status": "pending"}]},
        ]);
        let session = asking(working(), &[item(Some("1"), "Choose")]);
        assert_rows(&phases, &session, &[("not started", "open")]);
    }
}

#[test]
fn a_permission_dialog_comes_before_an_open_item_and_the_line() {
    let phases = voting(&json!([{"id": 1, "status": "in_progress"}]));
    let mut events = worked("a", 1, "11:20:00");
    let asks = json!({"tool": "Bash"});
    events.push(event("PermissionRequest", "a", "11:25:00", asks));
    let session = asking(after(&phases, &events), &[item(Some("1"), "Choose")]);
    assert_rows(&phases, &session, &[(PERMISSION, "waiting")]);
}

mod ready {
    use super::*;

    /// What a task says that is blocked by all of `blockers`, in a phase that started at 11:52.
    fn last_row(blockers: &Value, session: &SessionFacts) -> Value {
        let mut tasks = blockers.as_array().unwrap().clone();
        let ids: Vec<_> = tasks.iter().map(|task| task["id"].clone()).collect();
        tasks.push(json!({"id": 9, "status": "pending", "blockedBy": ids}));
        let phases = started("11:52:00", &json!(tasks));
        let mut rows = task_sentences(&phases, session, &nothing_known());
        rows.pop().unwrap()
    }

    #[test]
    fn it_is_so_since_its_last_blocker_ended_or_else_since_the_phase_started() {
        let done = |id: u32, at: &str| json!({"id": id, "status": "completed", "completedAt": at});
        let dropped = json!({"id": 3, "status": "dropped", "completedAt": today("11:58:00")});
        let without_a_time = json!({"id": 4, "status": "completed"});
        let first = done(1, &today("11:54:00"));
        for (blockers, text) in [
            (json!([]), "ready since 13:52"),
            (json!([dropped]), "ready since 13:52"),
            (json!([first]), "ready since 13:54"),
            (json!([first, dropped]), "ready since 13:54"),
            (
                json!([done(2, &today("11:56:00")), first]),
                "ready since 13:56",
            ),
            (json!([first, without_a_time]), "ready"),
            (json!([first, done(2, &today("12:00:01"))]), "ready"),
            (json!([first, done(2, "yesterday")]), "ready"),
        ] {
            assert_eq!(last_row(&blockers, &working()), says(text, "open"));
        }
    }

    #[test]
    fn a_start_of_the_phase_that_is_ahead_is_not_told() {
        let phases = started("12:00:01", &json!([{"id": 1, "status": "pending"}]));
        assert_rows(&phases, &working(), &[("ready", "open")]);
    }

    #[test]
    fn it_tells_of_a_session_that_does_not_work() {
        let yesterday = "2026-03-01T11:54:00Z";
        let blockers = [
            json!([]),
            json!([{"id": 1, "status": "completed", "completedAt": yesterday}]),
            json!([{"id": 1, "status": "completed"}]),
        ];
        let since = ["ready since 13:52", "ready since 2026-03-01 13:54", "ready"];
        for (blockers, since) in blockers.iter().zip(since) {
            for (session, stopped) in [
                (idle(), "its session is idle"),
                (ended(), "its session has ended"),
            ] {
                let text = format!("{since}\u{a0}·\u{a0}{stopped}");
                assert_eq!(last_row(blockers, &session), says(&text, "open"));
            }
        }
    }

    #[test]
    fn a_task_of_a_phase_that_cannot_start_it_is_not_started() {
        for (status, blocker) in [("pending", "completed"), ("in_progress", "pending")] {
            let phases = json!([
                {"id": 9, "status": status, "blockedBy": [5], "startedAt": today("11:00:00"),
                    "tasks": [{"id": 1, "status": "pending"}]},
                {"id": 5, "status": blocker},
            ]);
            assert_rows(&phases, &working(), &[("not started", "open")]);
        }
    }
}

mod gap {
    use super::*;

    const UNEXPLAINED: &str = "ready since 13:00, not started; the plan does not say why";
    const PLAIN: &str = "ready since 13:00";

    fn ready_task() -> Value {
        json!({"id": 1, "status": "pending"})
    }

    /// What the first task says beside `others`, in a phase that started an hour ago.
    #[track_caller]
    fn assert_first(others: &[Value], session: &SessionFacts, text: &str) {
        let mut tasks = vec![ready_task()];
        tasks.extend_from_slice(others);
        let phases = started("11:00:00", &json!(tasks));
        let rows = task_sentences(&phases, session, &nothing_known());
        assert_eq!(rows[0], says(text, "open"), "{phases}");
    }

    #[test]
    fn every_ready_task_says_it_after_ten_minutes() {
        let tasks = json!([ready_task(), {"id": 2, "status": "pending"}]);
        for (time, text) in [
            ("11:51:00", "ready since 13:51"),
            (
                "11:50:00",
                "ready since 13:50, not started; the plan does not say why",
            ),
            (
                "11:49:00",
                "ready since 13:49, not started; the plan does not say why",
            ),
        ] {
            let rows = [(text, "open"), (text, "open")];
            assert_rows(&started(time, &tasks), &working(), &rows);
        }
        assert_rows(
            &in_progress(&tasks),
            &working(),
            &[("ready", "open"), ("ready", "open")],
        );
    }

    #[test]
    fn it_counts_from_the_last_change_of_any_task() {
        for status in ["completed", "dropped"] {
            for field in ["startedAt", "completedAt"] {
                for (time, text) in [("11:51:00", PLAIN), ("11:50:00", UNEXPLAINED)] {
                    let mut other = json!({"id": 2, "status": status});
                    other[field] = today(time).into();
                    assert_first(&[other], &working(), text);
                }
            }
        }
    }

    #[test]
    fn another_task_that_explains_it_keeps_it_away() {
        for other in [
            json!({"id": 2, "status": "in_progress"}),
            json!({"id": 2, "type": "user", "status": "pending"}),
            json!({
                "id": 2, "type": "verification", "status": "completed",
                "review": {"outcome": "issues_found"},
            }),
        ] {
            assert_first(&[other], &working(), PLAIN);
        }
        assert_first(
            &[json!({"id": 2, "status": "pending", "blockedBy": [1]})],
            &working(),
            UNEXPLAINED,
        );
    }

    #[test]
    fn a_step_of_the_user_that_is_not_recorded_keeps_it_away() {
        let step = json!({"id": 2, "type": "user", "status": "paused"});
        assert_first(std::slice::from_ref(&step), &working(), UNEXPLAINED);
        let session = SessionFacts {
            handed_back: vec![HandedBackItem {
                phase: "9".to_owned(),
                task: "2".to_owned(),
                act: UserAct::Did,
                is_open: true,
            }],
            ..working()
        };
        assert_first(&[step], &session, PLAIN);
    }

    #[test]
    fn an_open_item_of_the_phase_or_its_line_keeps_it_away() {
        for task in [None, Some("2")] {
            let session = asking(working(), &[item(task, "Choose")]);
            assert_first(&[], &session, PLAIN);
        }
        let mut elsewhere = item(None, "Choose");
        elsewhere.phase = "8".to_owned();
        assert_first(&[], &asking(working(), &[elsewhere]), UNEXPLAINED);

        let mut phases = voting(&json!([ready_task(), {"id": 2, "status": "pending"}]));
        phases[0]["startedAt"] = today("11:00:00").into();
        assert_rows(
            &phases,
            &working(),
            &[(VOTE_SHOWN, "waiting"), (PLAIN, "open")],
        );
    }

    #[test]
    fn it_needs_a_session_at_work() {
        for condition in [None, Some(Condition::Blocked(DialogKind::Question))] {
            assert_first(&[], &in_condition(condition), PLAIN);
        }
        let background = Condition::Working(WorkingReason::Background);
        assert_first(&[], &in_condition(Some(background)), UNEXPLAINED);
        assert_first(
            &[],
            &idle(),
            "ready since 13:00\u{a0}·\u{a0}its session is idle",
        );
    }
}

mod own_sentence {
    use super::*;

    fn drawers() -> Value {
        json!([{"id": 1, "title": "Drawers", "status": "in_progress"}])
    }

    #[test]
    fn the_phase_goes_by_it_under_an_open_item() {
        let phases = in_progress(&drawers());
        let silent: Vec<_> = enters("a", 1, "11:48:00").into();
        let mut calling: Vec<_> = enters("a", 1, "11:48:00").into();
        calling.push(begin("a", "11:54:00", "c", "Bash", Some("Sort the cards")));
        for (events, text, mark) in [
            (silent, "nothing heard for 12\u{a0}min · Drawers", "other"),
            (
                calling,
                "working: Drawers · Sort the cards · 6\u{a0}min",
                "running",
            ),
        ] {
            let session = asking(after(&phases, &events), &[item(Some("1"), "Choose")]);
            assert_rows(&phases, &session, &[("waits for you: Choose", "waiting")]);
            assert_last(&phases, &session, &nothing_known(), text, mark);
        }
    }

    #[test]
    fn the_timeline_goes_by_it_under_the_line() {
        let phases = voting(&drawers());
        let mut events = worked("a", 1, "11:20:00");
        events.push(begin("a", "11:21:00", "c", "Bash", Some("Sort the cards")));
        events.push(end("a", "11:22:00", "c", "Bash"));
        events.push(event("SubagentStop", "a", "11:25:00", json!({})));
        let session = after(&phases, &events);
        assert_rows(&phases, &session, &[(VOTE_SHOWN, "waiting")]);

        let plan = plan_of(&phases);
        let answer = plan
            .told(&session, &nothing_known(), now())
            .task_timeline(&TaskId::new("9", "1"), false, Timeline::default())
            .unwrap();
        let answer = serde_json::to_value(answer).unwrap();
        assert_eq!(
            answer["now"],
            json!({
                "text": "its agent has reported, not recorded yet · 35\u{a0}min",
                "mark": "running",
                "since": today("11:25:00"),
            })
        );
        assert_eq!(
            answer["waitsOn"],
            json!({"kind": "record", "since": today("11:25:00")})
        );
    }
}
