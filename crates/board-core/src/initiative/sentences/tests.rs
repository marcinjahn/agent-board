use jiff::tz::offset;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::super::plan;
use super::*;
use crate::derived_state::{DialogKind, WorkingReason, YourTurnReason};

const COMMIT: &str =
    "https://github.com/made-up/walks/commit/0123456789abcdef0123456789abcdef01234567";
const PULL_REQUEST: &str = "https://github.com/made-up/walks/pull/4";

/// The time every plan here is read and told at.
fn now() -> Timestamp {
    "2026-03-02T12:00:00Z".parse().unwrap()
}

/// A plan of `phases`, each written as in the planning file and with its tasks, if any, in `tasks`.
fn plan_of(phases: &Value) -> Plan {
    let reduced = plan::phases(&json!({"phases": phases})).unwrap();
    let written = phases
        .as_array()
        .unwrap()
        .iter()
        .filter(|phase| !matches!(phase["status"].as_str(), Some("dropped" | "reverted")));
    let planned = reduced
        .phases
        .into_iter()
        .zip(written)
        .map(|(phase, written)| {
            let reduced = written
                .get("tasks")
                .map(|_| plan::tasks(written, now()).unwrap());
            let split_started_at = reduced.as_ref().and_then(|tasks| tasks.split_started_at);
            let now = reduced.as_ref().and_then(|tasks| tasks.now.clone());
            let (tasks, dropped) = reduced.map_or_else(
                || (None, Vec::new()),
                |reduced| (Some(reduced.listed), reduced.dropped),
            );
            PlannedPhase {
                fields: phase.shown,
                tasks,
                dropped,
                split_started_at,
                now,
                file: TasksFile {
                    changed: None,
                    left_out: None,
                    problem: written["problem"].as_str().map(str::to_owned),
                    problem_since: None,
                    read_at: None,
                },
            }
        })
        .collect();
    Plan::new(
        "made-up".to_owned(),
        None,
        None,
        None,
        planned,
        reduced.dropped,
    )
}

fn working() -> SessionFacts {
    SessionFacts {
        live: true,
        condition: Some(Condition::Working(WorkingReason::Prompt)),
        since: None,
        open_items: Vec::new(),
        handed_back: Vec::new(),
        activity: Arc::default(),
        activity_is_off: false,
        zone: TimeZone::fixed(offset(2)),
    }
}

fn idle() -> SessionFacts {
    SessionFacts {
        condition: Some(Condition::YourTurn(YourTurnReason::Finished)),
        ..working()
    }
}

fn ended() -> SessionFacts {
    SessionFacts {
        live: false,
        ..idle()
    }
}

fn with_item(phase: &str, title: &str) -> SessionFacts {
    SessionFacts {
        open_items: vec![OpenItem {
            phase: phase.to_owned(),
            task: None,
            title: title.to_owned(),
        }],
        ..working()
    }
}

fn nothing_known() -> GithubAnswers {
    GithubAnswers::default()
}

fn pull_request(state: PullRequestState, checks: Checks) -> GithubAnswers {
    let mut answers = GithubAnswers::default();
    let address = PullRequest::from_url(PULL_REQUEST).unwrap();
    let answer = PullRequestAnswer {
        state,
        checks,
        head: None,
    };
    answers.set_pull_request(&address, Some(answer));
    answers
}

fn commit(checks: Checks) -> GithubAnswers {
    let mut answers = GithubAnswers::default();
    let address = CommitAddress::from_url(COMMIT).unwrap();
    answers.set_commit(&address, Some(checks));
    answers
}

fn told(phases: &Value, session: &SessionFacts, github: &GithubAnswers) -> Value {
    serde_json::to_value(plan_of(phases).told(session, github, now())).unwrap()
}

fn says(text: &str, mark: &str) -> Value {
    json!({"text": text, "mark": mark})
}

/// Asserts what the last of `phases` says.
#[track_caller]
fn assert_last(
    phases: &Value,
    session: &SessionFacts,
    github: &GithubAnswers,
    text: &str,
    mark: &str,
) {
    let told = told(phases, session, github);
    let last = told["phases"].as_array().unwrap().last().unwrap();
    assert_eq!(full(&last["says"]), says(text, mark), "{phases}");
}

/// What a phase says without its short form, which `mod short` asserts.
fn full(says: &Value) -> Value {
    json!({"text": says["text"], "mark": says["mark"]})
}

/// As [`assert_last`], for a working session and without an answer of GitHub.
#[track_caller]
fn assert_says(phases: &Value, text: &str, mark: &str) {
    assert_last(phases, &working(), &nothing_known(), text, mark);
}

/// A phase in progress with `tasks`.
fn in_progress(tasks: &Value) -> Value {
    json!([{"id": 9, "status": "in_progress", "tasks": tasks}])
}

/// About what a row shows of a sentence on a phone 375 pixels wide.
const SEEN_ON_A_PHONE: usize = 28;

/// A title that fits its cut and one far longer than that.
fn short_and_long_titles() -> [String; 2] {
    ["Documents".to_owned(), "Documents ".repeat(30)]
}

/// Asserts that a row that cuts the sentence of the first of `phases` still shows `point`.
#[track_caller]
fn assert_point_is_seen(phases: &Value, session: &SessionFacts, point: &str) {
    let told = told(phases, session, &nothing_known());
    let text = told["phases"][0]["says"]["text"].as_str().unwrap();
    let seen: String = text.chars().take(SEEN_ON_A_PHONE).collect();
    assert!(seen.contains(point), "{text}");
}

/// What the tasks of the only one of `phases` say.
fn task_sentences(phases: &Value, session: &SessionFacts, github: &GithubAnswers) -> Vec<Value> {
    let told = told(phases, session, github);
    let tasks = told["phases"][0]["tasks"].as_array().unwrap();
    tasks.iter().map(|task| task["says"].clone()).collect()
}

const NO_TASK_LEFT: &str = "next step not planned yet · no task is left";
const DECISION: &str = "waits for you: the decision on the review";

/// The short form of what the first of `phases` says.
fn short(phases: &Value, session: &SessionFacts) -> String {
    let told = told(phases, session, &nothing_known());
    let short = told["phases"][0]["says"]["short"].as_str();
    short.unwrap().to_owned()
}

mod short;

mod any_phase {
    use super::*;

    #[test]
    fn a_problem_of_its_tasks_comes_before_everything() {
        for status in ["completed", "pending", "in_progress", "on hold"] {
            assert_says(
                &json!([{
                    "id": 1, "status": status, "problem": "TASKS.json is missing",
                    "tasks": [{"id": 1, "status": "in_progress"}],
                }]),
                "TASKS.json is missing",
                "warn",
            );
        }
    }

    #[test]
    fn another_status_is_shown_as_written() {
        assert_says(
            &json!([{"id": 1, "status": "on_hold_now"}]),
            "on hold now",
            "other",
        );
        assert_says(&json!([{"id": 1}]), "no status", "other");
    }
}

mod completed_phase {
    use super::*;

    #[test]
    fn tasks_that_are_left_contradict_it() {
        let phase = |tasks| json!([{"id": 1, "status": "completed", "prUrl": PULL_REQUEST, "tasks": tasks}]);
        assert_says(
            &phase(json!([
                {"id": 12, "status": "completed"}, {"id": 13, "status": "pending"},
            ])),
            "marked done, but Task 13 is not",
            "warn",
        );
        assert_says(
            &phase(json!([{"id": 13, "status": "in_progress"}, {"id": 14}])),
            "marked done, but Tasks 13 and 14 are not",
            "warn",
        );
    }

    #[test]
    fn dropped_and_reverted_tasks_do_not_contradict_it() {
        assert_says(
            &json!([{"id": 1, "status": "completed", "tasks": [
                {"id": 1, "status": "completed"},
                {"id": 2, "status": "dropped"},
                {"id": 3, "status": "reverted"},
            ]}]),
            "done",
            "done",
        );
    }

    #[test]
    fn it_says_when_its_pull_request_is_not_merged() {
        let phase = json!([{"id": 1, "status": "completed", "prUrl": PULL_REQUEST}]);
        for (state, text) in [
            (PullRequestState::Open, "done, pull request not merged"),
            (PullRequestState::Closed, "done, pull request closed"),
            (PullRequestState::Merged, "done"),
        ] {
            let github = pull_request(state, Checks::Passing);
            assert_last(&phase, &working(), &github, text, "done");
        }
    }

    #[test]
    fn it_says_when_the_state_of_its_pull_request_is_not_known() {
        for address in [PULL_REQUEST, "https://example.org/pull/4"] {
            assert_says(
                &json!([{"id": 1, "status": "completed", "prUrl": address}]),
                "done, state of the pull request not known",
                "done",
            );
        }
    }

    #[test]
    fn without_a_pull_request_it_is_done() {
        assert_says(
            &json!([{"id": 1, "status": "completed", "commitUrl": COMMIT}]),
            "done",
            "done",
        );
    }
}

mod pending_phase {
    use super::*;

    #[test]
    fn a_started_task_contradicts_it() {
        let phase = |tasks| json!([{"id": 1, "status": "pending", "blockedBy": ["none such"], "tasks": tasks}]);
        assert_says(
            &phase(json!([
                {"id": 1, "status": "completed"},
                {"id": 2, "status": "in_progress"},
                {"id": 3, "status": "in_progress"},
            ])),
            "marked not started, but Task 2 is in progress",
            "warn",
        );
        assert_says(
            &phase(json!([
                {"id": 1, "status": "pending"},
                {"id": 2, "status": "completed"},
                {"id": 3, "status": "completed"},
            ])),
            "marked not started, but Task 2 is done",
            "warn",
        );
    }

    /// Phases 3 to 7 with the statuses in the order below, then one blocked by `blockers`.
    fn blocked(blockers: &Value, gate: &str) -> Value {
        json!([
            {"id": 3, "status": "completed", "prUrl": PULL_REQUEST},
            {"id": 4, "status": "in_progress"},
            {"id": 5, "status": "pending"},
            {"id": 6, "status": "dropped", "prUrl": PULL_REQUEST},
            {"id": 7, "status": "reverted", "prUrl": PULL_REQUEST},
            {
                "id": 8, "status": "pending", "blockedBy": blockers, "upstreamGate": gate,
                "tasks": [{"id": 1, "status": "pending"}],
            },
        ])
    }

    #[test]
    fn it_names_the_blockers_and_the_gate() {
        for (blockers, gate, text) in [
            (json!([4]), "none", "waiting for Phase 4"),
            (json!([3, 4, 5, 4]), "none", "waiting for Phase 4 and 5"),
            (
                json!([4, 5, "x"]),
                "merged",
                "waiting for Phase 4, 5 and x to be merged",
            ),
            (json!([5]), "deployed", "waiting for Phase 5 to be deployed"),
            (json!([4, 7]), "none", "waiting for Phase 4"),
        ] {
            assert_says(&blocked(&blockers, gate), text, "waiting");
        }
        let github = pull_request(PullRequestState::Open, Checks::Passing);
        for blockers in [json!([6]), json!([7]), json!([6, 7])] {
            for gate in ["none", "merged", "deployed"] {
                let phases = blocked(&blockers, gate);
                assert_last(&phases, &working(), &github, "not started", "open");
            }
        }
    }

    #[test]
    fn a_blocker_that_no_entry_has_holds_back_beside_a_dropped_one() {
        assert_says(
            &blocked(&json!([6, "x"]), "none"),
            "waiting for Phase x",
            "waiting",
        );
    }

    #[test]
    fn a_completed_blocker_is_waited_for_only_when_github_says_it_is_not_merged() {
        for state in [PullRequestState::Open, PullRequestState::Closed] {
            let github = pull_request(state, Checks::Passing);
            for (gate, text, mark) in [
                ("merged", "waiting for Phase 3 to be merged", "waiting"),
                ("deployed", "not started", "open"),
                ("none", "not started", "open"),
            ] {
                assert_last(&blocked(&json!([3]), gate), &working(), &github, text, mark);
            }
        }
        for github in [
            nothing_known(),
            pull_request(PullRequestState::Merged, Checks::Passing),
        ] {
            let phases = blocked(&json!([3]), "merged");
            assert_last(&phases, &working(), &github, "not started", "open");
        }
    }

    #[test]
    fn a_blocker_is_completed_only_when_every_phase_with_its_id_is() {
        for statuses in [["completed", "pending"], ["pending", "completed"]] {
            assert_says(
                &json!([
                    {"id": 1, "status": statuses[0]},
                    {"id": 1, "status": statuses[1]},
                    {"id": 2, "status": "pending", "blockedBy": [1], "tasks": [{"id": 1}]},
                ]),
                "waiting for Phase 1",
                "waiting",
            );
        }
    }

    #[test]
    fn an_id_of_a_dropped_and_an_unfinished_phase_holds_back() {
        for statuses in [["dropped", "pending"], ["pending", "dropped"]] {
            assert_says(
                &json!([
                    {"id": 1, "status": statuses[0]},
                    {"id": 1, "status": statuses[1]},
                    {"id": 2, "status": "pending", "blockedBy": [1], "tasks": [{"id": 1}]},
                ]),
                "waiting for Phase 1",
                "waiting",
            );
        }
    }

