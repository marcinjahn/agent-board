//! The short form of what a phase says, beside its text and mark. Those of phases whose agents the
//! board knows are asserted in `agents_at_work`.

use super::*;

/// Asserts all that the last of `phases` says.
#[track_caller]
fn assert_short(
    phases: &Value,
    session: &SessionFacts,
    github: &GithubAnswers,
    (text, mark): (&str, &str),
    short: &str,
) {
    let told = told(phases, session, github);
    let last = told["phases"].as_array().unwrap().last().unwrap();
    let expected = json!({"text": text, "mark": mark, "short": short});
    assert_eq!(last["says"], expected, "{phases}");
}

#[test]
fn a_working_phase_has_nothing_to_add() {
    let phases = in_progress(&json!([
        {"id": 1, "title": "Documents", "status": "in_progress"},
        {"id": 2, "title": "Search", "status": "in_progress"},
    ]));
    let says = ("working: Documents and 1 more", "running");
    assert_short(&phases, &working(), &nothing_known(), says, "");
}

#[test]
fn a_completed_phase_adds_only_what_is_odd() {
    let phase = json!([{"id": 1, "status": "completed", "prUrl": PULL_REQUEST}]);
    for (state, text) in [
        (PullRequestState::Open, "done, pull request not merged"),
        (PullRequestState::Closed, "done, pull request closed"),
    ] {
        let github = pull_request(state, Checks::Passing);
        assert_short(&phase, &working(), &github, (text, "done"), text);
    }
    let not_known = "done, state of the pull request not known";
    assert_short(
        &phase,
        &working(),
        &nothing_known(),
        (not_known, "done"),
        not_known,
    );
    let merged = pull_request(PullRequestState::Merged, Checks::Passing);
    assert_short(&phase, &working(), &merged, ("done", "done"), "");
}

#[test]
fn contradictions_problems_and_other_statuses_are_said_in_full() {
    for (phases, text, mark) in [
        (
            json!([{"id": 1, "status": "completed", "tasks": [
                {"id": 13, "status": "pending"}, {"id": 14, "status": "pending"},
            ]}]),
            "marked done, but Tasks 13 and 14 are not",
            "warn",
        ),
        (
            json!([{"id": 1, "status": "pending", "tasks": [{"id": 2, "status": "completed"}]}]),
            "marked not started, but Task 2 is done",
            "warn",
        ),
        (
            json!([{"id": 1, "status": "in_progress", "blockedBy": [2, 3]}]),
            "in progress, but Phases 2 and 3 are not done",
            "warn",
        ),
        (
            json!([{"id": 1, "status": "in_progress", "problem": "TASKS.json is missing"}]),
            "TASKS.json is missing",
            "warn",
        ),
        (
            json!([{"id": 1, "status": "on_hold"}]),
            "on hold",
            "other",
        ),
        (json!([{"id": 1}]), "no status", "other"),
    ] {
        assert_short(&phases, &working(), &nothing_known(), (text, mark), text);
    }
}

/// Starts of a split with the words for a phase that has no tasks since then.
const SPLITS: [(Option<&str>, &str); 3] = [
    (None, "not split into tasks yet"),
    (Some("2026-03-02T11:00:00Z"), "being split into tasks"),
    (
        Some("2026-03-01T11:59:59Z"),
        "its split into tasks is not finished",
    ),
];

#[test]
fn a_phase_in_progress_that_is_not_split_says_how_far_its_split_is() {
    for (since, words) in SPLITS {
        let phases = json!([
            {"id": 9, "status": "in_progress", "tasks": [], "splitStartedAt": since},
        ]);
        let text = format!("in progress, {words}");
        for (session, mark, short) in [
            (working(), "running", words.to_owned()),
            (idle(), "other", format!("{words} · its session is idle")),
            (ended(), "other", format!("{words} · its session has ended")),
        ] {
            assert_short(&phases, &session, &nothing_known(), (&text, mark), &short);
        }
    }
}

