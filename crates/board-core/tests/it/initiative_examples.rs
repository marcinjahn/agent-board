//! Planning files in the form their writers are told to use, read as the board reads them.
//!
//! `closing-steps` in `tests/fixtures/initiative` is a phase as it is planned: nothing has started,
//! and after its verification come a push, a step of the user's and a check.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::{Path, PathBuf};

use board_core::initiative::{GithubAnswers, Reading, SessionFacts};
use jiff::Timestamp;
use serde_json::{Value, json};

const PHASES: &str = "PHASES.json";
const TASKS: &str = "phase-1-search-contract/TASKS.json";
const COMMIT: &str =
    "https://github.com/made-up/walks/commit/0123456789abcdef0123456789abcdef01234567";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/initiative/closing-steps")
}

fn parsed(file: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(file).expect("readable")).expect("JSON")
}

/// What the page gets of the initiative in `directory`, for a session that has ended and before
/// GitHub has answered. Nothing in the files may have been left out.
fn told(directory: PathBuf) -> Value {
    let mut reading = Reading::new(directory);
    let now = Timestamp::now();
    reading.look(now);
    let plan = reading
        .plan()
        .told(&SessionFacts::default(), &GithubAnswers::default(), now);
    let told = serde_json::to_value(plan).expect("serializes");
    let phase = &told["phases"][0];
    for unusable in [
        &told["problem"],
        &told["leftOut"],
        &phase["problem"],
        &phase["leftOut"],
    ] {
        assert_eq!(unusable, &Value::Null, "{told}");
    }
    told
}

/// What the example's phase says once its tasks have these statuses, in their order.
fn says_with(phase: &Value, statuses: [&str; 6]) -> Value {
    let mut phases = parsed(&fixture().join(PHASES));
    for (field, value) in phase.as_object().expect("an object") {
        phases["phases"][0][field] = value.clone();
    }
    let mut manifest = parsed(&fixture().join(TASKS));
    let tasks = manifest["tasks"].as_array_mut().expect("tasks");
    assert_eq!(tasks.len(), statuses.len());
    for (task, status) in tasks.iter_mut().zip(statuses) {
        task["status"] = json!(status);
    }

    let directory = tempfile::tempdir().expect("temporary directory");
    let tasks_file = directory.path().join(TASKS);
    fs::create_dir(tasks_file.parent().expect("a parent")).expect("phase directory");
    fs::write(directory.path().join(PHASES), phases.to_string()).expect("writes");
    fs::write(tasks_file, manifest.to_string()).expect("writes");
    told(directory.path().to_owned())["phases"][0]["says"].clone()
}

#[test]
fn the_example_as_planned_is_read_whole_and_has_not_started() {
    let told = told(fixture());

    let phase = &told["phases"][0];
    assert_eq!(
        phase["says"],
        json!({"text": "not started", "mark": "open", "short": "not started"})
    );
    let types: Vec<_> = phase["tasks"]
        .as_array()
        .expect("tasks")
        .iter()
        .map(|task| task["type"].as_str().expect("a type"))
        .collect();
    assert_eq!(
        types,
        [
            "implementation",
            "implementation",
            "verification",
            "delivery",
            "user",
            "check"
        ]
    );
}

#[test]
fn the_closing_steps_of_the_example_say_whom_the_phase_waits_for() {
    let pushed = json!({"status": "in_progress", "branch": "search", "commitUrl": COMMIT});
    let (done, now, open) = ("completed", "in_progress", "pending");

    assert_eq!(
        says_with(&pushed, [done, done, done, now, open, open]),
        json!({
            "text": "waits for CI: state not known", "mark": "waiting",
            "short": "waits for CI: state not known",
        })
    );
    assert_eq!(
        says_with(&pushed, [done, done, done, done, open, open]),
        json!({
            "text": "waits for you: Install On The Host", "mark": "waiting",
            "short": "waits for you: Install On The Host",
        })
    );
    assert_eq!(
        says_with(&pushed, [done, done, done, done, done, now]),
        json!({
            "text": "its session has ended · Check The Host", "mark": "other",
            "short": "its session has ended",
        })
    );
}