    /// What the last of `phases` is told to wait for.
    fn waits_for(phases: &Value, github: &GithubAnswers) -> Option<Value> {
        let told = told(phases, &working(), github);
        let last = told["phases"].as_array().unwrap().last().unwrap();
        last.get("waitsFor").cloned()
    }

    #[test]
    fn it_lists_the_blockers_it_waits_for() {
        let github = pull_request(PullRequestState::Open, Checks::Passing);
        for (blockers, gate, listed) in [
            (json!([]), "none", json!([])),
            (json!([3, 6, 7]), "none", json!([])),
            (json!([6, 7]), "merged", json!([])),
            (json!([4, 6, "x", 4]), "none", json!(["4", "x"])),
            (json!([3, 5]), "merged", json!(["3", "5"])),
            (json!([3]), "deployed", json!([])),
        ] {
            let phases = blocked(&blockers, gate);
            assert_eq!(waits_for(&phases, &github), Some(listed), "{phases}");
        }
    }

    #[test]
    fn every_phase_that_is_not_completed_lists_what_it_waits_for() {
        for status in ["pending", "in_progress", "paused"] {
            let phases = json!([{"id": 1, "status": status, "blockedBy": [2]}]);
            let listed = waits_for(&phases, &nothing_known());
            assert_eq!(listed, Some(json!(["2"])), "{status}");
        }
        let phases = json!([{"id": 1, "blockedBy": [2]}]);
        assert_eq!(waits_for(&phases, &nothing_known()), Some(json!(["2"])));
        let phases = json!([{"id": 1, "status": "completed", "blockedBy": [2]}]);
        assert_eq!(waits_for(&phases, &nothing_known()), None);
    }

    #[test]
    fn it_says_that_it_is_not_split() {
        assert_says(
            &json!([{"id": 1, "status": "pending"}]),
            "not started, not split into tasks yet",
            "open",
        );
        assert_says(
            &json!([{
                "id": 1, "status": "pending", "blockedBy": [5], "upstreamGate": "merged",
                "tasks": [],
            }]),
            "waiting for Phase 5 to be merged, not split into tasks yet",
            "waiting",
        );
    }
}

mod phase_in_progress {
    use super::*;

    #[test]
    fn unfinished_blockers_contradict_it() {
        let phases = |blockers| {
            json!([
                {"id": 3, "status": "completed", "prUrl": PULL_REQUEST},
                {"id": 4, "status": "in_progress"},
                {"id": 5, "status": "pending"},
                {"id": 6, "status": "dropped"},
                {"id": 7, "status": "reverted"},
                {
                    "id": 8, "status": "in_progress", "upstreamGate": "merged",
                    "blockedBy": blockers,
                },
            ])
        };
        for (blockers, text) in [
            (json!([3, 5, 6]), "in progress, but Phase 5 is not done"),
            (
                json!([4, 5, 4]),
                "in progress, but Phases 4 and 5 are not done",
            ),
            (
                json!([4, 5, "x"]),
                "in progress, but Phases 4, 5 and x are not done",
            ),
        ] {
            assert_says(&phases(blockers), text, "warn");
        }
        let github = pull_request(PullRequestState::Open, Checks::Passing);
        assert_last(
            &phases(json!([3, 6, 7])),
            &working(),
            &github,
            "in progress, not split into tasks yet",
            "running",
        );
    }

    #[test]
    fn without_tasks_it_is_not_split() {
        for phase in [
            json!([{"id": 9, "status": "in_progress", "commitUrl": COMMIT}]),
            in_progress(&json!([])),
        ] {
            let session = with_item("9", "Choose");
            let text = "in progress, not split into tasks yet";
            assert_last(&phase, &session, &nothing_known(), text, "running");
            for stopped in [idle(), ended()] {
                assert_last(&phase, &stopped, &nothing_known(), text, "other");
            }
        }
    }

    /// A review and a user task that is ready beside it.
    fn reviewed(kind: &str, status: &str, review: &Value) -> Value {
        in_progress(&json!([
            {"id": 1, "type": kind, "status": status, "review": review},
            {"id": 2, "type": "user", "title": "Install it", "status": "pending"},
        ]))
    }

    #[test]
    fn findings_without_a_decision_wait_for_the_user() {
        for review in [
            json!({"outcome": "issues_found"}),
            json!({"outcome": "issues_found", "decision": null}),
            json!({"outcome": "issues_found", "decision": "pending"}),
            json!({"outcome": "unclear"}),
        ] {
            for status in ["in_progress", "completed"] {
                let phase = reviewed("verification", status, &review);
                assert_says(&phase, DECISION, "waiting");
            }
        }
    }

    #[test]
    fn a_review_that_is_decided_passed_dropped_or_none_does_not_wait() {
        let open = json!({"outcome": "issues_found", "decision": "pending"});
        for (kind, status, review) in [
            (
                "verification",
                "completed",
                json!({"outcome": "issues_found", "decision": "approved"}),
            ),
            (
                "verification",
                "completed",
                json!({"outcome": "issues_found", "decision": "ignored"}),
            ),
            (
                "verification",
                "completed",
                json!({"outcome": "issues_found", "decision": "revised"}),
            ),
            (
                "verification",
                "completed",
                json!({"outcome": "issues_found", "decision": "Approved, but rename the field."}),
            ),
            (
                "verification",
                "completed",
                json!({"outcome": "passed", "decision": "pending"}),
            ),
            ("verification", "completed", json!({"decision": "pending"})),
            ("verification", "completed", json!(null)),
            ("verification", "dropped", open.clone()),
            ("verification", "reverted", open.clone()),
            ("implementation", "completed", open),
        ] {
            let phase = reviewed(kind, status, &review);
            assert_says(&phase, "waits for you: Install it", "waiting");
        }
    }

    #[test]
    fn a_ready_user_task_waits_for_the_user() {
        for status in ["pending", "in_progress"] {
            assert_says(
                &json!([{
                    "id": 9, "status": "in_progress", "commitUrl": COMMIT, "tasks": [
                        {"id": 1, "status": "completed"},
                        {"id": 2, "status": "dropped"},
                        {"id": 3, "status": "reverted"},
                        {"id": 4, "type": "delivery", "status": "in_progress"},
                        {
                            "id": 5, "type": "user", "title": "Install it", "status": status,
                            "blockedBy": [1, 2, 3],
                        },
                    ],
                }]),
                "waits for you: Install it",
                "waiting",
            );
        }
        assert_says(
            &in_progress(&json!([{"id": 5, "type": "user", "status": "pending"}])),
            "waits for you: Task 5",
            "waiting",
        );
    }

    #[test]
    fn a_user_task_is_not_ready_before_its_blockers_are_done() {
        for blocker in [json!(1), json!("none such")] {
            assert_says(
                &in_progress(&json!([
                    {
                        "id": 2, "type": "user", "title": "Install it", "status": "pending",
                        "blockedBy": [blocker],
                    },
                    {"id": 1, "title": "Build it", "status": "pending"},
                ])),
                "next: Task 1 Build it",
                "open",
            );
        }
    }

    #[test]
    fn no_task_is_ready_while_the_phase_itself_has_to_wait() {
        let phases = |blocker| {
            json!([
                {"id": 1, "status": "completed", "prUrl": PULL_REQUEST},
                {
                    "id": 9, "status": "in_progress", "blockedBy": [blocker],
                    "upstreamGate": "merged", "tasks": [
                        {"id": 1, "title": "Later", "status": "pending", "blockedBy": [2]},
                        {"id": 2, "type": "user", "title": "Choose", "status": "pending"},
                    ],
                },
            ])
        };
        let merged = pull_request(PullRequestState::Merged, Checks::Passing);
        let open = pull_request(PullRequestState::Open, Checks::Passing);
        let session = working();
        assert_last(
            &phases(1),
            &session,
            &merged,
            "waits for you: Choose",
            "waiting",
        );
        assert_last(&phases(1), &session, &open, "next: Task 1 Later", "open");
    }

    #[test]
    fn a_dropped_blocker_of_the_phase_does_not_keep_a_task_from_being_ready() {
        for gate in ["none", "merged", "deployed"] {
            assert_says(
                &json!([
                    {"id": 2, "status": "dropped"},
                    {
                        "id": 9, "status": "in_progress", "blockedBy": [2], "upstreamGate": gate,
                        "tasks": [
                            {"id": 1, "type": "user", "title": "Choose", "status": "pending"},
                        ],
                    },
                ]),
                "waits for you: Choose",
                "waiting",
            );
        }
    }

    const CHECKS: [(Checks, &str, &str); 3] = [
        (Checks::Running, "waits for CI: running", "waiting"),
        (Checks::Failing, "CI failed", "warn"),
        (Checks::NoneReported, "no checks reported yet", "waiting"),
    ];

    /// A phase with the fields of `addresses` whose delivery is in progress.
    fn delivering(addresses: &Value) -> Value {
        let mut phase = json!({"id": 9, "status": "in_progress", "tasks": [
            {"id": 1, "title": "Push it", "type": "delivery", "status": "in_progress"},
        ]});
        let fields = phase.as_object_mut().unwrap();
        fields.extend(addresses.as_object().unwrap().clone());
        json!([phase])
    }

    #[test]
    fn a_delivery_waits_for_the_checks_of_the_commit() {
        let phase = delivering(&json!({"commitUrl": COMMIT, "prUrl": PULL_REQUEST}));
        for (checks, text, mark) in CHECKS {
            assert_last(&phase, &working(), &commit(checks), text, mark);
        }
        let only_pull_request = pull_request(PullRequestState::Open, Checks::Failing);
        for github in [nothing_known(), only_pull_request] {
            let text = "waits for CI: state not known";
            assert_last(&phase, &working(), &github, text, "waiting");
        }
        let green = commit(Checks::Passing);
        assert_last(&phase, &working(), &green, "working: Push it", "running");
    }

    #[test]
    fn a_delivery_without_a_commit_waits_for_the_checks_of_the_pull_request() {
        let phase = delivering(&json!({"prUrl": PULL_REQUEST}));
        for (checks, text, mark) in CHECKS {
            let github = pull_request(PullRequestState::Open, checks);
            assert_last(&phase, &working(), &github, text, mark);
        }
        assert_says(&phase, "waits for CI: state not known", "waiting");
        let green = pull_request(PullRequestState::Open, Checks::Passing);
        assert_last(&phase, &working(), &green, "working: Push it", "running");
    }

    #[test]
    fn a_delivery_without_an_address_is_work() {
        assert_says(&delivering(&json!({})), "working: Push it", "running");
    }

    #[test]
    fn a_phase_whose_tasks_are_all_done_waits_for_the_checks_of_its_commit() {
        let phase = |addresses: Value| {
            let mut phases = in_progress(&json!([
                {"id": 1, "status": "completed"}, {"id": 2, "status": "dropped"},
            ]));
            let fields = phases[0].as_object_mut().unwrap();
            fields.extend(addresses.as_object().unwrap().clone());
            phases
        };
        let pushed = phase(json!({"commitUrl": COMMIT}));
        for (checks, text, mark) in CHECKS {
            assert_last(
                &pushed,
                &with_item("9", "Choose"),
                &commit(checks),
                text,
                mark,
            );
        }
        let green = commit(Checks::Passing);
        let nothing_planned = "next step not planned yet · Task 1 finished";
        assert_last(&pushed, &working(), &green, nothing_planned, "open");
        let failing = pull_request(PullRequestState::Open, Checks::Failing);
        let with_pull_request = phase(json!({"prUrl": PULL_REQUEST}));
        assert_last(
            &with_pull_request,
            &working(),
            &failing,
            nothing_planned,
            "open",
        );
    }

    #[test]
    fn a_commit_does_not_matter_while_work_goes_on() {
        assert_last(
            &json!([{"id": 9, "status": "in_progress", "commitUrl": COMMIT, "tasks": [
                {"id": 1, "title": "Fix it", "type": "implementation", "status": "in_progress"},
            ]}]),
            &working(),
            &commit(Checks::Failing),
            "working: Fix it",
            "running",
        );
    }

    #[test]
    fn it_names_the_first_task_in_progress_and_counts_the_others() {
        let mut tasks = vec![
            json!({"id": 1, "title": "Not yet", "status": "pending"}),
            json!({"id": 2, "title": "Build it", "status": "in_progress"}),
            json!({"id": 3, "title": "Test it", "status": "in_progress"}),
        ];
        assert_says(
            &in_progress(&json!(tasks)),
            "working: Build it and 1 more",
            "running",
        );
        tasks.push(json!({"id": 4, "status": "in_progress"}));
        assert_last(
            &in_progress(&json!(tasks)),
            &idle(),
            &nothing_known(),
            "its session is idle · Build it and 2 more",
            "other",
        );
    }

    #[test]
    fn a_session_that_does_not_work_is_told_before_the_task_and_not_as_running() {
        let phase = in_progress(&json!([{"id": 1, "title": "Build it", "status": "in_progress"}]));
        let with_condition = |condition| SessionFacts {
            condition,
            ..working()
        };
        for (session, text) in [
            (ended(), "its session has ended · Build it"),
            (idle(), "its session is idle · Build it"),
        ] {
            assert_last(&phase, &session, &nothing_known(), text, "other");
        }
        for condition in [
            Some(Condition::Working(WorkingReason::Prompt)),
            Some(Condition::Working(WorkingReason::Background)),
            Some(Condition::Blocked(DialogKind::Question)),
            None,
        ] {
            let session = with_condition(condition);
            let text = "working: Build it";
            assert_last(&phase, &session, &nothing_known(), text, "running");
            let rows = task_sentences(&phase, &session, &nothing_known());
            assert_eq!(rows, [says("in progress", "running")]);
        }
    }