#[test]
fn a_pending_phase_tells_of_its_split_once_that_has_begun() {
    for ((since, words), added) in SPLITS.into_iter().zip([
        "",
        " · being split into tasks",
        " · its split into tasks is not finished",
    ]) {
        let phases = |blockers: Value| {
            json!([{
                "id": 9, "status": "pending", "blockedBy": blockers, "tasks": [],
                "splitStartedAt": since,
            }])
        };
        assert_short(
            &phases(json!([])),
            &working(),
            &nothing_known(),
            (&format!("not started, {words}"), "open"),
            &format!("not started{added}"),
        );
        assert_short(
            &phases(json!([117])),
            &working(),
            &nothing_known(),
            (&format!("waiting for Phase 117, {words}"), "waiting"),
            &format!("after 117{added}"),
        );
    }
}

#[test]
fn a_pending_phase_that_waits_for_nothing_is_not_started() {
    assert_short(
        &json!([{"id": 9, "status": "pending", "tasks": [{"id": 1, "status": "pending"}]}]),
        &working(),
        &nothing_known(),
        ("not started", "open"),
        "not started",
    );
}

#[test]
fn unrecorded_steps_are_told_with_the_first_and_the_number_of_the_others() {
    use UserAct::{Answered, Did};

    let but = "but the session has not recorded it";
    for (act, count, text, short) in [
        (Did, 1, "you did Task 4", "you did Task 4"),
        (
            Did,
            3,
            "you did Task 4 and 2 more",
            "you did Task 4 and\u{a0}2 more",
        ),
        (Answered, 1, "you answered Task 4", "you answered"),
        (
            Answered,
            3,
            "you answered Task 4 and 2 more",
            "you answered Task 4 and\u{a0}2 more",
        ),
    ] {
        let ids: Vec<u32> = (4..4 + count).collect();
        let tasks: Vec<_> = ids
            .iter()
            .map(|id| json!({"id": id, "type": "user", "status": "pending"}))
            .collect();
        let handed_back = ids.iter().map(|id| HandedBackItem {
            phase: "9".to_owned(),
            task: id.to_string(),
            act,
            is_open: false,
        });
        let session = SessionFacts {
            handed_back: handed_back.collect(),
            ..working()
        };
        assert_short(
            &in_progress(&json!(tasks)),
            &session,
            &nothing_known(),
            (&format!("{text}, {but}"), "waiting"),
            &format!("{short}, not recorded yet"),
        );
    }
}

#[test]
fn a_decision_on_a_review_is_said_in_full() {
    let phases = in_progress(&json!([
        {
            "id": 1, "type": "verification", "status": "completed",
            "review": {"outcome": "issues_found"},
        },
    ]));
    let says = (DECISION, "waiting");
    assert_short(&phases, &working(), &nothing_known(), says, DECISION);
}

#[test]
fn what_waits_for_the_user_has_its_whole_title() {
    let title = "Try the long way round the lake and note every gate";
    let cut = "Try the long way round the lake and not…";
    assert_short(
        &in_progress(&json!([
            {"id": 1, "type": "user", "status": "pending", "title": title},
        ])),
        &working(),
        &nothing_known(),
        (&format!("waits for you: {cut}"), "waiting"),
        &format!("waits for you: {title}"),
    );
    assert_short(
        &in_progress(&json!([{"id": 6, "type": "user", "status": "pending"}])),
        &working(),
        &nothing_known(),
        ("waits for you: Task 6", "waiting"),
        "waits for you: Task 6",
    );

    let title = "ż".repeat(TEXT_CHARS + 1);
    let cut = format!("{}…", "ż".repeat(TEXT_CHARS - 1));
    assert_short(
        &in_progress(&json!([{"id": 1, "status": "pending"}])),
        &with_item("9", &title),
        &nothing_known(),
        (&format!("waits for you: {cut}"), "waiting"),
        &format!("waits for you: {title}"),
    );
}

#[test]
fn checks_that_are_not_green_are_told() {
    let phases = json!([{
        "id": 9, "status": "in_progress", "commitUrl": COMMIT,
        "tasks": [{"id": 1, "status": "completed"}],
    }]);
    for (checks, text, mark, short) in [
        (
            Some(Checks::Running),
            "waits for CI: running",
            "waiting",
            "waits for CI",
        ),
        (Some(Checks::Failing), "CI failed", "warn", "CI failed"),
        (
            Some(Checks::NoneReported),
            "no checks reported yet",
            "waiting",
            "no checks reported yet",
        ),
        (
            None,
            "waits for CI: state not known",
            "waiting",
            "waits for CI: state not known",
        ),
    ] {
        let github = checks.map_or_else(nothing_known, commit);
        assert_short(&phases, &working(), &github, (text, mark), short);
    }
}