    #[test]
    fn an_open_item_that_names_it_waits_for_the_user() {
        let tasks =
            |status| in_progress(&json!([{"id": 1, "title": "Build it", "status": status}]));
        let mut session = with_item("8", "Of another phase");
        session
            .open_items
            .extend(with_item("9", "Choose").open_items);
        session
            .open_items
            .extend(with_item("9", "Second").open_items);
        let github = nothing_known();
        for status in ["pending", "completed"] {
            assert_last(
                &tasks(status),
                &session,
                &github,
                "waits for you: Choose",
                "waiting",
            );
        }
        assert_last(
            &tasks("in_progress"),
            &session,
            &github,
            "working: Build it",
            "running",
        );
        let other = with_item("8", "Of another phase");
        assert_last(
            &tasks("pending"),
            &other,
            &github,
            "next: Task 1 Build it",
            "open",
        );
    }

    #[test]
    fn the_title_of_an_item_is_cut_at_300_characters() {
        let phase = in_progress(&json!([{"id": 1, "status": "pending"}]));
        let whole = "ż".repeat(300);
        let cut = format!("{}…", "ż".repeat(299));
        for (title, shown) in [(whole.clone(), &whole), (format!("{whole}ż"), &cut)] {
            let text = format!("waits for you: {shown}");
            assert_last(
                &phase,
                &with_item("9", &title),
                &nothing_known(),
                &text,
                "waiting",
            );
        }
    }

    #[test]
    fn a_task_title_is_cut_at_40_characters_in_the_sentence_of_its_phase_alone() {
        let whole = "ż".repeat(40);
        let cut = format!("{}…", "ż".repeat(39));
        for (title, shown) in [(whole.clone(), &whole), (format!("{whole}ż"), &cut)] {
            for (status, kind, text, mark) in [
                ("in_progress", "implementation", "working: ", "running"),
                ("pending", "user", "waits for you: ", "waiting"),
                ("pending", "implementation", "next: Task 1 ", "open"),
            ] {
                let phase = in_progress(&json!([
                    {"id": 1, "title": title, "status": status, "type": kind},
                ]));
                let told = told(&phase, &working(), &nothing_known());
                let phase = &told["phases"][0];
                assert_eq!(full(&phase["says"]), says(&format!("{text}{shown}"), mark));
                assert_eq!(phase["tasks"][0]["title"], title.as_str());
            }
        }
    }

    #[test]
    fn it_names_the_next_task() {
        assert_says(
            &in_progress(&json!([
                {"id": 1, "status": "completed"},
                {"id": 2, "status": "dropped"},
                {"id": 3, "title": "Blocked", "status": "pending", "blockedBy": [4]},
                {"id": 4, "title": "Ready", "status": "pending", "blockedBy": [1, 2]},
            ])),
            "next: Task 4 Ready",
            "open",
        );
        assert_says(
            &in_progress(&json!([
                {"id": 1, "status": "dropped"},
                {"id": 2, "title": "On hold", "status": "paused"},
                {"id": 3, "title": "Blocked", "status": "pending", "blockedBy": [2]},
            ])),
            "next: Task 2 On hold",
            "open",
        );
        assert_says(
            &in_progress(&json!([{"id": 3, "status": "pending"}])),
            "next: Task 3",
            "open",
        );
    }
}

mod now_line {
    use super::*;

    const WAITS: &str = "Waits for the vote on the colours";
    const SINCE: &str = "2026-03-02T11:00:00Z";

    /// A phase in progress with `tasks` and with `line` on what it waits for.
    fn with_line(line: &Value, tasks: &Value) -> Value {
        let mut phases = in_progress(tasks);
        phases[0]["now"] = line.clone();
        phases
    }

    fn line_since(since: &str) -> Value {
        json!({"text": WAITS, "since": since})
    }

    fn open_task() -> Value {
        json!({"id": 1, "title": "Build it", "status": "pending"})
    }

    #[test]
    fn it_is_told_as_written_before_work_an_open_item_and_the_next_task() {
        for tasks in [
            json!([{"id": 1, "title": "Build it", "status": "in_progress"}]),
            json!([open_task()]),
            json!([{"id": 1, "status": "completed"}]),
        ] {
            let phases = with_line(&line_since(SINCE), &tasks);
            for session in [working(), with_item("9", "Choose"), idle(), ended()] {
                assert_last(&phases, &session, &nothing_known(), WAITS, "waiting");
            }
        }
    }

    #[test]
    fn it_comes_after_a_step_of_the_user_and_a_review() {
        let user_task = json!([{"id": 1, "type": "user", "title": "Try it", "status": "pending"}]);
        let ready = with_line(&line_since(SINCE), &user_task);
        assert_says(&ready, "waits for you: Try it", "waiting");

        let done = SessionFacts {
            handed_back: vec![HandedBackItem {
                phase: "9".to_owned(),
                task: "1".to_owned(),
                act: UserAct::Did,
                is_open: true,
            }],
            ..working()
        };
        let text = "you did Task 1, but the session has not recorded it";
        assert_last(&ready, &done, &nothing_known(), text, "waiting");

        let review = json!([{
            "id": 1, "type": "verification", "status": "completed",
            "review": {"outcome": "issues_found"},
        }]);
        let reviewed = with_line(&line_since(SINCE), &review);
        assert_says(&reviewed, DECISION, "waiting");
    }

    #[test]
    fn it_comes_after_checks_that_are_not_green() {
        let tasks = json!([{"id": 1, "type": "delivery", "status": "in_progress"}]);
        let mut phases = with_line(&line_since(SINCE), &tasks);
        phases[0]["commitUrl"] = COMMIT.into();
        for (checks, text, mark) in [
            (Checks::Running, "waits for CI: running", "waiting"),
            (Checks::Failing, "CI failed", "warn"),
            (Checks::Passing, WAITS, "waiting"),
        ] {
            assert_last(&phases, &working(), &commit(checks), text, mark);
        }
    }

    #[test]
    fn a_task_that_began_or_ended_since_outdates_it() {
        for status in ["completed", "dropped", "reverted"] {
            for field in ["startedAt", "completedAt"] {
                for (at, holds) in [
                    ("2026-03-02T10:59:59Z", true),
                    ("2026-03-02T11:00:00Z", false),
                    ("2026-03-02T11:00:01Z", false),
                ] {
                    let mut changed = json!({"id": 2, "status": status});
                    changed[field] = at.into();
                    let tasks = json!([open_task(), changed]);
                    // Written late in its second: the recorded times of tasks have none of that.
                    let phases = with_line(&line_since("2026-03-02T11:00:00.900Z"), &tasks);
                    let (text, mark) = if holds {
                        (WAITS, "waiting")
                    } else {
                        ("next: Task 1 Build it", "open")
                    };
                    assert_says(&phases, text, mark);
                }
            }
        }
    }

    #[test]
    fn one_from_the_future_is_not_told_before_its_time() {
        for (since, text, mark) in [
            ("2026-03-02T12:00:00Z", WAITS, "waiting"),
            ("2026-03-02T12:00:01Z", "next: Task 1 Build it", "open"),
        ] {
            let phases = with_line(&line_since(since), &json!([open_task()]));
            assert_says(&phases, text, mark);
        }
    }

    #[test]
    fn one_that_cannot_be_used_is_not_told() {
        for line in [
            json!(WAITS),
            json!({"since": SINCE}),
            json!({"text": 5, "since": SINCE}),
            json!({"text": " ", "since": SINCE}),
            json!({"text": WAITS}),
            json!({"text": WAITS, "since": "just now"}),
        ] {
            let phases = with_line(&line, &json!([open_task()]));
            assert_says(&phases, "next: Task 1 Build it", "open");
        }
    }

    #[test]
    fn a_phase_that_is_not_in_progress_does_not_tell_it() {
        for (status, text, mark) in [
            ("pending", "not started", "open"),
            ("completed", "marked done, but Task 1 is not", "warn"),
        ] {
            let mut phases = with_line(&line_since(SINCE), &json!([open_task()]));
            phases[0]["status"] = status.into();
            assert_says(&phases, text, mark);
        }
    }

    #[test]
    fn it_is_cut_at_300_characters() {
        let whole = "ż".repeat(300);
        let cut = format!("{}…", "ż".repeat(299));
        for (text, shown) in [(whole.clone(), &whole), (format!("{whole}ż"), &cut)] {
            let line = json!({"text": text, "since": SINCE});
            assert_says(&with_line(&line, &json!([open_task()])), shown, "waiting");
        }
    }
}

mod no_task_left {
    use super::*;

    #[test]
    fn it_names_the_task_that_finished_last_and_when() {
        // The zone of the session is two hours ahead of UTC.
        for (at, shown) in [
            ("2026-03-02T11:05:00Z", "13:05"),
            ("2026-03-01T22:00:00Z", "00:00"),
            ("2026-03-01T21:59:59Z", "2026-03-01 23:59"),
        ] {
            let phases = in_progress(&json!([
                {"id": 1, "status": "completed", "completedAt": "2026-02-27T08:00:00Z"},
                {"id": 17, "title": "Fix Pane Keys", "status": "completed", "completedAt": at},
                {"id": 3, "status": "completed", "completedAt": "2026-02-28T08:00:00Z"},
                {"id": 4, "status": "completed"},
                {"id": 5, "status": "dropped", "completedAt": "2026-03-02T11:59:00Z"},
            ]));
            let finished = format!("Task 17 Fix Pane Keys finished at {shown}");
            let text = format!("next step not planned yet · {finished}");
            assert_says(&phases, &text, "open");
        }
    }

    #[test]
    fn without_a_time_it_names_the_last_finished_task_of_the_plan() {
        assert_says(
            &in_progress(&json!([
                {"id": 1, "title": "Draw", "status": "completed"},
                {"id": 17, "title": "Fix Pane Keys", "status": "completed"},
                {"id": 18, "status": "dropped"},
            ])),
            "next step not planned yet · Task 17 Fix Pane Keys finished",
            "open",
        );
    }

    const NOT_PLANNED: &str = "next step not planned yet";

    #[test]
    fn a_cut_row_still_says_it_before_a_task_with_a_finishing_time() {
        for title in short_and_long_titles() {
            let phases = in_progress(&json!([{
                "id": 1, "title": title, "status": "completed",
                "completedAt": "2026-03-02T11:05:00Z",
            }]));
            assert_point_is_seen(&phases, &working(), NOT_PLANNED);
        }
    }

    #[test]
    fn a_cut_row_still_says_it_before_a_task_without_a_finishing_time() {
        for title in short_and_long_titles() {
            let phases = in_progress(&json!([{"id": 1, "title": title, "status": "completed"}]));
            assert_point_is_seen(&phases, &working(), NOT_PLANNED);
        }
    }

    #[test]
    fn a_cut_row_still_says_it_without_a_finished_task() {
        for title in short_and_long_titles() {
            let phases = in_progress(&json!([{"id": 1, "title": title, "status": "dropped"}]));
            assert_point_is_seen(&phases, &working(), NOT_PLANNED);
        }
    }

    #[test]
    fn without_a_finished_task_it_says_that_none_is_left() {
        let phases = in_progress(&json!([{"id": 1, "status": "dropped"}]));
        assert_says(&phases, NO_TASK_LEFT, "open");
    }

    #[test]
    fn the_title_is_cut_at_40_characters() {
        let whole = "ż".repeat(40);
        let cut = format!("{}…", "ż".repeat(39));
        for (title, shown) in [(whole.clone(), &whole), (format!("{whole}ż"), &cut)] {
            let phases = in_progress(&json!([{"id": 1, "title": title, "status": "completed"}]));
            let text = format!("next step not planned yet · Task 1 {shown} finished");
            assert_says(&phases, &text, "open");
        }
    }
}

mod unrecorded_step {
    use super::*;
    use UserAct::{Answered, Did};

    const DID_13: &str = "you did Task 13, but the session has not recorded it";

    /// A working session with items of Phase 9 that the user handed back: the task, the act and
    /// whether the item is open.
    fn handed_back(items: &[(&str, UserAct, bool)]) -> SessionFacts {
        let item = |&(task, act, is_open): &(&str, UserAct, bool)| HandedBackItem {
            phase: "9".to_owned(),
            task: task.to_owned(),
            act,
            is_open,
        };
        SessionFacts {
            handed_back: items.iter().map(item).collect(),
            ..working()
        }
    }

    /// `state` with the items that `session` has handed back.
    fn in_state(state: SessionFacts, session: SessionFacts) -> SessionFacts {
        SessionFacts {
            handed_back: session.handed_back,
            ..state
        }
    }

    /// A live session of which no state is known.
    fn stateless() -> SessionFacts {
        SessionFacts {
            condition: None,
            ..working()
        }
    }

    /// `session` with an open item of Phase 9 that names `task`.
    fn asking(session: SessionFacts, task: Option<&str>) -> SessionFacts {
        SessionFacts {
            open_items: vec![OpenItem {
                phase: "9".to_owned(),
                task: task.map(str::to_owned),
                title: "Choose".to_owned(),
            }],
            ..session
        }
    }

    fn user_task(id: u32, status: &str) -> Value {
        json!({"id": id, "type": "user", "title": "Try it", "status": status})
    }

    #[track_caller]
    fn assert_phase(phases: &Value, session: &SessionFacts, text: &str, mark: &str) {
        assert_last(phases, session, &nothing_known(), text, mark);
    }

    #[track_caller]
    fn assert_tasks(phases: &Value, session: &SessionFacts, expected: &[Value]) {
        assert_eq!(
            task_sentences(phases, session, &nothing_known()),
            expected,
            "{phases}"
        );
    }

    #[test]
    fn the_act_gives_the_verb_and_a_closed_item_of_a_stopped_session_the_warning() {
        let phases = in_progress(&json!([user_task(13, "pending")]));
        for (act, phase_text, task_text) in [
            (Did, DID_13, "done by you, not recorded"),
            (
                Answered,
                "you answered Task 13, but the session has not recorded it",
                "answered by you, not recorded",
            ),
        ] {
            for (state, is_open, mark) in [
                (working(), true, "waiting"),
                (idle(), true, "waiting"),
                (ended(), true, "waiting"),
                (working(), false, "waiting"),
                (stateless(), false, "waiting"),
                (idle(), false, "warn"),
                (ended(), false, "warn"),
            ] {
                let session = in_state(state, handed_back(&[("13", act, is_open)]));
                assert_phase(&phases, &session, phase_text, mark);
                assert_tasks(&phases, &session, &[says(task_text, mark)]);
            }
        }
    }

    #[test]
    fn any_unfinished_status_counts_and_the_task_need_not_be_ready() {
        for status in ["pending", "in_progress", "paused"] {
            let mut task = user_task(13, status);
            task["blockedBy"] = json!([12]);
            let phases = in_progress(&json!([{"id": 12, "status": "pending"}, task]));
            let session = handed_back(&[("13", Did, true)]);
            assert_phase(&phases, &session, DID_13, "waiting");
            assert_tasks(
                &phases,
                &session,
                &[
                    says("not started", "open"),
                    says("done by you, not recorded", "waiting"),
                ],
            );
        }
    }

    #[test]
    fn of_several_the_first_task_is_named_and_the_others_are_counted() {
        let mut tasks = vec![user_task(13, "pending"), user_task(14, "pending")];
        let phases = in_progress(&json!(tasks));
        let did = "you did Task 13 and 1 more, but the session has not recorded it";
        for (state, is_open_13, is_open_14, mark, mark_13, mark_14) in [
            (idle(), true, true, "waiting", "waiting", "waiting"),
            (idle(), true, false, "warn", "waiting", "warn"),
            (idle(), false, true, "warn", "warn", "waiting"),
            (working(), true, false, "waiting", "waiting", "waiting"),
            (working(), false, true, "waiting", "waiting", "waiting"),
        ] {
            let items = [("14", Answered, is_open_14), ("13", Did, is_open_13)];
            let session = in_state(state, handed_back(&items));
            assert_phase(&phases, &session, did, mark);
            assert_tasks(
                &phases,
                &session,
                &[
                    says("done by you, not recorded", mark_13),
                    says("answered by you, not recorded", mark_14),
                ],
            );
        }
        tasks.push(user_task(15, "pending"));
        assert_phase(
            &in_progress(&json!(tasks)),
            &handed_back(&[("15", Did, true), ("14", Did, true), ("13", Answered, true)]),
            "you answered Task 13 and 2 more, but the session has not recorded it",
            "waiting",
        );
    }

    #[test]
    fn of_several_items_of_one_task_the_first_gives_the_verb_and_any_closed_one_the_warning() {
        let phases = in_progress(&json!([user_task(13, "pending")]));
        for (state, first, second, mark) in [
            (idle(), true, true, "waiting"),
            (idle(), true, false, "warn"),
            (idle(), false, true, "warn"),
            (working(), true, false, "waiting"),
            (working(), false, true, "waiting"),
        ] {
            let items = [("13", Answered, first), ("13", Did, second)];
            let session = in_state(state, handed_back(&items));
            assert_phase(
                &phases,
                &session,
                "you answered Task 13, but the session has not recorded it",
                mark,
            );
            assert_tasks(
                &phases,
                &session,
                &[says("answered by you, not recorded", mark)],
            );
        }
    }

    #[test]
    fn an_unfinished_blocker_and_a_missing_split_come_before_it() {
        let session = handed_back(&[("13", Did, false)]);
        assert_phase(
            &json!([
                {"id": 5, "status": "pending"},
                {
                    "id": 9, "status": "in_progress", "blockedBy": [5],
                    "tasks": [user_task(13, "pending")],
                },
            ]),
            &session,
            "in progress, but Phase 5 is not done",
            "warn",
        );
        for phases in [
            in_progress(&json!([])),
            json!([{"id": 9, "status": "in_progress"}]),
        ] {
            assert_phase(
                &phases,
                &session,
                "in progress, not split into tasks yet",
                "running",
            );
        }
    }

    #[test]
    fn it_comes_before_what_else_the_phase_waits_for_or_does() {
        let session = handed_back(&[("13", Did, true)]);
        for (other, without) in [
            (
                json!({
                    "id": 1, "type": "verification", "status": "completed",
                    "review": {"outcome": "issues_found"},
                }),
                DECISION,
            ),
            (
                json!({"id": 1, "type": "user", "title": "Install it", "status": "pending"}),
                "waits for you: Install it",
            ),
            (
                json!({"id": 1, "type": "delivery", "status": "in_progress"}),
                "CI failed",
            ),
            (
                json!({"id": 1, "title": "Build it", "status": "in_progress"}),
                "working: Build it",
            ),
            (
                json!({"id": 1, "title": "Build it", "status": "pending"}),
                "next: Task 1 Build it",
            ),
        ] {
            let mut waiting = user_task(13, "pending");
            waiting["blockedBy"] = json!(["none such"]);
            let mut phases = in_progress(&json!([other, waiting]));
            phases[0]["commitUrl"] = json!(COMMIT);
            let github = commit(Checks::Failing);
            let told = told(&phases, &working(), &github);
            assert_eq!(told["phases"][0]["says"]["text"], without);
            assert_last(&phases, &session, &github, DID_13, "waiting");
        }
    }

    #[test]
    fn it_comes_before_an_open_item_about_something_else() {
        let phases = in_progress(&json!([
            {"id": 12, "status": "pending"}, user_task(13, "pending"),
        ]));
        for task in [None, Some("12")] {
            let session = asking(handed_back(&[("13", Did, true)]), task);
            assert_phase(&phases, &session, DID_13, "waiting");
        }
    }

    #[test]
    fn a_task_that_an_open_item_asks_for_again_waits_for_the_user() {
        let phases = in_progress(&json!([user_task(13, "pending")]));
        let session = asking(handed_back(&[("13", Did, false)]), Some("13"));
        assert_phase(&phases, &session, "waits for you: Try it", "waiting");
        assert_tasks(&phases, &session, &[says("waits for you", "waiting")]);
    }

    #[test]
    fn an_open_item_of_another_phase_does_not_ask_for_the_task_again() {
        let mut session = asking(handed_back(&[("13", Did, true)]), Some("13"));
        session.open_items[0].phase = "8".to_owned();
        let phases = in_progress(&json!([user_task(13, "pending")]));
        assert_phase(&phases, &session, DID_13, "waiting");
    }

    #[test]
    fn a_task_that_is_finished_or_no_step_of_the_user_has_none() {
        let session = handed_back(&[("13", Did, false)]);
        let done = Some(says("done", "done"));
        let not_started = Some(says("not started", "open"));
        for (kind, status, phase_text, phase_mark, row) in [
            (
                "user",
                "completed",
                "next step not planned yet · Task 13 finished",
                "open",
                done,
            ),
            ("user", "dropped", NO_TASK_LEFT, "open", None),
            ("user", "reverted", NO_TASK_LEFT, "open", None),
            (
                "implementation",
                "pending",
                "next: Task 13",
                "open",
                not_started.clone(),
            ),
            (
                "verification",
                "pending",
                "next: Task 13",
                "open",
                not_started,
            ),
        ] {
            let phases = in_progress(&json!([{"id": 13, "type": kind, "status": status}]));
            assert_phase(&phases, &session, phase_text, phase_mark);
            assert_tasks(&phases, &session, row.as_slice());
        }
    }

    #[test]
    fn an_open_item_that_names_a_dropped_task_still_waits_for_the_user() {
        let phases = in_progress(&json!([user_task(13, "dropped")]));
        let session = asking(working(), Some("13"));
        assert_phase(&phases, &session, "waits for you: Choose", "waiting");
    }

    #[test]
    fn an_item_of_no_task_of_the_phase_says_nothing() {
        let phases = in_progress(&json!([user_task(13, "pending")]));
        let mut of_another_phase = handed_back(&[("13", Did, false)]);
        of_another_phase.handed_back[0].phase = "8".to_owned();
        for session in [handed_back(&[("99", Did, false)]), of_another_phase] {
            assert_phase(&phases, &session, "waits for you: Try it", "waiting");
            assert_tasks(&phases, &session, &[says("waits for you", "waiting")]);
        }
    }

    #[test]
    fn a_phase_that_is_not_in_progress_has_none() {
        let session = handed_back(&[("13", Did, false)]);
        for (status, text, mark) in [
            ("pending", "not started", "open"),
            ("completed", "marked done, but Task 13 is not", "warn"),
        ] {
            let phases = json!([
                {"id": 9, "status": status, "tasks": [user_task(13, "pending")]},
            ]);
            assert_phase(&phases, &session, text, mark);
            assert_tasks(&phases, &session, &[says("not started", "open")]);
        }
    }

    #[test]
    fn a_task_blocked_by_it_goes_on_waiting() {
        let phases = in_progress(&json!([
            user_task(13, "pending"),
            {"id": 14, "status": "pending", "blockedBy": [13]},
        ]));
        assert_tasks(
            &phases,
            &in_state(idle(), handed_back(&[("13", Did, false)])),
            &[
                says("done by you, not recorded", "warn"),
                says("waiting for Task 13", "waiting"),
            ],
        );
    }
}

mod task {
    use super::*;

    #[test]
    fn each_says_what_it_is_doing() {
        let phases = in_progress(&json!([
            {
                "id": 1, "type": "verification", "status": "completed",
                "review": {"outcome": "issues_found"},
            },
            {
                "id": 2, "type": "verification", "status": "in_progress",
                "review": {"outcome": "issues_found", "decision": "pending"},
            },
            {"id": 3, "type": "user", "status": "pending", "blockedBy": [1]},
            {"id": 4, "type": "user", "status": "in_progress"},
            {"id": 5, "type": "user", "status": "pending", "blockedBy": [3, 1, 4, 7]},
            {"id": 6, "type": "implementation", "status": "in_progress"},
            {"id": 7, "status": "dropped"},
            {"id": 8, "status": "pending", "blockedBy": [1, 7]},
            {"id": 9, "status": "pending", "blockedBy": ["none such"]},
            {"id": 10, "status": "on_hold"},
            {"id": 11},
        ]));
        assert_eq!(
            task_sentences(&phases, &working(), &nothing_known()),
            [
                says("done", "done"),
                says(DECISION, "waiting"),
                says("waits for you", "waiting"),
                says("waits for you", "waiting"),
                says("waiting for Task 3 and 4", "waiting"),
                says("in progress", "running"),
                says("not started", "open"),
                says("waiting for Task none such", "waiting"),
                says("on hold", "other"),
                says("no status", "other"),
            ]
        );
    }

    #[test]
    fn a_user_task_waits_for_the_user_only_in_a_phase_in_progress() {
        for status in ["pending", "completed"] {
            let phases = json!([{"id": 1, "status": status, "tasks": [
                {"id": 1, "type": "user", "status": "pending"},
            ]}]);
            assert_eq!(
                task_sentences(&phases, &working(), &nothing_known()),
                [says("not started", "open")]
            );
        }
    }

    #[test]
    fn one_in_progress_tells_of_its_session_and_a_delivery_of_the_checks() {
        let phases = |addresses: Value| {
            let mut phases = in_progress(&json!([
                {"id": 1, "status": "in_progress"},
                {"id": 2, "type": "delivery", "status": "in_progress"},
            ]));
            let fields = phases[0].as_object_mut().unwrap();
            fields.extend(addresses.as_object().unwrap().clone());
            phases
        };
        let pushed = phases(json!({"commitUrl": COMMIT}));
        assert_eq!(
            task_sentences(&pushed, &idle(), &commit(Checks::Failing)),
            [
                says("its session is idle", "other"),
                says("CI failed", "warn"),
            ]
        );
        for (phases, github) in [
            (pushed, commit(Checks::Passing)),
            (phases(json!({})), nothing_known()),
        ] {
            for (session, mark, text) in [
                (working(), "running", "in progress"),
                (idle(), "other", "its session is idle"),
                (ended(), "other", "its session has ended"),
            ] {
                let row = says(text, mark);
                assert_eq!(
                    task_sentences(&phases, &session, &github),
                    [row.clone(), row]
                );
            }
        }
    }
}

mod agents_at_work {
    use super::*;
    use crate::session_event::SessionEvent;
    use crate::task_activity::{FilesAndCommands, TaskActivity};