#[test]
fn the_line_of_the_plan_is_said_as_written() {
    let line = "the tide has to go out first";
    let phases = json!([{
        "id": 9, "status": "in_progress", "tasks": [{"id": 1, "status": "pending"}],
        "now": {"text": line, "since": "2026-03-02T11:30:00Z"},
    }]);
    assert_short(
        &phases,
        &working(),
        &nothing_known(),
        (line, "waiting"),
        line,
    );
}

#[test]
fn a_stopped_session_is_told_without_the_tasks() {
    let phases = in_progress(&json!([{"id": 1, "title": "Documents", "status": "in_progress"}]));
    for (session, short) in [
        (idle(), "its session is idle"),
        (ended(), "its session has ended"),
    ] {
        let text = format!("{short} · Documents");
        assert_short(&phases, &session, &nothing_known(), (&text, "other"), short);
    }
}

#[test]
fn the_next_task_is_named_by_its_id() {
    assert_short(
        &in_progress(&json!([{"id": 10, "title": "Documents", "status": "pending"}])),
        &working(),
        &nothing_known(),
        ("next: Task 10 Documents", "open"),
        "next: Task 10",
    );
}

#[test]
fn a_next_step_that_is_not_planned_is_told_without_the_last_task() {
    assert_short(
        &in_progress(&json!([{"id": 1, "title": "Documents", "status": "completed"}])),
        &working(),
        &nothing_known(),
        (
            "next step not planned yet · Task 1 Documents finished",
            "open",
        ),
        "next step not planned yet",
    );
}

mod gate {
    use super::*;

    /// The short forms of pending phases, each with its blockers and its gate, after Phase 1 that
    /// is in progress and waits for others with a gate of its own.
    fn shorts(waiting: &[(Value, Option<&str>)]) -> Vec<String> {
        let mut phases = vec![json!({
            "id": 1, "status": "in_progress", "blockedBy": [99], "upstreamGate": "deployed",
        })];
        phases.extend(waiting.iter().zip(2..).map(|((blockers, gate), id)| {
            json!({
                "id": id, "status": "pending", "blockedBy": blockers, "upstreamGate": gate,
                "tasks": [{"id": 1, "status": "pending"}],
            })
        }));
        let told = told(&json!(phases), &working(), &nothing_known());
        let phases = told["phases"].as_array().unwrap().iter().skip(1);
        phases
            .map(|phase| phase["says"]["short"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn one_gate_throughout_is_not_said() {
        for gate in [Some("merged"), Some("deployed"), None] {
            let shorts = shorts(&[
                (json!([117]), gate),
                (json!([117, 122]), gate),
                (json!([117, 122, 126, 130]), gate),
            ]);
            assert_eq!(
                shorts,
                [
                    "after 117",
                    "after 117 and\u{a0}122",
                    "after 117, 122, 126 and\u{a0}130",
                ],
                "{gate:?}"
            );
        }
    }

    #[test]
    fn mixed_gates_are_said() {
        let shorts = shorts(&[
            (json!([99]), Some("deployed")),
            (json!([117, 122]), Some("merged")),
            (json!([117]), None),
            (json!([117, 122]), Some("deployed")),
            (json!([99]), Some("merged")),
        ]);
        assert_eq!(
            shorts,
            [
                "after 99 is deployed",
                "after 117 and\u{a0}122 are merged",
                "after 117",
                "after 117 and\u{a0}122 are deployed",
                "after 99 is merged",
            ]
        );
    }

    #[test]
    fn a_gate_and_none_are_two_and_any_other_word_is_none() {
        let with = |other| shorts(&[(json!([99]), Some("merged")), (json!([117]), other)]);
        assert_eq!(with(None), ["after 99 is merged", "after 117"]);
        assert_eq!(with(Some("blessed")), ["after 99 is merged", "after 117"]);

        let none = shorts(&[(json!([99]), Some("blessed")), (json!([117]), None)]);
        assert_eq!(none, ["after 99", "after 117"]);
    }

    #[test]
    fn the_gate_of_a_phase_that_waits_for_nothing_does_not_count() {
        let shorts = shorts(&[(json!([99]), Some("merged")), (json!([]), Some("deployed"))]);
        assert_eq!(shorts, ["after 99", "not started"]);
    }
}