    const WORKSPACES: &str = "/w/.jj-workspaces/repo";

    /// The event of `agent` at `time` of the day the plan is told on, at 12:00.
    fn event(kind: &str, agent: &str, time: &str, mut more: Value) -> Value {
        more["name"] = "work".into();
        more["event"] = kind.into();
        more["at"] = format!("2026-03-02T{time}.000Z").into();
        more["agentId"] = agent.into();
        more
    }

    fn begin(agent: &str, time: &str, call: &str, tool: &str, description: Option<&str>) -> Value {
        let mut more = json!({"tool": tool, "callId": call});
        if let Some(description) = description {
            more["description"] = description.into();
        }
        event("PreToolUse", agent, time, more)
    }

    fn end(agent: &str, time: &str, call: &str, tool: &str) -> Value {
        let more = json!({"tool": tool, "callId": call, "durationMs": 40});
        event("PostToolUse", agent, time, more)
    }

    /// `agent` entering the workspace of the task with this id.
    fn enters(agent: &str, task: u32, time: &str) -> [Value; 2] {
        let directory = format!("{WORKSPACES}/made-up-phase-9-task-{task}");
        entering(agent, &directory, time)
    }

    fn entering(agent: &str, directory: &str, time: &str) -> [Value; 2] {
        let call = format!("enter-{agent}");
        let mut began = begin(agent, time, &call, "Bash", None);
        began["workspaces"] = json!([{"directory": directory, "how": "entered"}]);
        let mut ended = end(agent, time, &call, "Bash");
        ended["entered"] = true.into();
        [began, ended]
    }

    /// A working session whose agents sent `events`.
    fn after(phases: &Value, events: &[Value]) -> SessionFacts {
        let mut activity = TaskActivity::default();
        for event in events {
            let event: SessionEvent = serde_json::from_value(event.clone()).unwrap();
            activity.record(&event, FilesAndCommands::Keep);
        }
        let plan = plan_of(phases).activity_plan();
        SessionFacts {
            activity: Arc::new(activity.with_plan(&plan).summary()),
            ..working()
        }
    }

    fn documents() -> Value {
        in_progress(&json!([{"id": 1, "title": "Documents", "status": "in_progress"}]))
    }

    /// What the only task and its phase say once its agent sent `events` after it entered.
    fn told_after(events: Vec<Value>) -> (Value, Value) {
        let events: Vec<_> = enters("a", 1, "11:40:00")
            .into_iter()
            .chain(events)
            .collect();
        let phases = documents();
        let told = told(&phases, &after(&phases, &events), &nothing_known());
        let phase = &told["phases"][0];
        (phase["tasks"][0]["says"].clone(), full(&phase["says"]))
    }

    #[track_caller]
    fn assert_task_says(events: Vec<Value>, text: &str) {
        let (task, phase) = told_after(events);
        assert_eq!(task, says(text, "running"));
        let expected = format!("working: Documents · {text}");
        assert_eq!(phase, says(&expected, "running"));
    }

    #[test]
    fn a_running_command_is_told_by_its_description_and_for_how_long() {
        let tests = Some("Run the page's unit tests");
        assert_task_says(
            vec![begin("a", "11:53:30", "c", "Bash", tests)],
            "Run the page's unit tests · 6\u{a0}min",
        );
        assert_task_says(
            vec![begin("a", "11:59:30", "c", "Bash", tests)],
            "Run the page's unit tests",
        );
        assert_task_says(
            vec![begin("a", "11:53:30", "c", "Bash", None)],
            "a command · 6\u{a0}min",
        );
        assert_task_says(
            vec![begin("a", "11:53:30", "c", "Agent", None)],
            "an agent · 6\u{a0}min",
        );
    }

    #[test]
    fn a_long_description_is_cut_at_60_characters_and_the_minutes_follow() {
        let whole = "ż".repeat(60);
        let long = format!("{whole}ż");
        let cut = format!("{}…", "ż".repeat(59));
        // The limit falls between the letter and its accent.
        let accented = format!("{}e\u{301}ż", "ż".repeat(58));
        let before_it = format!("{}…", "ż".repeat(58));
        for (description, shown) in [(&whole, &whole), (&long, &cut), (&accented, &before_it)] {
            assert_task_says(
                vec![begin("a", "11:53:30", "c", "Bash", Some(description))],
                &format!("{shown} · 6\u{a0}min"),
            );
            assert_task_says(
                vec![
                    begin("a", "11:55:00", "s", "WebSearch", Some(description)),
                    end("a", "11:55:01", "s", "WebSearch"),
                ],
                &format!("last: {shown}"),
            );
        }
    }

    #[test]
    fn without_a_running_command_the_last_call_is_told() {
        let done = |call: &str, tool: &str, description| {
            [
                begin("a", "11:55:00", call, tool, description),
                end("a", "11:55:01", call, tool),
            ]
        };
        assert_task_says(done("e", "Edit", None).to_vec(), "edited a file");
        let reads = ["r1", "r2", "r3", "r4"];
        let reads = reads.iter().flat_map(|call| done(call, "Read", None));
        assert_task_says(reads.collect(), "read 4 files");
        assert_task_says(
            done("s", "WebSearch", Some("Look up the format")).to_vec(),
            "last: Look up the format",
        );
        assert_task_says(done("f", "WebFetch", None).to_vec(), "used WebFetch");
        let search = Some("Look up the format");
        assert_task_says(
            vec![begin("a", "11:55:00", "s", "WebSearch", search)],
            "Look up the format",
        );
    }

    #[test]
    fn ten_minutes_without_an_event_are_told_as_silence() {
        let events = [
            begin("a", "11:45:30", "e", "Edit", None),
            end("a", "11:45:30", "e", "Edit"),
        ];
        let silence = "nothing heard for 14\u{a0}min";

        let (task, phase) = told_after(events.to_vec());
        assert_eq!(task, says(silence, "other"));
        assert_eq!(phase, says(&format!("{silence} · Documents"), "other"));

        let phases = in_progress(&json!([
            {"id": 1, "title": "Documents", "status": "in_progress"},
            {"id": 2, "title": "Search", "status": "in_progress"},
        ]));
        let mut events: Vec<_> = enters("a", 1, "11:40:00")
            .into_iter()
            .chain(events)
            .collect();
        let one_silent = told(&phases, &after(&phases, &events), &nothing_known());
        let phase = &one_silent["phases"][0];
        assert_eq!(phase["tasks"][0]["says"], says(silence, "other"));
        assert_eq!(phase["tasks"][1]["says"], says("in progress", "running"));
        assert_eq!(full(&phase["says"]), says("working: 2 tasks", "running"));

        events.extend(enters("b", 2, "11:43:00"));
        let all_silent = told(&phases, &after(&phases, &events), &nothing_known());
        let phase = &all_silent["phases"][0];
        let longer = says("nothing heard for 17\u{a0}min", "other");
        assert_eq!(phase["tasks"][0]["says"], says(silence, "other"));
        assert_eq!(phase["tasks"][1]["says"], longer);
        assert_eq!(
            full(&phase["says"]),
            says(&format!("{silence} · 2 tasks"), "other")
        );
    }

    /// Phase 9 with `count` tasks in progress, all titled `title` and silent for 25 minutes.
    fn all_silent(title: &str, count: u32) -> (Value, SessionFacts) {
        let tasks: Vec<_> = (1..=count)
            .map(|id| json!({"id": id, "title": title, "status": "in_progress"}))
            .collect();
        let phases = in_progress(&json!(tasks));
        let events: Vec<Value> = (1..=count)
            .flat_map(|id| enters(&format!("agent-{id}"), id, "11:35:00"))
            .collect();
        let session = after(&phases, &events);
        (phases, session)
    }

    #[test]
    fn a_cut_row_still_says_how_long_nothing_was_heard_of_one_task() {
        for title in short_and_long_titles() {
            let (phases, session) = all_silent(&title, 1);
            assert_point_is_seen(&phases, &session, "nothing heard for 25\u{a0}min");
        }
    }

    #[test]
    fn a_cut_row_still_says_how_long_nothing_was_heard_of_several_tasks() {
        for title in short_and_long_titles() {
            let (phases, session) = all_silent(&title, 3);
            assert_point_is_seen(&phases, &session, "nothing heard for 25\u{a0}min");
        }
    }

    #[test]
    fn the_short_form_tells_of_silence_without_the_tasks() {
        for count in [1, 3] {
            let (phases, session) = all_silent("Documents", count);
            assert_eq!(short(&phases, &session), "nothing heard for 25\u{a0}min");
        }
    }

    #[test]
    fn the_short_form_of_a_permission_does_not_say_where_it_is_asked_for() {
        let phases = documents();
        let mut events: Vec<Value> = enters("a", 1, "11:40:00").into();
        events.push(event(
            "PermissionRequest",
            "a",
            "11:41:00",
            json!({"tool": "Bash"}),
        ));
        let session = after(&phases, &events);
        assert_eq!(short(&phases, &session), "waits for you: a permission");
    }

    #[test]
    fn the_short_form_leaves_out_what_the_agents_do() {
        let phases = documents();
        let mut events: Vec<Value> = enters("a", 1, "11:40:00").into();
        events.push(begin("a", "11:54:00", "c", "Bash", Some("Build the index")));
        let session = after(&phases, &events);
        assert_eq!(short(&phases, &session), "");
    }

    /// As [`after`], once the server has started again since.
    fn after_a_restart(phases: &Value, events: &[Value]) -> SessionFacts {
        let mut before = TaskActivity::default();
        for event in events {
            let event: SessionEvent = serde_json::from_value(event.clone()).unwrap();
            before.record(&event, FilesAndCommands::Keep);
        }
        let lines = before.all_lines();
        let activity = TaskActivity::from_lines(lines.iter().map(String::as_str));
        let plan = plan_of(phases).activity_plan();
        SessionFacts {
            activity: Arc::new(activity.with_plan(&plan).summary()),
            ..working()
        }
    }

    #[test]
    fn a_call_whose_end_nobody_saw_is_told_by_its_start_until_it_is_silent() {
        let phases = documents();
        let whole = "ż".repeat(60);
        let long = format!("{whole}ż");
        let cut = format!("{}…", "ż".repeat(59));
        for (description, shown) in [(&whole, &whole), (&long, &cut)] {
            for (time, text, phase_text, mark) in [
                (
                    "11:53:30",
                    format!("started: {shown}"),
                    format!("working: Documents · started: {shown}"),
                    "running",
                ),
                (
                    "11:45:30",
                    "nothing heard for 14\u{a0}min".to_owned(),
                    "nothing heard for 14\u{a0}min · Documents".to_owned(),
                    "other",
                ),
            ] {
                let mut events: Vec<Value> = enters("a", 1, "11:40:00").into();
                events.push(begin("a", time, "c", "Bash", Some(description)));
                let session = after_a_restart(&phases, &events);
                let told = told(&phases, &session, &nothing_known());
                let phase = &told["phases"][0];
                assert_eq!(phase["tasks"][0]["says"], says(&text, mark));
                assert_eq!(full(&phase["says"]), says(&phase_text, mark));
            }
        }
    }

    #[test]
    fn a_line_on_what_the_phase_waits_for_comes_after_a_permission_dialog_and_before_work() {
        let mut phases = documents();
        phases[0]["now"] = json!({"text": "Waits for the vote", "since": "2026-03-02T11:59:30Z"});
        let mut events: Vec<Value> = enters("a", 1, "11:58:00").into();
        events.push(begin("a", "11:59:00", "c", "Bash", Some("Serve the page")));
        events.push(end("a", "11:59:05", "c", "Bash"));
        let session = after(&phases, &events);
        assert_last(
            &phases,
            &session,
            &nothing_known(),
            "Waits for the vote",
            "waiting",
        );

        events.push(event(
            "PermissionRequest",
            "a",
            "11:59:10",
            json!({"tool": "Bash"}),
        ));
        let session = after(&phases, &events);
        let text = "waits for you: a permission in the terminal";
        assert_last(&phases, &session, &nothing_known(), text, "waiting");
    }

    #[test]
    fn a_turn_that_ended_comes_before_a_command_that_still_runs() {
        assert_task_says(
            vec![
                begin("a", "11:50:00", "c", "Bash", Some("Serve the page")),
                event("SubagentStop", "a", "11:56:30", json!({})),
            ],
            "its agent has reported, not recorded yet · 3\u{a0}min",
        );
    }

    #[test]
    fn a_permission_dialog_comes_first_and_makes_the_phase_wait() {
        let (task, phase) = told_after(vec![
            begin("a", "11:50:00", "c", "Bash", Some("Serve the page")),
            event("SubagentStop", "a", "11:56:30", json!({})),
            event(
                "PermissionRequest",
                "a",
                "11:57:00",
                json!({"tool": "Bash"}),
            ),
        ]);

        let waits = says("waits for you: a permission in the terminal", "waiting");
        assert_eq!(task, waits);
        assert_eq!(phase, waits);
    }

    #[test]
    fn several_tasks_are_counted_and_one_that_waits_is_told_first() {
        let phases = in_progress(&json!([
            {"id": 1, "title": "Documents", "status": "in_progress"},
            {"id": 2, "title": "Search", "status": "in_progress"},
            {"id": 3, "title": "Filters", "status": "in_progress"},
        ]));
        let mut events: Vec<Value> = enters("a", 1, "11:58:00").into();
        events.extend(enters("b", 2, "11:58:00"));
        events.push(begin("b", "11:53:30", "c", "Bash", Some("Build the index")));
        let phase_and_tasks = |events: &[Value]| {
            let told = told(&phases, &after(&phases, events), &nothing_known());
            let phase = told["phases"][0].clone();
            let tasks: Vec<_> = (0..3).map(|n| phase["tasks"][n]["says"].clone()).collect();
            (full(&phase["says"]), tasks)
        };

        let (phase, tasks) = phase_and_tasks(&events);
        assert_eq!(phase, says("working: 3 tasks", "running"));
        assert_eq!(tasks[1], says("Build the index · 6\u{a0}min", "running"));
        assert_eq!(tasks[2], says("in progress", "running"));

        events.push(event(
            "PermissionRequest",
            "b",
            "11:59:00",
            json!({"tool": "Bash"}),
        ));
        let (phase, _) = phase_and_tasks(&events);
        assert_eq!(
            phase,
            says("waits for you: a permission in the terminal", "waiting")
        );
    }

    #[test]
    fn a_session_that_does_not_work_is_told_and_not_its_agents() {
        let phases = documents();
        let mut events: Vec<Value> = enters("a", 1, "11:58:00").into();
        events.push(begin("a", "11:59:00", "c", "Bash", Some("Serve the page")));
        let activity = after(&phases, &events).activity;
        for session in [idle(), ended()] {
            let with_activity = SessionFacts {
                activity: Arc::clone(&activity),
                ..session.clone()
            };
            assert_eq!(
                told(&phases, &with_activity, &nothing_known())["phases"],
                told(&phases, &session, &nothing_known())["phases"]
            );
        }
    }

    #[test]
    fn a_recorded_workspace_ties_an_agent_and_is_in_no_answer() {
        let directory = format!("{WORKSPACES}/quokka");
        let phases = in_progress(&json!([
            {"id": 1, "title": "Documents", "status": "in_progress", "workspace": directory},
        ]));
        let mut events: Vec<Value> = entering("a", &directory, "11:58:00").into();
        events.push(begin("a", "11:53:30", "c", "Bash", Some("Build the index")));

        let told = told(&phases, &after(&phases, &events), &nothing_known());

        let task = &told["phases"][0]["tasks"][0];
        assert_eq!(
            task["says"],
            says("Build the index · 6\u{a0}min", "running")
        );
        assert!(!told.to_string().contains("quokka"), "{told}");
    }

    fn at(time: &str) -> Timestamp {
        format!("2026-03-02T{time}Z").parse().unwrap()
    }

    /// The events of `agent`, which worked on `task` until `time`, from a session that reports
    /// every call.
    fn worked(agent: &str, task: u32, time: &str) -> Vec<Value> {
        let mut events = vec![event("SubagentStart", agent, "10:00:00", json!({}))];
        events.extend(enters(agent, task, time));
        events
    }

    /// The events of `agent`, which coordinates the phase and entered its workspace at `time`.
    fn coordinated(agent: &str, time: &str) -> Vec<Value> {
        let mut events = vec![event("SubagentStart", agent, "10:00:00", json!({}))];
        let directory = format!("{WORKSPACES}/made-up-phase-9");
        events.extend(entering(agent, &directory, time));
        events
    }

    /// `agent` launching `helper` in the background.
    fn launches(agent: &str, helper: &str, time: &str) -> [Value; 3] {
        let call = format!("launch-{helper}");
        let mut ended = end(agent, time, &call, "Agent");
        ended["launched"] = json!({"agentId": helper, "status": "async_launched"});
        [
            begin(agent, time, &call, "Agent", Some("Look around")),
            ended,
            event("SubagentStart", helper, time, json!({})),
        ]
    }

    mod nothing_works {
        use super::*;

        /// `session`, had it stopped working at `time`.
        fn idle_since(time: &str, session: SessionFacts) -> SessionFacts {
            SessionFacts {
                condition: idle().condition,
                since: Some(at(time)),
                ..session
            }
        }

        fn phase_text(phases: &Value, session: &SessionFacts) -> String {
            let told = told(phases, session, &nothing_known());
            told["phases"][0]["says"]["text"]
                .as_str()
                .unwrap()
                .to_owned()
        }

        fn is_said(phases: &Value, session: &SessionFacts) -> bool {
            phase_text(phases, session).contains("nothing has worked on")
        }

        /// A session of which a phase of [`documents`] says that nothing works on it.
        fn quiet() -> SessionFacts {
            let session = after(&documents(), &worked("a", 1, "11:30:00"));
            idle_since("11:40:00", session)
        }

        /// Asserts it of a quiet phase with `count` tasks of the status `status`.
        #[track_caller]
        fn assert_warning_is_seen(status: &str, count: u32) {
            for title in short_and_long_titles() {
                let tasks: Vec<_> = (1..=count)
                    .map(|id| json!({"id": id, "title": title, "status": status}))
                    .collect();
                let phases = in_progress(&json!(tasks));
                let session = after(&phases, &worked("a", 1, "11:30:00"));
                let session = idle_since("11:40:00", session);
                assert_point_is_seen(&phases, &session, "nothing has worked on this");
            }
        }

        #[test]
        fn a_cut_row_still_warns_with_no_task_in_progress() {
            assert_warning_is_seen("pending", 1);
        }

        #[test]
        fn a_cut_row_still_warns_with_one_task_in_progress() {
            assert_warning_is_seen("in_progress", 1);
        }

        #[test]
        fn a_cut_row_still_warns_with_several_tasks_in_progress() {
            assert_warning_is_seen("in_progress", 2);
        }

        #[test]
        fn it_is_said_once_the_quiet_has_lasted_ten_minutes() {
            let one = documents();
            let several = in_progress(&json!([
                {"id": 1, "title": "Documents", "status": "in_progress"},
                {"id": 2, "title": "Search", "status": "in_progress"},
            ]));
            let none = in_progress(&json!([{"id": 1, "title": "Documents", "status": "pending"}]));
            for (phases, left_alone, before, mark_before) in [
                (
                    one,
                    " · Task 1 Documents",
                    "its session is idle · Documents",
                    "other",
                ),
                (
                    several,
                    " · 2 tasks in progress",
                    "its session is idle · Documents and 1 more",
                    "other",
                ),
                (none, "", "next: Task 1 Documents", "open"),
            ] {
                let session = after(&phases, &worked("a", 1, "11:30:00"));
                let assert_since = |since: &str, text: &str, mark: &str| {
                    let session = idle_since(since, session.clone());
                    assert_last(&phases, &session, &nothing_known(), text, mark);
                };
                let warns = |at: &str| format!("nothing has worked on this since {at}{left_alone}");
                assert_since("11:51:00", before, mark_before);
                assert_since("11:50:01", before, mark_before);
                assert_since("11:50:00", &warns("13:50"), "warn");
                assert_since("11:49:00", &warns("13:49"), "warn");
                assert_eq!(
                    short(&phases, &idle_since("11:50:00", session)),
                    "nothing has worked on this since 13:50"
                );
            }
        }

        #[test]
        fn the_quiet_starts_after_the_last_event_of_any_agent_of_the_phase() {
            let phases = documents();
            let said_since = |time: &str| {
                let mut events = worked("a", 1, "11:20:00");
                events.extend(coordinated("b", time));
                phase_text(&phases, &idle_since("11:25:00", after(&phases, &events)))
            };

            assert_eq!(
                said_since("11:50:00"),
                "nothing has worked on this since 13:50 · Task 1 Documents"
            );
            assert_eq!(said_since("11:51:00"), "its session is idle · Documents");
        }

        #[test]
        fn the_quiet_starts_after_the_last_recorded_time_of_any_task() {
            let session = quiet();
            for status in ["completed", "dropped"] {
                for field in ["startedAt", "completedAt"] {
                    let with_time = |time: &str| {
                        let mut other = json!({"id": 2, "status": status});
                        other[field] = format!("2026-03-02T{time}Z").into();
                        let mut phases = documents();
                        phases[0]["tasks"].as_array_mut().unwrap().push(other);
                        phases
                    };
                    let since_then = with_time("11:45:00");
                    let text = phase_text(&since_then, &session);
                    assert!(text.contains("since 13:45 · "), "{field}: {text}");
                    assert!(!is_said(&with_time("11:59:00"), &session), "{field}");
                }
            }

            let mut just_started = documents();
            just_started[0]["tasks"][0]["startedAt"] = "2026-03-02T11:59:00Z".into();
            assert!(!is_said(&just_started, &session));
        }

        #[test]
        fn it_needs_a_session_that_stopped_working() {
            let phases = documents();
            assert!(is_said(&phases, &quiet()));

            for condition in [
                Some(Condition::Working(WorkingReason::Prompt)),
                Some(Condition::Blocked(DialogKind::Question)),
                Some(Condition::Blocked(DialogKind::Permission)),
                None,
            ] {
                let session = SessionFacts {
                    condition,
                    ..quiet()
                };
                assert!(!is_said(&phases, &session), "{condition:?}");
            }
            let ended = SessionFacts {
                live: false,
                ..quiet()
            };
            assert!(!is_said(&phases, &ended));
            let since_an_unknown_time = SessionFacts {
                since: None,
                ..quiet()
            };
            assert!(!is_said(&phases, &since_an_unknown_time));
            assert!(!is_said(&phases, &idle_since("12:01:00", quiet())));
        }

        /// `session`, had its last turn ended for `reason`.
        fn turn_ended(reason: YourTurnReason, session: SessionFacts) -> SessionFacts {
            SessionFacts {
                condition: Some(Condition::YourTurn(reason)),
                ..session
            }
        }

        #[track_caller]
        fn assert_never_said_after(reason: YourTurnReason) {
            let phases = documents();
            let hours_ago = after(&phases, &worked("a", 1, "10:00:00"));
            for session in [quiet(), idle_since("10:00:00", hours_ago)] {
                let session = turn_ended(reason, session);
                assert_eq!(
                    phase_text(&phases, &session),
                    "its session is idle · Documents"
                );
            }
        }

        #[test]
        fn it_is_not_said_after_an_interrupted_turn() {
            assert_never_said_after(YourTurnReason::Interrupted);
        }

        #[test]
        fn it_is_not_said_after_a_turn_that_ended_in_a_failure() {
            assert_never_said_after(YourTurnReason::Error);
        }

        #[test]
        fn it_is_said_of_a_session_that_has_only_started() {
            let session = turn_ended(YourTurnReason::Started, quiet());
            assert!(is_said(&documents(), &session));
        }

        #[test]
        fn it_needs_the_setting_and_a_session_that_reports_every_call() {
            let phases = documents();
            let off = SessionFacts {
                activity_is_off: true,
                ..quiet()
            };
            assert!(!is_said(&phases, &off));

            let only_commands: Vec<Value> = enters("a", 1, "11:30:00").into();
            let not_every_call = idle_since("11:40:00", after(&phases, &only_commands));
            assert!(!is_said(&phases, &not_every_call));
        }

        #[test]
        fn it_needs_an_agent_tied_to_the_phase() {
            let phases = documents();
            let untied = [event("SubagentStart", "a", "11:30:00", json!({}))];
            let session = idle_since("11:40:00", after(&phases, &untied));
            assert!(!is_said(&phases, &session));
        }

        #[test]
        fn it_is_not_said_when_what_the_agents_did_could_not_be_read() {
            let phases = documents();
            let read: SessionEvent = serde_json::from_value(json!({
                "name": "work", "event": "PreToolUse", "at": "2026-03-02T11:30:00.000Z",
                "tool": "Read", "callId": "r",
            }))
            .unwrap();
            let mut activity = TaskActivity::begun_anew();
            activity.record(&read, FilesAndCommands::Keep);
            let summary = activity
                .with_plan(&plan_of(&phases).activity_plan())
                .summary();
            assert!(summary.reports_every_call);

            let session = SessionFacts {
                activity: Arc::new(summary),
                ..quiet()
            };
            assert!(!is_said(&phases, &session));
        }

        #[test]
        fn an_open_item_that_names_the_phase_keeps_it_away() {
            let phases = documents();
            let asking = |phase: &str| SessionFacts {
                open_items: with_item(phase, "Choose").open_items,
                ..quiet()
            };
            assert!(!is_said(&phases, &asking("9")));
            assert!(is_said(&phases, &asking("8")));
        }

        #[test]
        fn a_call_that_still_runs_keeps_it_away_however_long() {
            let phases = documents();
            let mut events = worked("a", 1, "11:20:00");
            events.push(begin("a", "11:30:00", "c", "Bash", Some("Build the index")));
            let session = idle_since("11:35:00", after(&phases, &events));
            assert!(!is_said(&phases, &session));

            events.push(end("a", "11:45:00", "c", "Bash"));
            let session = idle_since("11:35:00", after(&phases, &events));
            assert!(phase_text(&phases, &session).contains("since 13:45 · "));
        }

        #[test]
        fn a_call_of_a_coordinating_agent_or_of_its_helper_keeps_it_away() {
            let phases = documents();
            let mut events = worked("a", 1, "11:20:00");
            events.extend(coordinated("c", "11:21:00"));
            events.extend(launches("c", "h", "11:22:00"));
            let is_said_after = |events: &[Value]| {
                is_said(&phases, &idle_since("11:35:00", after(&phases, events)))
            };
            assert!(is_said_after(&events));

            for agent in ["c", "h"] {
                let mut events = events.clone();
                events.push(begin(agent, "11:30:00", "call", "Bash", None));
                assert!(!is_said_after(&events), "{agent} runs a call");
                events.push(end(agent, "11:55:00", "call", "Bash"));
                assert!(!is_said_after(&events), "{agent} ended a call");
            }
        }

        #[test]
        fn a_call_lost_sight_of_keeps_it_away_until_the_session_stops_after_its_begin() {
            let phases = documents();
            let mut events = worked("a", 1, "11:20:00");
            events.push(begin("a", "11:30:00", "c", "Bash", Some("Build the index")));
            let session = after_a_restart(&phases, &events);

            for stopped in ["11:29:59", "11:30:00"] {
                let session = idle_since(stopped, session.clone());
                assert!(!is_said(&phases, &session), "{stopped}");
            }
            let session = idle_since("11:31:00", session);
            assert!(phase_text(&phases, &session).contains("since 13:31 · "));
        }

        #[test]
        fn a_call_lost_sight_of_before_an_interrupted_turn_keeps_it_away() {
            let phases = documents();
            let mut events = worked("a", 1, "11:20:00");
            events.push(begin("a", "11:30:00", "c", "Bash", Some("Build the index")));
            let session = idle_since("11:31:00", after_a_restart(&phases, &events));

            let session = turn_ended(YourTurnReason::Interrupted, session);

            assert!(!is_said(&phases, &session));
        }

        #[test]
        fn work_on_another_phase_keeps_it_away_until_ten_minutes_after_it_stops() {
            let phases = json!([
                documents()[0],
                {"id": 8, "status": "in_progress", "tasks": [{"id": 1, "status": "in_progress"}]},
            ]);
            let mut events = worked("a", 1, "11:00:00");
            let elsewhere = format!("{WORKSPACES}/made-up-phase-8-task-1");
            events.extend(entering("b", &elsewhere, "11:48:00"));
            let session = after(&phases, &events);

            assert!(!is_said(&phases, &session));
            assert!(!is_said(&phases, &idle_since("11:51:00", session.clone())));
            let text = phase_text(&phases, &idle_since("11:50:00", session));
            assert!(text.contains("since 13:50 · "), "{text}");
        }

        #[test]
        fn a_removed_task_never_makes_the_time_earlier_than_the_work_of_its_agent() {
            let mut phases = in_progress(&json!([
                {"id": 1, "title": "Documents", "status": "in_progress"},
                {"id": 2, "title": "Search", "status": "in_progress"},
            ]));
            let mut events = worked("a", 1, "11:45:00");
            events.extend(worked("b", 2, "11:30:00"));
            phases[0]["tasks"].as_array_mut().unwrap().remove(0);

            let session = idle_since("11:46:00", after(&phases, &events));

            assert_eq!(session.activity.work["9"].all.heard, Some(at("11:30:00")));
            assert_eq!(
                phase_text(&phases, &session),
                "nothing has worked on this since 13:46 · Task 2 Search"
            );
        }

        #[test]
        fn the_title_is_cut_at_40_characters_and_may_be_missing() {
            let whole = "ż".repeat(40);
            let long = format!("{whole}ż");
            let cut = format!("{}…", "ż".repeat(39));
            // The limit falls between the letter and its accent.
            let accented = format!("{}e\u{301}ż", "ż".repeat(38));
            let before_it = format!("{}…", "ż".repeat(38));
            for (title, shown) in [(&whole, &whole), (&long, &cut), (&accented, &before_it)] {
                let mut phases = documents();
                phases[0]["tasks"][0]["title"] = title.as_str().into();
                assert_eq!(
                    phase_text(&phases, &quiet()),
                    format!("nothing has worked on this since 13:40 · Task 1 {shown}")
                );
            }

            let untitled = in_progress(&json!([{"id": 1, "status": "in_progress"}]));
            assert_eq!(
                phase_text(&untitled, &quiet()),
                "nothing has worked on this since 13:40 · Task 1"
            );
        }
    }

    mod now_line {
        use super::*;

        const WAITS: &str = "Waits for the vote";

        /// [`documents`] with a line written at 11:30.
        fn waiting() -> Value {
            let mut phases = documents();
            phases[0]["now"] = json!({"text": WAITS, "since": "2026-03-02T11:30:00Z"});
            phases
        }

        fn is_told(events: &[Value]) -> bool {
            let phases = waiting();
            let told = told(&phases, &after(&phases, events), &nothing_known());
            full(&told["phases"][0]["says"]) == says(WAITS, "waiting")
        }

        #[test]
        fn an_agent_of_a_task_of_the_phase_heard_of_since_outdates_it() {
            assert!(is_told(&worked("a", 1, "11:29:59")));
            assert!(is_told(&worked("a", 1, "11:30:00")));
            assert!(!is_told(&worked("a", 1, "11:30:01")));

            let mut events = worked("a", 1, "11:20:00");
            let elsewhere = format!("{WORKSPACES}/made-up-phase-8-task-1");
            events.extend(entering("b", &elsewhere, "11:40:00"));
            assert!(is_told(&events));
        }

        #[test]
        fn a_call_that_still_runs_outdates_it_though_it_began_before() {
            let mut events = worked("a", 1, "11:20:00");
            events.push(begin("a", "11:25:00", "c", "Bash", Some("Build the index")));
            assert!(!is_told(&events));

            events.push(end("a", "11:26:00", "c", "Bash"));
            assert!(is_told(&events));
        }

        /// Whether the line is told while a call of `agent` that began after it runs, and once
        /// that call has ended.
        fn is_told_during_and_after_a_call(agent: &str, mut events: Vec<Value>) -> [bool; 2] {
            events.push(begin(agent, "11:40:00", "call", "Edit", None));
            let during = is_told(&events);
            events.push(end(agent, "11:41:00", "call", "Edit"));
            [during, is_told(&events)]
        }

        #[test]
        fn a_call_of_a_coordinating_agent_or_of_its_helper_leaves_it_standing() {
            let mut events = worked("a", 1, "11:20:00");
            events.extend(coordinated("c", "11:21:00"));
            events.extend(launches("c", "h", "11:22:00"));
            for agent in ["c", "h"] {
                let told = is_told_during_and_after_a_call(agent, events.clone());
                assert_eq!(told, [true, true], "{agent}");
            }
        }

        #[test]
        fn a_call_of_a_task_agent_or_of_its_helper_outdates_it() {
            let mut events = coordinated("c", "11:20:00");
            events.extend(worked("a", 1, "11:21:00"));
            events.extend(launches("a", "h", "11:22:00"));
            assert!(is_told(&events));
            for agent in ["a", "h"] {
                let told = is_told_during_and_after_a_call(agent, events.clone());
                assert_eq!(told, [false, false], "{agent}");
            }
        }

        #[test]
        fn while_it_holds_it_is_told_instead_of_that_nothing_works() {
            let phases = waiting();
            let quiet_since = |heard: &str| SessionFacts {
                condition: idle().condition,
                since: Some(at("11:45:00")),
                ..after(&phases, &worked("a", 1, heard))
            };
            let told_after = |heard: &str, text: &str, mark: &str| {
                assert_last(&phases, &quiet_since(heard), &nothing_known(), text, mark);
            };

            told_after("11:20:00", WAITS, "waiting");
            told_after(
                "11:40:00",
                "nothing has worked on this since 13:45 · Task 1 Documents",
                "warn",
            );
        }

        #[test]
        fn a_permission_dialog_is_told_before_it_though_nobody_was_heard_of_for_an_hour() {
            let phases = waiting();
            let mut events = worked("a", 1, "10:50:00");
            let asks = json!({"tool": "Bash"});
            events.push(event("PermissionRequest", "a", "11:00:00", asks));
            let session = SessionFacts {
                condition: Some(Condition::Blocked(DialogKind::Permission)),
                since: Some(at("11:00:00")),
                ..after(&phases, &events)
            };
            let text = "waits for you: a permission in the terminal";
            assert_last(&phases, &session, &nothing_known(), text, "waiting");
        }
    }
}

mod dropped_task {
    use super::*;

    #[test]
    fn a_phase_whose_tasks_were_all_dropped_is_split_and_lists_none() {
        let phases = |status: &str, blockers: Value| {
            json!([
                {"id": 5, "status": "in_progress"},
                {"id": 9, "status": status, "blockedBy": blockers, "tasks": [
                    {"id": 1, "status": "dropped"}, {"id": 2, "status": "reverted"},
                ]},
            ])
        };
        for (status, blockers, text, mark) in [
            ("pending", json!([]), "not started", "open"),
            ("pending", json!([5]), "waiting for Phase 5", "waiting"),
            ("in_progress", json!([]), NO_TASK_LEFT, "open"),
            ("completed", json!([]), "done", "done"),
        ] {
            let phases = phases(status, blockers);
            assert_says(&phases, text, mark);
            let told = told(&phases, &working(), &nothing_known());
            assert_eq!(told["phases"][1]["tasks"], json!([]), "{phases}");
        }
        assert_last(
            &phases("in_progress", json!([])),
            &with_item("9", "Choose"),
            &nothing_known(),
            "waits for you: Choose",
            "waiting",
        );
    }

    #[test]
    fn of_a_repeated_id_the_worst_entry_still_counts() {
        for (status, text, mark) in [
            ("pending", "waiting for Task 1", "waiting"),
            ("completed", "not started", "open"),
        ] {
            let phases = in_progress(&json!([
                {"id": 1, "status": "dropped"},
                {"id": 1, "status": status},
                {"id": 2, "status": "pending", "blockedBy": [1]},
            ]));
            let sentences = task_sentences(&phases, &working(), &nothing_known());
            assert_eq!(sentences.last(), Some(&says(text, mark)), "{phases}");
        }
    }
}

mod being_split {
    use super::*;

    const JUST_STARTED: &str = "2026-03-02T11:00:00Z";
    const A_DAY_AGO: &str = "2026-03-01T12:00:00Z";
    const MORE_THAN_A_DAY_AGO: &str = "2026-03-01T11:59:59Z";

    /// Each start with what a phase without tasks then says of its split.
    const STARTS: [(&str, &str); 3] = [
        (JUST_STARTED, ", being split into tasks"),
        (A_DAY_AGO, ", being split into tasks"),
        (
            MORE_THAN_A_DAY_AGO,
            ", its split into tasks is not finished",
        ),
    ];

    /// Phase 5, which is not done, and after it Phase 9 without tasks, whose split began `since`.
    fn split_since(since: &str, status: &str, blockers: &Value, gate: Option<&str>) -> Value {
        json!([
            {"id": 5, "status": "in_progress"},
            {
                "id": 9, "status": status, "blockedBy": blockers, "upstreamGate": gate,
                "tasks": [], "splitStartedAt": since,
            },
        ])
    }

    /// What is told of the last of `phases`.
    fn last_told(phases: &Value) -> Value {
        let told = told(phases, &working(), &nothing_known());
        told["phases"].as_array().unwrap().last().unwrap().clone()
    }

    #[track_caller]
    fn assert_split_told(phases: &Value, since: &str, text: &str, mark: &str) {
        let phase = last_told(phases);
        assert_eq!(full(&phase["says"]), says(text, mark), "{phases}");
        assert_eq!(phase["splitStartedAt"], since, "{phases}");
    }

    #[test]
    fn a_pending_phase_says_so_with_and_without_blockers() {
        for (since, split) in STARTS {
            let phases = split_since(since, "pending", &json!([]), None);
            assert_split_told(&phases, since, &format!("not started{split}"), "open");
            for (gate, until) in [
                (None, ""),
                (Some(MERGED), " to be merged"),
                (Some(DEPLOYED), " to be deployed"),
            ] {
                let phases = split_since(since, "pending", &json!([5]), gate);
                let text = format!("waiting for Phase 5{until}{split}");
                assert_split_told(&phases, since, &text, "waiting");
            }
        }
    }

    #[test]
    fn a_phase_in_progress_says_so() {
        for (since, split) in STARTS {
            let phases = split_since(since, "in_progress", &json!([]), None);
            let text = format!("in progress{split}");
            assert_split_told(&phases, since, &text, "running");
            for stopped in [idle(), ended()] {
                assert_last(&phases, &stopped, &nothing_known(), &text, "other");
            }
        }
    }

    #[test]
    fn its_start_is_told_beside_another_sentence() {
        let blocked = split_since(JUST_STARTED, "in_progress", &json!([5]), None);
        let text = "in progress, but Phase 5 is not done";
        assert_split_told(&blocked, JUST_STARTED, text, "warn");

        let mut broken = split_since(JUST_STARTED, "pending", &json!([]), None);
        broken[1]["problem"] = json!("TASKS.json is missing");
        assert_split_told(&broken, JUST_STARTED, "TASKS.json is missing", "warn");
    }

    #[test]
    fn a_completed_phase_and_one_of_another_status_are_not_being_split() {
        for (status, text, mark) in [
            (json!("completed"), "done", "done"),
            (json!("on_hold"), "on hold", "other"),
            (Value::Null, "no status", "other"),
        ] {
            let mut phases = split_since(JUST_STARTED, "pending", &json!([]), None);
            phases[1]["status"] = status;
            let phase = last_told(&phases);
            assert_eq!(full(&phase["says"]), says(text, mark), "{phases}");
            assert_eq!(phase.get("splitStartedAt"), None, "{phases}");
        }
    }

    #[test]
    fn a_phase_with_tasks_even_dropped_ones_is_not_being_split() {
        for (status, task, text, mark) in [
            ("pending", "pending", "not started", "open"),
            ("pending", "dropped", "not started", "open"),
            ("in_progress", "pending", "next: Task 1", "open"),
            ("in_progress", "dropped", NO_TASK_LEFT, "open"),
        ] {
            let mut phases = split_since(JUST_STARTED, status, &json!([]), None);
            phases[1]["tasks"] = json!([{"id": 1, "status": task}]);
            let phase = last_told(&phases);
            assert_eq!(full(&phase["says"]), says(text, mark), "{phases}");
            assert_eq!(phase.get("splitStartedAt"), None, "{phases}");
        }
    }

    #[test]
    fn the_stamp_changes_only_when_the_split_becomes_late() {
        let phases = split_since(JUST_STARTED, "pending", &json!([]), None);
        let plan = plan_of(&phases);
        let stamp_after = |seconds| {
            let at = now() + SignedDuration::from_secs(seconds);
            let told = plan.told(&working(), &nothing_known(), at);
            serde_json::to_value(told).unwrap()["stamp"].clone()
        };
        let a_day_after_the_start = 23 * 60 * 60;
        assert_eq!(stamp_after(a_day_after_the_start), stamp_after(0));
        assert_ne!(stamp_after(a_day_after_the_start + 1), stamp_after(0));
        assert_eq!(
            stamp_after(a_day_after_the_start + 1),
            stamp_after(a_day_after_the_start + 1000)
        );
    }
}

mod result {
    use super::*;

    fn summary(phases: &Value, session: &SessionFacts) -> Value {
        let plan = plan_of(phases);
        serde_json::to_value(plan.told(session, &nothing_known(), now()).summary()).unwrap()
    }

    #[test]
    fn the_plan_keeps_its_fields_and_gains_the_sentences() {
        let phases = in_progress(&json!([{"id": 1, "title": "Build it", "status": "in_progress"}]));
        let mut told = told(&phases, &working(), &nothing_known());
        let mut plain = serde_json::to_value(plan_of(&phases)).unwrap();
        assert_ne!(told["stamp"], plain["stamp"]);
        told["stamp"] = Value::Null;
        plain["stamp"] = Value::Null;
        plain["phases"][0]["waitsFor"] = json!([]);
        plain["phases"][0]["says"] =
            json!({"text": "working: Build it", "mark": "running", "short": ""});
        plain["phases"][0]["tasks"][0]["says"] = says("in progress", "running");
        assert_eq!(told, plain);
    }

    #[test]
    fn the_summary_has_the_sentence_of_the_first_phase_in_progress() {
        let phases = json!([
            {"id": 1, "status": "completed"},
            {"id": 2, "status": "in_progress", "tasks": [{"id": 1, "status": "pending"}]},
            {"id": 3, "status": "in_progress"},
        ]);
        let told = told(&phases, &working(), &nothing_known());
        let summary = summary(&phases, &working());
        assert_eq!(summary["stamp"], told["stamp"]);
        assert_eq!(summary["current"]["id"], "2");
        assert_eq!(
            summary["current"]["says"],
            json!({"text": "next: Task 1", "mark": "open", "short": "next: Task 1"})
        );
        assert_eq!(summary["currentCount"], 2);
    }

    #[test]
    fn the_summary_counts_every_phase_in_one_group() {
        let phases = json!([
            {"id": 1, "status": "completed"},
            {"id": 2, "status": "completed", "tasks": [{"id": 1, "status": "pending"}]},
            {"id": 3, "status": "in_progress", "tasks": [
                {"id": 1, "status": "pending", "type": "user"},
            ]},
            {"id": 4, "status": "in_progress", "tasks": [{"id": 1, "status": "pending"}]},
            {"id": 5, "status": "in_progress", "tasks": [{"id": 1, "status": "pending"}],
                "now": {"text": "waits for you to paint", "since": "2026-03-02T11:30:00Z"}},
            {"id": 6, "status": "pending", "blockedBy": [4]},
            {"id": 7, "status": "pending"},
            {"id": 8, "status": "on_hold"},
            {"id": 9, "status": "dropped"},
        ]);
        let summary = summary(&phases, &working());
        assert_eq!(
            summary["groups"],
            json!({"waiting": 2, "work": 2, "next": 3, "completed": 1})
        );
        assert_eq!(summary["total"], 8);
    }

    #[test]
    fn the_short_form_enters_the_stamp() {
        // Only the short form of Phase 2 tells of the other gate of Phase 3.
        let stamp_beside = |other_gate: &str| {
            let phases = json!([
                {"id": 1, "status": "pending"},
                {"id": 2, "status": "pending", "blockedBy": [1], "upstreamGate": "merged"},
                {"id": 3, "status": "pending", "blockedBy": [1], "upstreamGate": other_gate},
            ]);
            let plan = plan_of(&phases);
            let mut told = plan.told(&working(), &nothing_known(), now());
            told.phases.truncate(2);
            stamp("the same", &told.phases)
        };
        assert_ne!(stamp_beside("merged"), stamp_beside("deployed"));
    }

    #[test]
    fn a_summary_without_a_phase_in_progress_has_no_sentence() {
        let phases = json!([{"id": 1, "status": "completed"}]);
        assert_eq!(summary(&phases, &working())["current"], Value::Null);
    }

    #[test]
    fn the_stamp_changes_with_the_sentences_only() {
        let phases = json!([
            {"id": 1, "status": "in_progress", "tasks": [{"id": 1, "status": "in_progress"}]},
            {"id": 2, "status": "completed", "prUrl": PULL_REQUEST},
        ]);
        let stamp = |session: &SessionFacts, github: &GithubAnswers| {
            told(&phases, session, github)["stamp"].clone()
        };
        let known = |state, checks| pull_request(state, checks);
        let first = stamp(&working(), &nothing_known());
        assert_eq!(stamp(&working(), &nothing_known()), first);
        assert_eq!(stamp(&with_item("2", "Unsaid"), &nothing_known()), first);
        assert_ne!(stamp(&idle(), &nothing_known()), first);
        let open = known(PullRequestState::Open, Checks::Passing);
        assert_ne!(stamp(&working(), &open), first);
        let still_open = known(PullRequestState::Open, Checks::Failing);
        assert_eq!(stamp(&working(), &still_open), stamp(&working(), &open));
    }

    #[test]
    fn what_a_phase_waits_for_alone_changes_the_stamp() {
        // The task left open keeps the blocker's sentence from telling of its pull request.
        let phases = json!([
            {"id": 1, "status": "completed", "prUrl": PULL_REQUEST,
             "tasks": [{"id": 1, "status": "pending"}]},
            {"id": 2, "status": "in_progress", "blockedBy": [1], "upstreamGate": "merged"},
        ]);
        let told_when = |state| {
            let github = pull_request(state, Checks::Passing);
            told(&phases, &working(), &github)
        };
        let open = told_when(PullRequestState::Open);
        let merged = told_when(PullRequestState::Merged);
        for phase in [0, 1] {
            assert_eq!(
                open["phases"][phase]["says"],
                merged["phases"][phase]["says"]
            );
        }
        assert_eq!(open["phases"][1]["waitsFor"], json!(["1"]));
        assert_eq!(merged["phases"][1]["waitsFor"], json!([]));
        assert_ne!(open["stamp"], merged["stamp"]);
    }

    #[test]
    fn a_task_that_is_dropped_changes_the_stamp() {
        let stamp = |status: &str| {
            let phases = in_progress(&json!([
                {"id": 1, "status": "pending"}, {"id": 2, "status": status},
            ]));
            told(&phases, &working(), &nothing_known())["stamp"].clone()
        };
        assert_ne!(stamp("dropped"), stamp("pending"));
    }

    #[test]
    fn a_sentence_of_a_task_alone_changes_the_stamp() {
        let phases = json!([{"id": 1, "status": "paused", "tasks": [
            {"id": 1, "status": "in_progress"},
        ]}]);
        let stamp =
            |session: &SessionFacts| told(&phases, session, &nothing_known())["stamp"].clone();
        assert_ne!(stamp(&working()), stamp(&idle()));
    }
}

mod github {
    use super::*;

    #[test]
    fn a_plan_names_each_address_it_needs_once() {
        let other_commit = COMMIT.replace("0123", "aaaa");
        let addresses = plan_of(&json!([
            {"id": 1, "status": "completed", "prUrl": PULL_REQUEST, "commitUrl": other_commit},
            {"id": 2, "status": "pending", "prUrl": "https://github.com/Made-Up/walks/pull/4/files"},
            {"id": 3, "status": "in_progress", "commitUrl": COMMIT},
            {"id": 4, "status": "pending", "commitUrl": COMMIT},
            {"id": 5, "status": "dropped", "prUrl": "https://github.com/made-up/walks/pull/5",
             "commitUrl": other_commit},
            {"id": 6, "status": "reverted", "prUrl": "https://github.com/made-up/walks/pull/6",
             "commitUrl": other_commit},
            {"id": 7, "prUrl": "https://github.com/made-up/walks/pull/7"},
            {"id": 8, "status": "pending", "prUrl": "https://example.org/pull/8"},
        ]))
        .github_addresses();
        let pull_requests: Vec<_> = addresses
            .pull_requests
            .iter()
            .map(PullRequest::url)
            .collect();
        assert_eq!(
            pull_requests,
            [PULL_REQUEST, "https://github.com/made-up/walks/pull/7"]
        );
        let commits: Vec<_> = addresses.commits.iter().map(CommitAddress::url).collect();
        assert_eq!(commits, [COMMIT]);
    }

    #[test]
    fn the_checks_of_a_pull_request_are_needed_for_an_open_phase_without_a_commit() {
        let url = |number: u32| format!("https://github.com/made-up/walks/pull/{number}");
        let addresses = plan_of(&json!([
            {"id": 1, "status": "completed", "prUrl": url(1)},
            {"id": 2, "status": "in_progress", "prUrl": url(2), "commitUrl": COMMIT},
            {"id": 3, "status": "in_progress", "prUrl": url(3)},
            {"id": 4, "status": "pending", "prUrl": url(3)},
            {"id": 5, "status": "dropped", "prUrl": url(5)},
            {"id": 6, "status": "completed", "prUrl": url(6)},
            {"id": 7, "status": "paused", "prUrl": url(6)},
        ]))
        .github_addresses();
        let checked = addresses.checked_pull_requests.iter();
        let checked: Vec<_> = checked.map(PullRequest::url).collect();
        assert_eq!(checked, [url(3), url(6)]);
    }

    #[test]
    fn an_answer_is_found_in_any_letter_case_until_it_is_taken_back() {
        let mut answers = pull_request(PullRequestState::Merged, Checks::Passing);
        let address = PullRequest::from_url("https://github.com/Made-Up/Walks/pull/4").unwrap();
        assert!(answers.pull_request(&address).is_some());
        answers.set_pull_request(&address, None);
        assert_eq!(answers.pull_request(&address), None);

        let mut answers = commit(Checks::Running);
        let address = CommitAddress::from_url(COMMIT).unwrap();
        assert_eq!(answers.commit(&address), Some(Checks::Running));
        answers.set_commit(&address, None);
        assert_eq!(answers.commit(&address), None);
    }
}

mod made_up_manifests {
    use super::*;

    #[test]
    fn a_completed_phase_with_a_task_that_was_never_closed() {
        assert_says(
            &json!([{"id": 33, "title": "Walks", "status": "completed", "tasks": [
                {"id": 12, "type": "verification", "status": "completed",
                 "review": {"outcome": "issues_found", "decision": "approved"}},
                {"id": 13, "title": "Try it", "type": "implementation", "status": "pending",
                 "blockedBy": [12]},
                {"id": 14, "type": "verification", "status": "completed",
                 "review": {"outcome": "passed", "decision": null}},
            ]}]),
            "marked done, but Task 13 is not",
            "warn",
        );
    }

    #[test]
    fn a_phase_whose_last_step_is_a_choice_that_no_task_holds() {
        let phases = json!([
            {"id": 45, "title": "Mockups", "status": "in_progress", "branch": "mockups", "tasks": [
                {"id": 1, "title": "Draw them", "status": "completed"},
                {"id": 2, "title": "Check them", "type": "verification", "status": "completed",
                 "blockedBy": [1], "review": {"outcome": "passed"}},
            ]},
        ]);
        let session = with_item("45", "Which mockup do you choose?");
        assert_last(
            &phases,
            &session,
            &nothing_known(),
            "waits for you: Which mockup do you choose?",
            "waiting",
        );
    }

    #[test]
    fn a_phase_with_every_task_completed_and_nothing_else_known() {
        let phases = in_progress(&json!([
            {"id": 1, "status": "completed"},
            {"id": 2, "type": "verification", "status": "completed", "blockedBy": [1]},
        ]));
        for session in [working(), idle(), ended()] {
            let text = "next step not planned yet · Task 2 finished";
            assert_last(&phases, &session, &nothing_known(), text, "open");
        }
    }
}
