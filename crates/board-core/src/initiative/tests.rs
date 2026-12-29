use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, symlink};
use std::os::unix::net::UnixListener;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime};

use rustix::fs::{CWD, FileType, Mode, mknodat};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

const MIB: usize = 1024 * 1024;

/// The address of a made-up commit.
const COMMIT: &str =
    "https://github.com/made-up/walks/commit/0123456789abcdef0123456789abcdef01234567";

/// A made-up initiative directory, with room beside it for what lies outside.
struct Fixture {
    dir: TempDir,
}

impl Fixture {
    /// An initiative directory without any file.
    fn empty() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("made-up")).unwrap();
        Self { dir }
    }

    fn with_phases(phases: &Value) -> Self {
        let fixture = Self::empty();
        fixture.write_phases(phases);
        fixture
    }

    /// One phase `1` in the directory `one`, with one task.
    fn with_one_task() -> Self {
        let fixture = Self::with_phases(&json!([{"id": 1, "dir": "one"}]));
        fixture.write_tasks("one", &json!([{"id": 1, "title": "first"}]));
        fixture
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("made-up")
    }

    fn outside(&self) -> PathBuf {
        self.dir.path().join("outside")
    }

    fn write_phases(&self, phases: &Value) {
        self.write("PHASES.json", &json!({"phases": phases}).to_string());
    }

    fn write_tasks(&self, dir: &str, tasks: &Value) {
        self.write(
            &format!("{dir}/TASKS.json"),
            &json!({"tasks": tasks}).to_string(),
        );
    }

    fn write(&self, name: &str, content: &str) {
        let path = self.root().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// Sets when the file last changed, to the time `at(second)`.
    fn date(&self, name: &str, second: i64) {
        let file = File::options()
            .write(true)
            .open(self.root().join(name))
            .unwrap();
        let since_epoch = Duration::from_secs(at(second).as_second().unsigned_abs());
        file.set_modified(SystemTime::UNIX_EPOCH + since_epoch)
            .unwrap();
    }

    fn remove(&self, name: &str) {
        fs::remove_file(self.root().join(name)).unwrap();
    }

    fn make_fifo(&self, name: &str) {
        let mode = Mode::RUSR | Mode::WUSR;
        mknodat(CWD, self.root().join(name), FileType::Fifo, mode, 0).unwrap();
    }

    fn check(&self) -> Result<String, Problem> {
        check(self.root().to_str().unwrap())
    }

    /// A new reading after one look.
    fn read(&self) -> Reading {
        let mut reading = Reading::new(self.root());
        reading.look(at(0));
        reading
    }
}

fn at(second: i64) -> Timestamp {
    Timestamp::new(1_765_782_345 + second, 0).unwrap()
}

fn plan(reading: &Reading) -> Value {
    serde_json::to_value(reading.plan()).unwrap()
}

fn summary(reading: &Reading) -> Value {
    serde_json::to_value(reading.plan().summary()).unwrap()
}

/// What is told of the plan at `at(second)`, for a session that has ended.
fn told(reading: &Reading, second: i64) -> Value {
    let session = SessionFacts::default();
    let github = GithubAnswers::default();
    serde_json::to_value(reading.plan().told(&session, &github, at(second))).unwrap()
}

/// The time `at(second)` as the plan has it.
fn shown(second: i64) -> String {
    format_seconds(at(second))
}

fn stamp(reading: &Reading) -> String {
    plan(reading)["stamp"].as_str().unwrap().to_owned()
}

/// The plan's first phase as read from `phase`.
fn reduced_phase(phase: &Value) -> Value {
    plan(&Fixture::with_phases(&json!([phase])).read())["phases"][0].clone()
}

/// The first task as read from `task`.
fn reduced_task(task: &Value) -> Value {
    let fixture = Fixture::with_one_task();
    fixture.write_tasks("one", &json!([task]));
    plan(&fixture.read())["phases"][0]["tasks"][0].clone()
}

/// Runs `work` on a thread of its own and fails when it does not end.
fn within_time_limit<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, finished) = mpsc::channel();
    thread::spawn(move || done.send(work()));
    finished
        .recv_timeout(Duration::from_secs(5))
        .expect("the reader is not held")
}

/// `document` as JSON, filled up with spaces to `bytes`.
fn filled_to(document: &Value, bytes: usize) -> String {
    let mut text = document.to_string();
    text.push_str(&" ".repeat(bytes - text.len()));
    text
}

mod reduction {
    use super::*;

    #[test]
    fn the_plan_has_the_shown_fields_of_phases_and_tasks() {
        let fixture = Fixture::empty();
        fixture.write(
            "PHASES.json",
            &json!({"initiative": "remote-control", "phases": [{
                "id": 7, "title": "Seven", "dir": "seven", "status": "in_progress",
                "blockedBy": [5, "6b"], "upstreamGate": "merged", "branch": "phase-7",
                "prUrl": "https://example.org/pull/7",
                "commitUrl": COMMIT, "startedAt": "2026-01-05T09:00:00Z",
                "completedAt": "2026-01-06T17:30:00Z", "description": "What seven brings.",
            }]})
            .to_string(),
        );
        fixture.write_tasks(
            "seven",
            &json!([{
                "id": 3, "title": "Check it", "type": "verification", "model": "opus",
                "status": "completed", "blockedBy": [1, 2],
                "review": {"outcome": "issues_found", "decision": "approved"},
                "startedAt": "2026-01-05T10:00:00Z", "completedAt": "2026-01-05T11:00:00Z",
                "description": "What the check finds.",
            }]),
        );
        fixture.date("PHASES.json", -20);
        fixture.date("seven/TASKS.json", -10);
        let reading = fixture.read();
        assert_eq!(
            plan(&reading),
            json!({
                "slug": "remote-control", "stamp": stamp(&reading), "problem": null,
                "changed": shown(-20), "leftOut": null,
                "phases": [{
                    "id": "7", "title": "Seven", "status": "in_progress",
                    "blockedBy": ["5", "6b"], "upstreamGate": "merged", "branch": "phase-7",
                    "prUrl": "https://example.org/pull/7", "commitUrl": COMMIT,
                    "startedAt": "2026-01-05T09:00:00Z", "completedAt": "2026-01-06T17:30:00Z",
                    "description": "What seven brings.",
                    "changed": shown(-10), "leftOut": null,
                    "tasks": [{
                        "id": "3", "title": "Check it", "type": "verification", "model": "opus",
                        "status": "completed", "blockedBy": ["1", "2"],
                        "outcome": "issues_found", "decision": "approved",
                        "startedAt": "2026-01-05T10:00:00Z",
                        "completedAt": "2026-01-05T11:00:00Z",
                        "description": "What the check finds.",
                    }],
                    "problem": null,
                }],
            })
        );
        assert_eq!(
            summary(&reading),
            json!({
                "slug": "remote-control", "stamp": stamp(&reading), "total": 1,
                "counts": {"in_progress": 1},
                "current": {
                    "id": "7", "title": "Seven", "done": 1, "total": 1, "split": true,
                    "changed": shown(-10),
                },
                "currentCount": 1, "problem": null,
            })
        );
    }

    #[test]
    fn missing_and_wrongly_typed_values_are_null() {
        let empty = json!({
            "id": "1", "title": null, "status": null, "blockedBy": [], "upstreamGate": null,
            "branch": null, "prUrl": null, "commitUrl": null, "startedAt": null,
            "completedAt": null, "description": null, "tasks": null, "leftOut": null,
            "problem": null,
        });
        assert_eq!(reduced_phase(&json!({"id": 1, "dir": "one"})), empty);
        assert_eq!(
            reduced_phase(&json!({
                "id": 1, "dir": "one", "title": 5, "status": ["completed"], "blockedBy": "2",
                "upstreamGate": {}, "branch": true, "prUrl": 1, "commitUrl": [],
                "startedAt": 1, "completedAt": "yesterday", "description": {},
            })),
            empty
        );
        let empty = json!({
            "id": "1", "title": null, "type": null, "model": null, "status": null,
            "blockedBy": [], "outcome": null, "decision": null, "startedAt": null,
            "completedAt": null, "description": null,
        });
        assert_eq!(reduced_task(&json!({"id": 1})), empty);
        assert_eq!(
            reduced_task(&json!({
                "id": 1, "title": [], "type": 1, "model": {}, "status": 0, "blockedBy": {"1": 2},
                "review": "passed", "startedAt": [], "completedAt": "2026-01-05",
                "description": 7,
            })),
            empty
        );
        assert_eq!(
            reduced_task(&json!({"id": 1, "review": {"outcome": 1, "decision": []}})),
            empty
        );
    }

    #[test]
    fn what_is_no_object_or_has_no_id_is_left_out() {
        let fixture = Fixture::with_phases(&json!([
            null, 3, "4", [], {}, {"id": null}, {"id": ""}, {"id": true}, {"id": [1]},
            {"id": "kept", "dir": "one", "blockedBy": [null, {}, "a", 1.5, ""]},
        ]));
        fixture.write_tasks("one", &json!([1, {"title": "none"}, {"id": 2}]));
        let plan = plan(&fixture.read());
        assert_eq!(plan["phases"].as_array().unwrap().len(), 1);
        assert_eq!(plan["phases"][0]["id"], "kept");
        assert_eq!(plan["phases"][0]["blockedBy"], json!(["a", "1.5"]));
        assert_eq!(plan["phases"][0]["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(plan["phases"][0]["tasks"][0]["id"], "2");
    }

    #[test]
    fn unknown_words_and_a_sentence_as_decision_are_kept_as_text() {
        let phase = reduced_phase(
            &json!({"id": 1, "dir": "one", "status": "on hold", "upstreamGate": "asked"}),
        );
        assert_eq!(phase["status"], "on hold");
        assert_eq!(phase["upstreamGate"], "asked");
        let task = reduced_task(&json!({
            "id": 1, "status": "paused", "type": "spike",
            "review": {"outcome": "unclear", "decision": "Approved, but rename the field."},
        }));
        assert_eq!(task["status"], "paused");
        assert_eq!(task["type"], "spike");
        assert_eq!(task["outcome"], "unclear");
        assert_eq!(task["decision"], "Approved, but rename the field.");
    }

    #[test]
    fn long_texts_are_cut_at_a_character() {
        let long = "ż🚀".repeat(400);
        let cut = |chars: usize| {
            let kept: String = long.chars().take(chars - 1).collect();
            format!("{kept}…")
        };
        let phase = reduced_phase(&json!({
            "id": long, "dir": "one", "title": long, "status": long, "blockedBy": [long],
            "upstreamGate": long, "branch": long, "description": long,
        }));
        for (field, chars) in [
            ("id", 80),
            ("title", 300),
            ("status", 80),
            ("upstreamGate", 80),
            ("branch", 300),
            ("description", 300),
        ] {
            assert_eq!(phase[field], cut(chars), "{field}");
        }
        assert_eq!(phase["blockedBy"][0], cut(80));
        let task = reduced_task(&json!({
            "id": long, "title": long, "type": long, "model": long, "status": long,
            "review": {"outcome": long, "decision": long}, "description": long,
        }));
        for (field, chars) in [
            ("id", 80),
            ("title", 300),
            ("type", 80),
            ("model", 80),
            ("status", 80),
            ("outcome", 80),
            ("decision", 300),
            ("description", 300),
        ] {
            assert_eq!(task[field], cut(chars), "{field}");
        }

        let whole = "ż".repeat(300);
        assert_eq!(
            reduced_phase(&json!({"id": 1, "title": whole}))["title"],
            whole
        );
    }

    #[test]
    fn a_cut_keeps_graphemes_whole_and_leaves_no_space_before_the_ellipsis() {
        for (text, max_chars, shown) in [
            ("", 5, ""),
            ("abcde", 5, "abcde"),
            ("abcdef", 5, "abcd…"),
            ("abc def", 5, "abc…"),
            // A letter with a combining mark, two characters.
            ("abe\u{301}fgh", 5, "abe\u{301}…"),
            ("abce\u{301}f", 5, "abc…"),
            // An emoji joined of five characters.
            ("ab👨\u{200d}👩\u{200d}👧cd", 5, "ab…"),
        ] {
            assert_eq!(plan::cut(text, max_chars), shown, "{text:?}");
        }
    }

    #[test]
    fn a_recorded_time_is_told_in_utc_to_the_second() {
        for (written, told) in [
            ("2026-01-05T09:00:00Z", "2026-01-05T09:00:00Z"),
            ("2026-01-05T10:00:00+01:00", "2026-01-05T09:00:00Z"),
            ("2026-01-05T04:00:00.750-05:00", "2026-01-05T09:00:00Z"),
        ] {
            for field in ["startedAt", "completedAt"] {
                let entry = json!({"id": 1, field: written});
                assert_eq!(reduced_phase(&entry)[field], told, "{field} {written}");
                assert_eq!(reduced_task(&entry)[field], told, "{field} {written}");
            }
        }
    }

    #[test]
    fn an_unusable_time_or_description_is_left_out_whatever_the_status() {
        let left_out = json!({"entries": 0, "fields": 1});
        for (field, value) in [
            ("startedAt", json!("today")),
            ("startedAt", json!("2026-01-05T09:00:00")),
            ("completedAt", json!(1_765_782_345)),
            ("description", json!(["text"])),
        ] {
            for status in ["pending", "in_progress", "completed"] {
                let entry = json!({"id": 1, "dir": "one", "status": status, field: value});
                let fixture = Fixture::with_phases(&json!([entry]));
                fixture.write_tasks("one", &json!([entry]));
                let plan = plan(&fixture.read());
                let phase = &plan["phases"][0];
                assert_eq!(phase[field], Value::Null, "{entry}");
                assert_eq!(plan["leftOut"], left_out, "{entry}");
                assert_eq!(phase["tasks"][0][field], Value::Null, "{entry}");
                assert_eq!(phase["leftOut"], left_out, "{entry}");
            }
        }
    }

    #[test]
    fn a_time_or_description_that_is_null_is_not_left_out() {
        let entry = json!({
            "id": 1, "dir": "one", "startedAt": null, "completedAt": null, "description": null,
        });
        let fixture = Fixture::with_phases(&json!([entry]));
        fixture.write_tasks("one", &json!([entry]));
        let plan = plan(&fixture.read());
        assert_eq!(plan["leftOut"], Value::Null);
        assert_eq!(plan["phases"][0]["leftOut"], Value::Null);
    }

    #[test]
    fn a_description_is_told_as_written() {
        let entry = json!({"id": 1, "description": "You can sign in. Errors are told."});
        assert_eq!(reduced_phase(&entry)["description"], entry["description"]);
        assert_eq!(reduced_task(&entry)["description"], entry["description"]);
    }

    #[test]
    fn a_completed_phase_ended_when_recorded_or_else_when_its_tasks_last_changed() {
        let fixture = Fixture::with_phases(&json!([
            {"id": 1, "dir": "one", "status": "completed",
             "completedAt": "2026-01-05T10:00:00+01:00"},
            {"id": 2, "dir": "two", "status": "completed"},
            {"id": 3, "status": "completed"},
            {"id": 4, "dir": "four", "status": "in_progress",
             "completedAt": "2026-01-05T09:00:00Z"},
            {"id": 5, "status": "pending", "completedAt": "2026-01-05T09:00:00Z"},
        ]));
        for dir in ["one", "two", "four"] {
            fixture.write_tasks(dir, &json!([{"id": 1}]));
            fixture.date(&format!("{dir}/TASKS.json"), -10);
        }
        let reading = fixture.read();
        let told = told(&reading, 0);
        let ended: Vec<_> = (0..5)
            .map(|phase| told["phases"][phase].get("ended").cloned())
            .collect();
        let recorded = json!("2026-01-05T09:00:00Z");
        assert_eq!(
            ended,
            [Some(recorded), Some(json!(shown(-10))), None, None, None]
        );
    }

    #[test]
    fn only_a_web_address_is_an_address_of_a_pull_request() {
        let of_length = |chars: usize| {
            let start = "https://example.org/";
            format!("{start}{}", "a".repeat(chars - start.len()))
        };
        for address in [
            "http://example.org/1",
            "HTTPS://example.org/1",
            &of_length(2048),
        ] {
            assert_eq!(
                reduced_phase(&json!({"id": 1, "prUrl": address}))["prUrl"],
                address
            );
        }
        for address in [
            "",
            "javascript:alert(1)",
            "javascript://example.org/%0aalert(1)",
            "java\nscript://example.org",
            " https://example.org/1",
            "https://example.org/\u{0}",
            "https://example.org/a\tb",
            "https://example.org/\u{85}",
            "https://",
            "https:///1",
            "https:example.org",
            "//example.org/1",
            "file:///etc/hosts",
            "data:text/html,https://example.org",
            &of_length(2049),
        ] {
            assert_eq!(
                reduced_phase(&json!({"id": 1, "prUrl": address}))["prUrl"],
                Value::Null,
                "{address:?}"
            );
        }
    }

    #[test]
    fn only_the_address_of_a_commit_is_one() {
        assert_eq!(
            reduced_phase(&json!({"id": 1, "commitUrl": COMMIT}))["commitUrl"],
            COMMIT
        );
        let endless = COMMIT.replace("made-up", &"a".repeat(2048));
        for address in [
            "",
            "https://example.org/commit",
            "https://github.com/made-up/walks/pull/7",
            &COMMIT[..COMMIT.len() - 1],
            &format!("{COMMIT}/"),
            &endless,
        ] {
            let fixture = Fixture::with_phases(&json!([{"id": 1, "commitUrl": address}]));
            let plan = plan(&fixture.read());
            assert_eq!(plan["phases"][0]["commitUrl"], Value::Null, "{address}");
            assert_eq!(
                plan["leftOut"],
                json!({"entries": 0, "fields": 1}),
                "{address}"
            );
        }
    }

    #[test]
    fn what_is_left_out_of_the_phases_is_counted_in_the_plan() {
        let fixture = Fixture::with_phases(&json!([
            null, "4", {"title": 5}, {"id": true, "status": []},
            {
                "id": 1, "dir": 2, "title": 3, "status": {}, "blockedBy": [null, {}, "", "2"],
                "upstreamGate": 4, "branch": false, "prUrl": "file:///x", "commitUrl": "x",
                "startedAt": 1, "completedAt": "soon", "description": [], "notes": 5,
            },
            {"id": 2, "dir": "one", "blockedBy": 1, "branch": null},
        ]));
        fixture.write_tasks("one", &json!([{"id": 1}]));
        let plan = plan(&fixture.read());
        assert_eq!(plan["leftOut"], json!({"entries": 4, "fields": 13}));
        assert_eq!(plan["phases"][1]["leftOut"], Value::Null);
    }

    #[test]
    fn what_is_left_out_of_the_tasks_is_counted_in_their_phase() {
        let fixture = Fixture::with_one_task();
        fixture.write_tasks(
            "one",
            &json!([
                1, {"title": "no id"},
                {"id": 2, "title": [], "type": 1, "model": {}, "status": 0, "blockedBy": [[], 1]},
                {"id": 6, "startedAt": 0, "completedAt": "", "description": {}},
                {"id": 3, "review": "passed"},
                {"id": 4, "review": {"outcome": 1, "decision": [], "notes": 2}},
                {"id": 5, "review": null, "model": null, "blockedBy": null},
            ]),
        );
        let plan = plan(&fixture.read());
        assert_eq!(
            plan["phases"][0]["leftOut"],
            json!({"entries": 2, "fields": 11})
        );
        assert_eq!(plan["leftOut"], Value::Null);
    }

    #[test]
    fn what_is_only_shortened_is_not_left_out() {
        let long = "x".repeat(5000);
        let many: Vec<_> = (0..1000).collect();
        let fixture = Fixture::with_phases(&json!([
            {"id": long, "dir": "one", "title": long, "blockedBy": many},
        ]));
        fixture.write_tasks("one", &json!([{"id": 1, "title": long, "blockedBy": many}]));
        let plan = plan(&fixture.read());
        assert_eq!(plan["leftOut"], Value::Null);
        assert_eq!(plan["phases"][0]["leftOut"], Value::Null);
    }

    #[test]
    fn a_manifest_without_the_newer_fields_is_reduced_as_before() {
        let fixture = Fixture::with_phases(&json!([{
            "id": 3, "title": "Three", "dir": "three", "status": "completed", "blockedBy": [2],
            "upstreamGate": "none", "branch": null, "prUrl": null, "repo": "made-up",
        }]));
        fixture.write_tasks(
            "three",
            &json!([{
                "id": 1, "file": "01.md", "title": "Build", "type": "implementation",
                "model": "sonnet", "status": "completed", "blockedBy": [],
            }]),
        );
        fixture.date("PHASES.json", -20);
        fixture.date("three/TASKS.json", -10);
        let plan = plan(&fixture.read());
        assert_eq!(plan["leftOut"], Value::Null);
        assert_eq!(
            plan["phases"][0],
            json!({
                "id": "3", "title": "Three", "status": "completed", "blockedBy": ["2"],
                "upstreamGate": "none", "branch": null, "prUrl": null, "commitUrl": null,
                "startedAt": null, "completedAt": null, "description": null,
                "changed": shown(-10), "leftOut": null, "problem": null,
                "tasks": [{
                    "id": "1", "title": "Build", "type": "implementation", "model": "sonnet",
                    "status": "completed", "blockedBy": [], "outcome": null, "decision": null,
                    "startedAt": null, "completedAt": null, "description": null,
                }],
            })
        );
    }

    #[test]
    fn no_other_field_of_the_files_is_shown() {
        const MARKER: &str = "NOT-SHOWN";
        let fixture = Fixture::empty();
        fixture.write(
            "PHASES.json",
            &json!({
                "initiative": "made-up", "prd": MARKER, MARKER: 1, "notes": [MARKER],
                "phases": [{
                    "id": 1, "dir": format!("dir-{MARKER}"), "status": "in_progress",
                    "title": {"text": MARKER}, "repo": MARKER, "notes": MARKER,
                    "startedAt": MARKER, "description": {"text": MARKER},
                    "deployability": {"why": MARKER}, "annotations": [MARKER], MARKER: MARKER,
                }, {"id": 2, "dir": format!("../{MARKER}")}],
            })
            .to_string(),
        );
        fixture.write_tasks(
            &format!("dir-{MARKER}"),
            &json!([{
                "id": 1, "file": MARKER, "notes": MARKER, "validation": [MARKER],
                "deviations": MARKER, "commit": MARKER, MARKER: MARKER,
                "review": {
                    "outcome": "passed", "decisionNote": MARKER, "reportFile": MARKER,
                    "findings": [MARKER],
                },
            }]),
        );
        let reading = fixture.read();
        assert_eq!(plan(&reading)["phases"][0]["tasks"][0]["outcome"], "passed");
        for shown in [plan(&reading), summary(&reading)] {
            assert!(!shown.to_string().contains(MARKER), "{shown}");
        }
    }

    #[test]
    fn nothing_of_a_dropped_or_reverted_phase_is_shown() {
        const MARKER: &str = "NOT-SHOWN";
        let phase = |status: &str| {
            json!({
                "id": format!("{status}-{MARKER}"), "title": MARKER, "dir": status,
                "status": status, "branch": MARKER,
            })
        };
        let fixture = Fixture::with_phases(&json!([
            phase("dropped"), {"id": "kept", "dir": "kept"}, phase("reverted"),
        ]));
        for dir in ["dropped", "reverted"] {
            fixture.write_tasks(dir, &json!([{"id": 1, "title": MARKER}]));
        }
        let reading = fixture.read();
        let phases = plan(&reading)["phases"].clone();
        assert_eq!(phases.as_array().unwrap().len(), 1);
        assert_eq!(phases[0]["id"], "kept");
        for shown in [plan(&reading), summary(&reading)] {
            assert!(!shown.to_string().contains(MARKER), "{shown}");
        }
    }

    #[test]
    fn unusable_fields_of_a_dropped_phase_are_left_out() {
        let fixture = Fixture::with_phases(&json!([
            {"id": 1, "status": "dropped", "title": 5, "blockedBy": [{}]},
        ]));
        let plan = plan(&fixture.read());
        assert_eq!(plan["phases"], json!([]));
        assert_eq!(plan["leftOut"], json!({"entries": 0, "fields": 2}));
    }

    #[test]
    fn the_name_falls_back_to_the_last_part_of_the_directory() {
        for document in [
            json!({"phases": []}),
            json!({"phases": [], "initiative": 5}),
            json!({"phases": [], "initiative": " "}),
            json!([]),
        ] {
            let fixture = Fixture::empty();
            fixture.write("PHASES.json", &document.to_string());
            assert_eq!(summary(&fixture.read())["slug"], "made-up", "{document}");
        }
        assert_eq!(
            summary(&Reading::new(PathBuf::from("/made/up")))["slug"],
            "up"
        );
    }

    #[test]
    fn repeated_keys_and_ids_are_harmless() {
        let fixture = Fixture::empty();
        fixture.write(
            "PHASES.json",
            r#"{"phases": 1, "phases": [
                {"id": 1, "id": 2, "dir": "../x", "dir": "one"}, {"id": 2, "dir": "one"}]}"#,
        );
        fixture.write_tasks("one", &json!([{"id": 1}, {"id": 1}]));
        let plan = plan(&fixture.read());
        for index in [0, 1] {
            assert_eq!(plan["phases"][index]["id"], "2");
            assert_eq!(plan["phases"][index]["problem"], Value::Null);
            assert_eq!(plan["phases"][index]["tasks"].as_array().unwrap().len(), 2);
        }
    }

    #[test]
    fn blocking_ids_are_limited_to_what_can_block() {
        let many: Vec<_> = (0..100_000).collect();
        let phase = reduced_phase(&json!({"id": 1, "blockedBy": many}));
        assert_eq!(phase["blockedBy"].as_array().unwrap().len(), 500);
        let task = reduced_task(&json!({"id": 1, "blockedBy": many}));
        assert_eq!(task["blockedBy"].as_array().unwrap().len(), 200);
    }
}

mod split {
    use super::*;

    const STARTED: &str = "2025-12-15T06:00:00Z";

    /// An initiative with one pending phase, whose `TASKS.json` is `tasks_file`.
    fn pending_with(tasks_file: &Value) -> Fixture {
        let phases = json!([{"id": 1, "dir": "one", "status": "pending"}]);
        let fixture = Fixture::with_phases(&phases);
        fixture.write("one/TASKS.json", &tasks_file.to_string());
        fixture
    }

    /// The phase as told at `at(0)`, read from a `TASKS.json` without tasks that says `value`.
    fn phase_started(value: &Value) -> Value {
        let tasks_file = json!({"splitStartedAt": value, "tasks": []});
        told(&pending_with(&tasks_file).read(), 0)["phases"][0].clone()
    }

    #[test]
    fn a_start_with_any_offset_is_told_in_utc_to_the_second() {
        for written in [STARTED, "2025-12-15T08:00:00.75+02:00"] {
            let phase = phase_started(&json!(written));
            assert_eq!(phase["splitStartedAt"], STARTED, "{written}");
            assert_eq!(phase["leftOut"], Value::Null, "{written}");
        }
    }

    #[test]
    fn what_is_no_time_is_left_out_and_counted() {
        for value in [
            json!(5),
            json!({}),
            json!(""),
            json!("soon"),
            json!("2025-12-15"),
        ] {
            let phase = phase_started(&value);
            assert_eq!(phase.get("splitStartedAt"), None, "{value}");
            assert_eq!(
                phase["leftOut"],
                json!({"entries": 0, "fields": 1}),
                "{value}"
            );
        }
    }

    #[test]
    fn a_start_more_than_five_minutes_ahead_is_left_out_and_counted() {
        let usable = phase_started(&json!(shown(300)));
        assert_eq!(usable["splitStartedAt"], shown(300));
        assert_eq!(usable["leftOut"], Value::Null);

        let ahead = phase_started(&json!(shown(301)));
        assert_eq!(ahead.get("splitStartedAt"), None);
        assert_eq!(ahead["leftOut"], json!({"entries": 0, "fields": 1}));
    }

    #[test]
    fn a_start_is_judged_when_its_file_is_read() {
        let tasks_file = json!({"splitStartedAt": shown(600), "tasks": []});
        let fixture = pending_with(&tasks_file);
        let mut reading = fixture.read();
        reading.look(at(1000));
        let phase = &told(&reading, 1000)["phases"][0];
        assert_eq!(phase.get("splitStartedAt"), None);
        assert_eq!(phase["leftOut"], json!({"entries": 0, "fields": 1}));
    }

    #[test]
    fn a_missing_or_null_start_is_not_left_out() {
        for tasks_file in [
            json!({"tasks": []}),
            json!({"splitStartedAt": null, "tasks": []}),
        ] {
            let phase = &told(&pending_with(&tasks_file).read(), 0)["phases"][0];
            assert_eq!(phase.get("splitStartedAt"), None, "{tasks_file}");
            assert_eq!(phase["leftOut"], Value::Null, "{tasks_file}");
        }
    }

    #[test]
    fn an_unusable_start_counts_with_the_unusable_fields_of_the_tasks() {
        let tasks_file = json!({"splitStartedAt": "soon", "tasks": [{"id": 1, "title": 5}]});
        let phase = &told(&pending_with(&tasks_file).read(), 0)["phases"][0];
        assert_eq!(phase["leftOut"], json!({"entries": 0, "fields": 2}));
    }

    #[test]
    fn a_start_beside_tasks_means_nothing() {
        let tasks_file = json!({"splitStartedAt": STARTED, "tasks": [{"id": 1}]});
        let phase = &told(&pending_with(&tasks_file).read(), 0)["phases"][0];
        assert_eq!(phase.get("splitStartedAt"), None);
        assert_eq!(phase["leftOut"], Value::Null);
        assert_eq!(phase["says"]["text"], "not started");
    }

    #[test]
    fn a_split_that_is_given_up_is_no_problem_and_can_start_again() {
        let split = json!({"splitStartedAt": STARTED, "tasks": []}).to_string();
        let fixture = pending_with(&json!({"splitStartedAt": STARTED, "tasks": []}));
        let mut reading = fixture.read();
        let phase = |reading: &Reading| told(reading, 0)["phases"][0].clone();
        let being_split = "not started, being split into tasks";
        assert_eq!(phase(&reading)["says"]["text"], being_split);

        fixture.write_tasks("one", &json!([]));
        reading.look(at(1));
        let given_up = phase(&reading);
        assert_eq!(given_up["problem"], Value::Null);
        assert_eq!(given_up.get("splitStartedAt"), None);
        let not_split = "not started, not split into tasks yet";
        assert_eq!(given_up["says"]["text"], not_split);

        fixture.write("one/TASKS.json", &split);
        reading.look(at(2));
        assert_eq!(phase(&reading)["says"]["text"], being_split);
    }
}

mod now_line {
    use super::*;

    const WAITS: &str = "Waits for the vote on the colours";
    const NEXT: &str = "next: Task 1 Build it";

    /// An initiative with one phase in progress, whose `TASKS.json` has a task and says `now`.
    fn with_line(now: &Value) -> Fixture {
        let phases = json!([{"id": 1, "dir": "one", "status": "in_progress"}]);
        let fixture = Fixture::with_phases(&phases);
        let tasks = json!([{"id": 1, "title": "Build it", "status": "pending"}]);
        let tasks_file = json!({"now": now, "tasks": tasks});
        fixture.write("one/TASKS.json", &tasks_file.to_string());
        fixture
    }

    /// The phase as told at `at(0)`, read from a `TASKS.json` that says `now`.
    fn phase_with(now: &Value) -> Value {
        told(&with_line(now).read(), 0)["phases"][0].clone()
    }

    #[test]
    fn it_is_told_in_the_sentence_of_its_phase_alone() {
        let phase = phase_with(&json!({"text": WAITS, "since": shown(-60)}));
        assert_eq!(
            phase["says"],
            json!({"text": WAITS, "mark": "waiting", "short": WAITS})
        );
        assert_eq!(phase["leftOut"], Value::Null);
        assert_eq!(phase.get("now"), None);
    }

    #[test]
    fn one_that_cannot_be_used_is_left_out_and_counted_once() {
        let since = shown(-60);
        for now in [
            json!(WAITS),
            json!({}),
            json!({"since": since}),
            json!({"text": 5, "since": since}),
            json!({"text": " ", "since": since}),
            json!({"text": WAITS}),
            json!({"text": WAITS, "since": 5}),
            json!({"text": WAITS, "since": "soon"}),
        ] {
            let phase = phase_with(&now);
            assert_eq!(phase["says"]["text"], NEXT, "{now}");
            let left_out = json!({"entries": 0, "fields": 1});
            assert_eq!(phase["leftOut"], left_out, "{now}");
        }
    }

    #[test]
    fn null_is_not_left_out() {
        let phase = phase_with(&Value::Null);
        assert_eq!(phase["says"]["text"], NEXT);
        assert_eq!(phase["leftOut"], Value::Null);
    }

    #[test]
    fn one_from_the_future_is_kept_until_its_time_comes() {
        let reading = with_line(&json!({"text": WAITS, "since": shown(600)})).read();
        for (second, text) in [(599, NEXT), (600, WAITS)] {
            let phase = &told(&reading, second)["phases"][0];
            assert_eq!(phase["says"]["text"], text);
            assert_eq!(phase["leftOut"], Value::Null);
        }
    }
}

mod task_result {
    use super::*;

    #[test]
    fn it_is_shown_and_cut_at_300_characters() {
        let whole = "ż".repeat(300);
        let cut = format!("{}…", "ż".repeat(299));
        for (written, shown) in [
            ("The page is drawn.".to_owned(), "The page is drawn."),
            (whole.clone(), whole.as_str()),
            (format!("{whole}ż"), cut.as_str()),
        ] {
            let task = reduced_task(&json!({"id": 1, "result": written}));
            assert_eq!(task["result"], shown);
        }
    }

    #[test]
    fn a_task_without_one_does_not_have_the_field() {
        for task in [json!({"id": 1}), json!({"id": 1, "result": null})] {
            assert_eq!(reduced_task(&task).get("result"), None, "{task}");
        }
    }

    #[test]
    fn one_that_is_no_text_is_left_out_and_counted() {
        let fixture = Fixture::with_one_task();
        fixture.write_tasks("one", &json!([{"id": 1, "result": {}}]));
        let phase = plan(&fixture.read())["phases"][0].clone();
        assert_eq!(phase["tasks"][0].get("result"), None);
        assert_eq!(phase["leftOut"], json!({"entries": 0, "fields": 1}));
    }

    #[test]
    fn it_changes_no_sentence() {
        let sentences = |result: &Value| {
            let phases = json!([{"id": 1, "dir": "one", "status": "in_progress"}]);
            let fixture = Fixture::with_phases(&phases);
            let task = json!({"id": 1, "status": "completed", "result": result});
            fixture.write_tasks("one", &json!([task]));
            let phase = told(&fixture.read(), 0)["phases"][0].clone();
            (phase["says"].clone(), phase["tasks"][0]["says"].clone())
        };
        assert_eq!(sentences(&json!("Drawn.")), sentences(&Value::Null));
    }
}

mod counting {
    use super::*;

    fn summary_of(statuses: &[&str]) -> Value {
        let phases: Vec<_> = statuses
            .iter()
            .enumerate()
            .map(|(id, status)| json!({"id": id, "dir": "none", "status": status}))
            .collect();
        summary(&Fixture::with_phases(&json!(phases)).read())
    }

    #[test]
    fn no_phases_count_as_nothing() {
        let summary = summary_of(&[]);
        assert_eq!(summary["total"], 0);
        assert_eq!(summary["counts"], json!({}));
        assert_eq!(summary["current"], Value::Null);
        assert_eq!(summary["currentCount"], 0);
        assert_eq!(summary["problem"], Value::Null);
    }

    #[test]
    fn dropped_and_reverted_phases_are_in_no_count() {
        let summary = summary_of(&["completed", "reverted", "dropped", "pending", "on hold"]);
        assert_eq!(summary["total"], 3);
        assert_eq!(
            summary["counts"],
            json!({"completed": 1, "pending": 1, "on hold": 1})
        );
        assert_eq!(summary["current"], Value::Null);
        assert_eq!(summary["currentCount"], 0);
    }

    #[test]
    fn the_first_phase_in_progress_is_the_current_one() {
        let one = summary_of(&["completed", "in_progress"]);
        assert_eq!(
            one["current"],
            json!({"id": "1", "title": null, "done": 0, "total": 0, "split": false})
        );
        assert_eq!(one["currentCount"], 1);

        let four = summary_of(&[
            "pending",
            "in_progress",
            "in_progress",
            "completed",
            "in_progress",
            "in_progress",
        ]);
        assert_eq!(four["current"]["id"], "1");
        assert_eq!(four["currentCount"], 4);
        assert_eq!(four["total"], 6);
    }

    #[test]
    fn only_completed_tasks_are_done() {
        let fixture =
            Fixture::with_phases(&json!([{"id": 1, "dir": "one", "status": "in_progress"}]));
        fixture.write_tasks(
            "one",
            &json!([
                {"id": 1, "status": "completed"}, {"id": 2, "status": "completed"},
                {"id": 3, "status": "dropped"}, {"id": 4, "status": "reverted"},
                {"id": 5, "status": "in_progress"}, {"id": 6, "status": "done"}, {"id": 7},
            ]),
        );
        let reading = fixture.read();
        let current = &summary(&reading)["current"];
        assert_eq!(current["done"], 2);
        assert_eq!(current["total"], 5);
        assert_eq!(current["split"], true);
        let phase = &plan(&reading)["phases"][0];
        let tasks = phase["tasks"].as_array().unwrap();
        let ids: Vec<_> = tasks.iter().map(|task| &task["id"]).collect();
        assert_eq!(ids, ["1", "2", "5", "6", "7"]);
        assert_eq!(phase.get("dropped"), None);
    }

    #[test]
    fn a_phase_whose_tasks_were_all_dropped_is_split_and_has_none() {
        let fixture =
            Fixture::with_phases(&json!([{"id": 1, "dir": "one", "status": "in_progress"}]));
        fixture.write_tasks(
            "one",
            &json!([
                {"id": 1, "status": "dropped", "title": 5}, {"id": 2, "status": "reverted"},
            ]),
        );
        let reading = fixture.read();
        let phase = &plan(&reading)["phases"][0];
        assert_eq!(phase["tasks"], json!([]));
        assert_eq!(phase["leftOut"], json!({"entries": 0, "fields": 1}));
        let current = &summary(&reading)["current"];
        assert_eq!(current["done"], 0);
        assert_eq!(current["total"], 0);
        assert_eq!(current["split"], true);
    }

    #[test]
    fn any_text_can_be_a_counted_status() {
        let long = "x".repeat(5000);
        let summary = summary_of(&["__proto__", "constructor", "", "a\"b\u{0}", &long]);
        assert_eq!(summary["total"], 5);
        let counts = summary["counts"].as_object().unwrap();
        assert_eq!(counts.len(), 5);
        assert_eq!(counts["__proto__"], 1);
        assert!(counts.keys().all(|status| status.chars().count() <= 80));
    }
}

mod naming {
    use super::*;

    #[test]
    fn a_named_directory_gives_its_canonical_path() {
        let fixture = Fixture::with_phases(&json!([]));
        let link = fixture.dir.path().join("link");
        symlink(fixture.root(), &link).unwrap();
        let canonical = fs::canonicalize(fixture.root()).unwrap();
        for named in [
            fixture.root(),
            link,
            fixture.dir.path().join("made-up/../made-up/."),
        ] {
            assert_eq!(
                check(named.to_str().unwrap()).as_deref(),
                Ok(canonical.to_str().unwrap())
            );
        }
    }

    #[test]
    fn what_is_no_initiative_directory_is_refused() {
        let fixture = Fixture::empty();
        for path in ["", "relative/directory", ".", "~/made-up"] {
            assert_eq!(check(path), Err(Problem::NotAbsolute), "{path:?}");
        }
        let missing = fixture.dir.path().join("missing");
        assert_eq!(
            check(missing.to_str().unwrap()),
            Err(Problem::DirectoryMissing)
        );
        assert_eq!(check("/made\0up"), Err(Problem::DirectoryUnreadable));
        assert_eq!(
            check(&format!("/{}", "a/".repeat(5000))),
            Err(Problem::DirectoryMissing)
        );
        assert_eq!(fixture.check(), Err(Problem::Missing(PlanningFile::Phases)));

        fixture.write("PHASES.json", "{}");
        let file = fixture.root().join("PHASES.json");
        assert_eq!(check(file.to_str().unwrap()), Err(Problem::NotADirectory));
        assert_eq!(fixture.check(), Err(Problem::NoList(PlanningFile::Phases)));
        fixture.write("PHASES.json", r#"{"phases": {"1": {}}}"#);
        assert_eq!(fixture.check(), Err(Problem::NoList(PlanningFile::Phases)));
        fixture.write("PHASES.json", r#"{"phases": ["#);
        assert_eq!(
            fixture.check(),
            Err(Problem::InvalidJson(PlanningFile::Phases))
        );
    }

    #[test]
    fn a_directory_whose_real_path_is_no_text_is_refused() {
        let fixture = Fixture::empty();
        let odd = fixture
            .dir
            .path()
            .join(std::ffi::OsStr::from_bytes(b"odd-\xff"));
        fs::create_dir(&odd).unwrap();
        fs::write(odd.join("PHASES.json"), r#"{"phases": []}"#).unwrap();
        let link = fixture.dir.path().join("link");
        symlink(&odd, &link).unwrap();
        assert_eq!(check(link.to_str().unwrap()), Err(Problem::PathNotText));
    }
}

mod bounds {
    use super::*;

    /// The reason in the first phase's own row, with its tasks null.
    fn problem_of_first_phase(fixture: &Fixture) -> Value {
        let reading = fixture.read();
        assert_eq!(summary(&reading)["problem"], Value::Null);
        let phase = plan(&reading)["phases"][0].clone();
        assert_eq!(phase["tasks"], Value::Null);
        phase["problem"].clone()
    }

    #[test]
    fn a_phases_file_is_read_up_to_its_size_limit() {
        let fixture = Fixture::empty();
        let document = json!({"phases": [{"id": 1, "dir": "one"}]});
        fixture.write("PHASES.json", &filled_to(&document, 4 * MIB));
        assert!(fixture.check().is_ok());
        fixture.write("PHASES.json", &filled_to(&document, 4 * MIB + 1));
        assert_eq!(
            fixture.check(),
            Err(Problem::TooLarge(PlanningFile::Phases))
        );
        let reading = fixture.read();
        assert_eq!(
            summary(&reading)["problem"]["reason"],
            "PHASES.json is too large"
        );
        assert_eq!(plan(&reading)["phases"], json!([]));
    }

    #[test]
    fn an_enormous_file_is_refused_unread() {
        let fixture = Fixture::empty();
        let file = File::create(fixture.root().join("PHASES.json")).unwrap();
        file.set_len(1 << 40).unwrap();
        let checked = within_time_limit(move || fixture.check());
        assert_eq!(checked, Err(Problem::TooLarge(PlanningFile::Phases)));
    }

    #[test]
    fn a_tasks_file_is_read_up_to_its_size_limit() {
        let fixture = Fixture::with_one_task();
        let document = json!({"tasks": [{"id": 1}]});
        fixture.write("one/TASKS.json", &filled_to(&document, MIB));
        let phase = plan(&fixture.read())["phases"][0].clone();
        assert_eq!(phase["tasks"][0]["id"], "1");
        assert_eq!(phase["problem"], Value::Null);
        fixture.write("one/TASKS.json", &filled_to(&document, MIB + 1));
        assert_eq!(problem_of_first_phase(&fixture), "TASKS.json is too large");
    }

    #[test]
    fn all_tasks_files_together_are_read_up_to_their_size_limit() {
        let phases: Vec<_> = (0..18)
            .map(|id| json!({"id": id, "dir": format!("phase-{id}")}))
            .collect();
        let fixture = Fixture::with_phases(&json!(phases));
        let full = filled_to(&json!({"tasks": []}), MIB);
        for id in 0..16 {
            fixture.write(&format!("phase-{id}/TASKS.json"), &full);
        }
        let mut reading = fixture.read();
        assert!(
            plan(&reading)["phases"]
                .as_array()
                .unwrap()
                .iter()
                .all(|phase| phase["problem"] == Value::Null)
        );

        fixture.write_tasks("phase-16", &json!([]));
        // Files that did not change count as well.
        for _ in 0..2 {
            reading.look(at(1));
            let plan = plan(&reading);
            assert_eq!(plan["phases"][15]["tasks"], json!([]));
            assert_eq!(plan["phases"][16]["tasks"], Value::Null);
            assert_eq!(
                plan["phases"][16]["problem"],
                "the TASKS.json files of the initiative are too large together"
            );
            assert_eq!(plan["phases"][17]["problem"], Value::Null);
        }
    }

    #[test]
    fn the_tasks_file_of_a_dropped_phase_is_not_opened() {
        let dropped = |dir: &str| json!({"id": dir, "dir": dir, "status": "dropped"});
        let mut phases = vec![dropped("large"), dropped("broken")];
        phases.extend((0..16).map(|id| json!({"id": id, "dir": format!("phase-{id}")})));
        let fixture = Fixture::with_phases(&json!(phases));
        let full = filled_to(&json!({"tasks": []}), MIB);
        fixture.write("large/TASKS.json", &full);
        fs::create_dir_all(fixture.root().join("broken/TASKS.json")).unwrap();
        for id in 0..16 {
            fixture.write(&format!("phase-{id}/TASKS.json"), &full);
        }
        let reading = fixture.read();
        assert_eq!(summary(&reading)["problem"], Value::Null);
        let plan = plan(&reading);
        let phases = plan["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 16);
        for phase in phases {
            assert_eq!(phase["tasks"], json!([]), "{phase}");
            assert_eq!(phase["problem"], Value::Null, "{phase}");
        }
    }

    #[test]
    fn a_tasks_file_named_by_many_phases_counts_for_each() {
        let phases: Vec<_> = (0..500).map(|id| json!({"id": id, "dir": "one"})).collect();
        let fixture = Fixture::with_phases(&json!(phases));
        fixture.write(
            "one/TASKS.json",
            &filled_to(&json!({"tasks": [{"id": 1}]}), MIB),
        );
        let mut reading = fixture.read();
        for _ in 0..2 {
            let plan = plan(&reading);
            let phases = plan["phases"].as_array().unwrap();
            let shown = phases
                .iter()
                .filter(|phase| phase["tasks"] != Value::Null)
                .count();
            assert_eq!(shown, 16);
            reading.look(at(1));
        }
    }

    #[test]
    fn the_number_of_phases_and_of_tasks_is_limited() {
        let entries = |count: usize| json!(vec![json!({"id": 1, "dir": "one"}); count]);
        let fixture = Fixture::with_phases(&entries(500));
        assert_eq!(
            plan(&fixture.read())["phases"].as_array().unwrap().len(),
            500
        );
        fixture.write_phases(&entries(501));
        assert_eq!(fixture.check(), Err(Problem::TooMany(PlanningFile::Phases)));

        let fixture = Fixture::with_one_task();
        fixture.write_tasks("one", &entries(200));
        let tasks = plan(&fixture.read())["phases"][0]["tasks"].clone();
        assert_eq!(tasks.as_array().unwrap().len(), 200);
        fixture.write_tasks("one", &entries(201));
        assert_eq!(
            problem_of_first_phase(&fixture),
            "TASKS.json has too many tasks"
        );
    }

    #[test]
    fn deeply_nested_json_is_refused_wherever_it_is() {
        let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        for document in [
            "[".repeat(4 * MIB),
            nested(2 * MIB),
            format!(r#"{{"phases": [], "notes": {}}}"#, nested(MIB)),
            format!(r#"{{"phases": [{{"id": 1, "notes": {}}}]}}"#, nested(MIB)),
            format!(r#"{{"phases": [], "notes": {}"#, r#"{"a":"#.repeat(MIB / 2)),
        ] {
            let fixture = Fixture::empty();
            fixture.write("PHASES.json", &document);
            assert_eq!(
                fixture.check(),
                Err(Problem::InvalidJson(PlanningFile::Phases))
            );
        }
    }

    #[test]
    fn a_phases_file_that_is_no_regular_file_is_refused() {
        let refused = Err(Problem::NotAFile(PlanningFile::Phases));

        let fixture = Fixture::empty();
        fs::write(fixture.outside(), r#"{"phases": []}"#).unwrap();
        symlink(fixture.outside(), fixture.root().join("PHASES.json")).unwrap();
        assert_eq!(fixture.check(), refused);

        let fixture = Fixture::empty();
        fixture.write("real.json", r#"{"phases": []}"#);
        symlink("real.json", fixture.root().join("PHASES.json")).unwrap();
        assert_eq!(fixture.check(), refused);

        let fixture = Fixture::empty();
        fs::create_dir(fixture.root().join("PHASES.json")).unwrap();
        assert_eq!(fixture.check(), refused);

        let fixture = Fixture::empty();
        let _listener = UnixListener::bind(fixture.root().join("PHASES.json")).unwrap();
        assert_eq!(fixture.check(), refused);

        let fixture = Fixture::empty();
        fixture.make_fifo("PHASES.json");
        assert_eq!(within_time_limit(move || fixture.check()), refused);
    }

    #[test]
    fn a_tasks_file_that_is_no_regular_file_is_refused() {
        let refused = "TASKS.json is not a regular file";
        let fixture = Fixture::with_one_task();
        fs::rename(
            fixture.root().join("one/TASKS.json"),
            fixture.root().join("one/real.json"),
        )
        .unwrap();
        symlink("real.json", fixture.root().join("one/TASKS.json")).unwrap();
        assert_eq!(problem_of_first_phase(&fixture), refused);

        fixture.remove("one/TASKS.json");
        fs::create_dir(fixture.root().join("one/TASKS.json")).unwrap();
        assert_eq!(problem_of_first_phase(&fixture), refused);

        fs::remove_dir(fixture.root().join("one/TASKS.json")).unwrap();
        fixture.make_fifo("one/TASKS.json");
        assert_eq!(
            within_time_limit(move || problem_of_first_phase(&fixture)),
            refused
        );
    }

    #[test]
    fn a_phase_directory_is_one_name_in_the_initiative_directory() {
        let fixture = Fixture::with_one_task();
        fixture.write("TASKS.json", r#"{"tasks": [{"id": "of the root"}]}"#);
        fixture.write("a/b/TASKS.json", r#"{"tasks": [{"id": "nested"}]}"#);
        fs::create_dir(fixture.outside()).unwrap();
        fs::write(fixture.outside().join("TASKS.json"), r#"{"tasks": []}"#).unwrap();
        let absolute = fixture.root().join("one");
        for dir in [
            json!(""),
            json!("."),
            json!(".."),
            json!("../outside"),
            json!("a/b"),
            json!("one/"),
            json!("one/."),
            json!("./one"),
            json!("/"),
            json!(absolute.to_str().unwrap()),
            json!("one\0"),
            json!(null),
            json!(1),
            json!(["one"]),
        ] {
            fixture.write_phases(&json!([{"id": 1, "dir": dir}]));
            assert_eq!(
                problem_of_first_phase(&fixture),
                "the phase does not name one directory in the initiative directory",
                "{dir}"
            );
        }
        fixture.write_phases(&json!([{"id": 1}]));
        assert_eq!(
            problem_of_first_phase(&fixture),
            "the phase does not name one directory in the initiative directory"
        );
        fixture.write_phases(&json!([{"id": 1, "dir": "a".repeat(100_000)}]));
        assert_eq!(
            problem_of_first_phase(&fixture),
            "the phase's directory cannot be opened"
        );
        fixture.write_phases(&json!([{"id": 1, "dir": "PHASES.json"}]));
        assert_eq!(
            problem_of_first_phase(&fixture),
            "the phase's directory is not a directory"
        );
    }

    #[test]
    fn a_phase_directory_that_is_a_symlink_is_not_followed() {
        let fixture = Fixture::with_one_task();
        fs::create_dir(fixture.outside()).unwrap();
        fs::write(fixture.outside().join("TASKS.json"), r#"{"tasks": []}"#).unwrap();
        symlink(fixture.outside(), fixture.root().join("outward")).unwrap();
        symlink("one", fixture.root().join("inward")).unwrap();
        for dir in ["outward", "inward"] {
            fixture.write_phases(&json!([{"id": 1, "dir": dir}, {"id": 2, "dir": "one"}]));
            assert_eq!(
                problem_of_first_phase(&fixture),
                "the phase's directory is not a directory",
                "{dir}"
            );
            assert_eq!(
                plan(&fixture.read())["phases"][1]["tasks"][0]["title"],
                "first"
            );
        }
    }

    #[test]
    fn a_directory_replaced_by_a_symlink_is_no_longer_read() {
        let fixture = Fixture::with_one_task();
        let mut reading = fixture.read();
        let moved = fixture.dir.path().join("moved");
        fs::rename(fixture.root(), &moved).unwrap();
        symlink(&moved, fixture.root()).unwrap();
        fs::write(moved.join("PHASES.json"), r#"{"phases": []}"#).unwrap();

        reading.look(at(1));
        assert_eq!(
            summary(&reading)["problem"]["reason"],
            "the initiative directory is not a directory"
        );
        assert_eq!(plan(&reading)["phases"][0]["tasks"][0]["title"], "first");

        for spelled in ["made-up/", "made-up/.", "./made-up//"] {
            let mut reading = Reading::new(fixture.dir.path().join(spelled));
            reading.look(at(1));
            assert_eq!(
                summary(&reading)["problem"]["reason"],
                "the initiative directory is not a directory",
                "{spelled}"
            );
        }
    }

    #[test]
    fn a_reading_of_a_path_that_is_not_canonical_shows_nothing() {
        let fixture = Fixture::with_one_task();
        for path in [
            PathBuf::from("made-up"),
            PathBuf::new(),
            fixture.root().join("../made-up"),
        ] {
            let mut reading = Reading::new(path);
            reading.look(at(0));
            assert_ne!(summary(&reading)["problem"], Value::Null);
            assert_eq!(plan(&reading)["phases"], json!([]));
        }
    }
}

mod looks {
    use super::*;

    fn first_title(reading: &Reading) -> Value {
        plan(reading)["phases"][0]["tasks"][0]["title"].clone()
    }

    #[test]
    fn a_file_with_the_same_size_time_and_inode_is_not_read_again() {
        let fixture = Fixture::with_one_task();
        let path = fixture.root().join("one/TASKS.json");
        let mut reading = fixture.read();
        let before = fs::metadata(&path).unwrap();

        fixture.write_tasks("one", &json!([{"id": 1, "title": "other"}]));
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(before.modified().unwrap()).unwrap();
        let after = fs::metadata(&path).unwrap();
        assert_eq!((after.ino(), after.size()), (before.ino(), before.size()));
        reading.look(at(1));
        assert_eq!(first_title(&reading), "first");

        let later = before.modified().unwrap() + Duration::from_secs(1);
        file.set_modified(later).unwrap();
        reading.look(at(2));
        assert_eq!(first_title(&reading), "other");
    }

    #[test]
    fn a_file_replaced_by_rename_is_read_again() {
        let fixture = Fixture::with_one_task();
        let path = fixture.root().join("one/TASKS.json");
        let mut reading = fixture.read();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();

        fixture.write("one/new", r#"{"tasks":[{"id":1,"title":"other"}]}"#);
        let new = fixture.root().join("one/new");
        let file = File::options().write(true).open(&new).unwrap();
        file.set_modified(modified).unwrap();
        fs::rename(&new, &path).unwrap();
        reading.look(at(1));
        assert_eq!(first_title(&reading), "other");
    }

    #[test]
    fn a_half_written_phases_file_leaves_the_last_plan_with_the_problem() {
        let fixture = Fixture::with_one_task();
        let mut reading = fixture.read();
        fixture.write("PHASES.json", r#"{"phases": [{"id": 2"#);
        reading.look(at(10));
        assert_eq!(
            summary(&reading)["problem"],
            json!({
                "reason": "PHASES.json is not valid JSON", "since": shown(10), "readAt": shown(0),
            })
        );
        assert_eq!(plan(&reading)["problem"], summary(&reading)["problem"]);
        assert_eq!(plan(&reading)["phases"][0]["id"], "1");

        // Another failure without a good reading between them is the same problem going on, and
        // the tasks are still followed.
        fixture.remove("PHASES.json");
        fixture.write_tasks("one", &json!([{"id": 1, "title": "newer"}]));
        reading.look(at(20));
        assert_eq!(
            summary(&reading)["problem"],
            json!({"reason": "PHASES.json is missing", "since": shown(10), "readAt": shown(0)})
        );
        assert_eq!(first_title(&reading), "newer");

        fixture.write_phases(&json!([{"id": 2, "dir": "one"}]));
        reading.look(at(30));
        assert_eq!(summary(&reading)["problem"], Value::Null);
        assert_eq!(plan(&reading)["phases"][0]["id"], "2");
        assert_eq!(first_title(&reading), "newer");

        fixture.remove("PHASES.json");
        reading.look(at(40));
        assert_eq!(summary(&reading)["problem"]["since"], shown(40));
        assert_eq!(summary(&reading)["problem"]["readAt"], shown(30));
    }

    #[test]
    fn a_directory_that_is_gone_leaves_the_last_plan() {
        let fixture = Fixture::with_one_task();
        let mut reading = fixture.read();
        let away = fixture.dir.path().join("away");
        fs::rename(fixture.root(), &away).unwrap();
        reading.look(at(1));
        assert_eq!(
            summary(&reading)["problem"]["reason"],
            "the initiative directory does not exist"
        );
        assert_eq!(first_title(&reading), "first");
        assert_eq!(plan(&reading)["phases"][0]["problem"], Value::Null);

        fs::rename(&away, fixture.root()).unwrap();
        reading.look(at(2));
        assert_eq!(summary(&reading)["problem"], Value::Null);
    }

    #[test]
    fn tasks_that_can_no_longer_be_read_stay_with_the_problem() {
        let fixture = Fixture::with_one_task();
        let mut reading = fixture.read();
        let away = fixture.root().join("one/away");
        let path = fixture.root().join("one/TASKS.json");

        fs::rename(&path, &away).unwrap();
        reading.look(at(1));
        assert_eq!(first_title(&reading), "first");
        assert_eq!(
            plan(&reading)["phases"][0]["problem"],
            "TASKS.json is missing"
        );
        assert_eq!(summary(&reading)["problem"], Value::Null);

        fs::rename(&away, &path).unwrap();
        reading.look(at(2));
        assert_eq!(plan(&reading)["phases"][0]["problem"], Value::Null);

        fixture.write("one/TASKS.json", r#"{"tasks": ["#);
        reading.look(at(3));
        assert_eq!(first_title(&reading), "first");
        assert_eq!(
            plan(&reading)["phases"][0]["problem"],
            "TASKS.json is not valid JSON"
        );

        fixture.write_tasks("one", &json!([{"id": 1, "title": "whole"}]));
        reading.look(at(4));
        assert_eq!(first_title(&reading), "whole");
        assert_eq!(plan(&reading)["phases"][0]["problem"], Value::Null);
    }

    #[test]
    fn a_problem_of_tasks_tells_since_when_and_of_which_reading() {
        let fixture = Fixture::with_one_task();
        fixture.date("one/TASKS.json", -10);
        let mut reading = fixture.read();
        let first_phase = |reading: &Reading| plan(reading)["phases"][0].clone();
        let whole = first_phase(&reading);
        assert_eq!(whole.get("problemSince"), None);
        assert_eq!(whole.get("readAt"), None);

        fixture.write("one/TASKS.json", "half");
        for second in [10, 20] {
            reading.look(at(second));
            let phase = first_phase(&reading);
            assert_eq!(phase["problem"], "TASKS.json is not valid JSON");
            assert_eq!(phase["problemSince"], shown(10));
            assert_eq!(phase["readAt"], shown(0));
            assert_eq!(phase["changed"], shown(-10));
        }

        fixture.write_tasks("one", &json!([{"id": 1, "title": "mended"}]));
        fixture.date("one/TASKS.json", 25);
        reading.look(at(30));
        let mended = first_phase(&reading);
        assert_eq!(mended["problem"], Value::Null);
        assert_eq!(mended.get("problemSince"), None);
        assert_eq!(mended.get("readAt"), None);
        assert_eq!(mended["changed"], shown(25));
    }

    #[test]
    fn tasks_that_never_parsed_keep_the_time_of_the_first_failed_look() {
        // The second phase names no directory, by which its problem could be found again.
        let fixture = Fixture::with_phases(&json!([
            {"id": 1, "dir": "one", "status": "in_progress"}, {"id": 2},
        ]));
        fixture.write("one/TASKS.json", "half");
        let mut reading = fixture.read();
        let stamped = stamp(&reading);
        reading.look(at(10));
        let failed = plan(&reading);
        assert_eq!(failed["stamp"], stamped);
        for phase in [0, 1] {
            assert_eq!(failed["phases"][phase]["problemSince"], shown(0));
            assert_eq!(failed["phases"][phase].get("readAt"), None);
            assert_eq!(failed["phases"][phase].get("changed"), None);
        }
        assert_eq!(summary(&reading)["current"]["split"], false);
        assert_eq!(summary(&reading)["current"].get("changed"), None);

        fixture.write_tasks("one", &json!([{"id": 1}]));
        reading.look(at(20));
        let mended = plan(&reading)["phases"][0].clone();
        assert_eq!(mended["problem"], Value::Null);
        assert_eq!(mended.get("problemSince"), None);
        assert_eq!(summary(&reading)["current"]["split"], true);

        fixture.write("one/TASKS.json", "half again");
        reading.look(at(30));
        assert_eq!(plan(&reading)["phases"][0]["problemSince"], shown(30));
        assert_eq!(plan(&reading)["phases"][0]["readAt"], shown(20));
    }

    #[test]
    fn a_file_that_could_not_be_read_is_tried_again_though_it_looks_the_same() {
        let fixture = Fixture::with_one_task();
        let path = fixture.root().join("one/TASKS.json");
        let whole = fs::read_to_string(&path).unwrap();
        fixture.write("one/TASKS.json", &whole.replace('}', " "));
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let mut reading = fixture.read();
        assert_eq!(plan(&reading)["phases"][0]["tasks"], Value::Null);

        fixture.write("one/TASKS.json", &whole);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(modified).unwrap();
        reading.look(at(1));
        assert_eq!(first_title(&reading), "first");
    }

    #[test]
    fn a_phase_without_a_tasks_file_is_not_split_until_one_arrives() {
        let fixture =
            Fixture::with_phases(&json!([{"id": 1, "dir": "one", "status": "in_progress"}]));
        let mut reading = fixture.read();
        let is_not_split = |reading: &Reading| {
            let phase = plan(reading)["phases"][0].clone();
            phase["tasks"] == Value::Null
                && phase["problem"] == Value::Null
                && summary(reading)["current"]["split"] == false
        };
        assert!(is_not_split(&reading));
        fs::create_dir(fixture.root().join("one")).unwrap();
        reading.look(at(1));
        assert!(is_not_split(&reading));
        fixture.write_tasks("one", &json!([]));
        reading.look(at(2));
        assert_eq!(plan(&reading)["phases"][0]["tasks"], json!([]));
        assert_eq!(summary(&reading)["current"]["split"], true);
    }

    #[test]
    fn a_phase_that_becomes_dropped_leaves_the_plan_and_changes_the_stamp() {
        let fixture = Fixture::empty();
        let write = |status: &str| {
            fixture.write_phases(&json!([{"id": 1}, {"id": 2, "status": status}]));
            fixture.date("PHASES.json", -20);
        };
        write("completed");
        let mut reading = fixture.read();
        let stamped = stamp(&reading);

        write("dropped");
        reading.look(at(1));
        let phases = plan(&reading)["phases"].clone();
        assert_eq!(phases.as_array().unwrap().len(), 1);
        assert_eq!(phases[0]["id"], "1");
        assert_eq!(summary(&reading)["total"], 1);
        assert_ne!(stamp(&reading), stamped);
    }

    #[test]
    fn tasks_stay_with_their_phase_when_phases_move() {
        let fixture = Fixture::with_one_task();
        let mut reading = fixture.read();
        fixture.write("one/TASKS.json", "half");
        fixture.write_phases(&json!([{"id": 0, "dir": "zero"}, {"id": 1, "dir": "one"}]));
        reading.look(at(1));
        let plan = plan(&reading);
        assert_eq!(plan["phases"][0]["tasks"], Value::Null);
        assert_eq!(plan["phases"][0]["problem"], Value::Null);
        assert_eq!(plan["phases"][1]["tasks"][0]["title"], "first");
        assert_eq!(plan["phases"][1]["problem"], "TASKS.json is not valid JSON");
    }
}

mod recorded_changes {
    use super::*;
    use crate::commit_address::CommitAddress;
    use crate::task_changes::{BranchName, CommitId, RecordedPhase, RecordedTask};

    fn id(digit: char) -> String {
        digit.to_string().repeat(40)
    }

    fn commit(digit: char) -> Option<CommitId> {
        CommitId::from_text(&id(digit))
    }

    /// The reading of one phase with one task, both with the fields of `extra` added.
    fn read(phase: &Value, task: &Value) -> Reading {
        let with = |base: Value, extra: &Value| {
            let mut entry = base.as_object().unwrap().clone();
            entry.extend(extra.as_object().unwrap().clone());
            Value::Object(entry)
        };
        let phase = with(
            json!({"id": 1, "dir": "one", "status": "in_progress"}),
            phase,
        );
        let task = with(
            json!({"id": 1, "type": "implementation", "status": "completed"}),
            task,
        );
        let fixture = Fixture::with_phases(&json!([phase]));
        fixture.write_tasks("one", &json!([task]));
        fixture.date("PHASES.json", -20);
        fixture.date("one/TASKS.json", -10);
        fixture.read()
    }

    fn recorded(reading: &Reading) -> RecordedPhase {
        reading.plan().recorded_phase("1").unwrap()
    }

    #[test]
    fn a_phase_gives_what_its_changes_are_found_with() {
        let reading = read(
            &json!({
                "repository": "/made-up/walks", "baseCommit": id('1'),
                "commitUrl": COMMIT, "prUrl": "https://github.com/made-up/walks/pull/3",
                "branch": "feature/walks",
            }),
            &json!({
                "baseCommit": id('2'), "commitId": "3".repeat(64),
                "commitMessage": " Task 1: Walk ",
            }),
        );

        assert_eq!(
            recorded(&reading),
            RecordedPhase {
                repository: Some("/made-up/walks".to_owned()),
                base: commit('1'),
                branch: BranchName::from_text("feature/walks"),
                in_progress: true,
                commit_url: CommitAddress::from_url(COMMIT),
                pr_url: Some("https://github.com/made-up/walks/pull/3".to_owned()),
                tasks: vec![RecordedTask {
                    id: "1".to_owned(),
                    completed_implementation: true,
                    commit: CommitId::from_text(&"3".repeat(64)),
                    message: Some("Task 1: Walk".to_owned()),
                }],
            }
        );
        assert_eq!(reading.plan().recorded_phase("2"), None);
    }

    #[test]
    fn absent_and_unusable_values_are_left_out_without_a_trace_in_the_plan() {
        let nothing = json!({});
        let without = read(&nothing, &nothing);

        for (phase, task) in [
            (
                json!({"repository": null, "baseCommit": null}),
                json!({"baseCommit": null, "commitId": null, "commitMessage": null}),
            ),
            (
                json!({"repository": "relative/path", "baseCommit": "abc123"}),
                json!({"baseCommit": 7, "commitId": "A".repeat(40), "commitMessage": " "}),
            ),
            (
                json!({"repository": ["/made-up"], "baseCommit": "g".repeat(40)}),
                json!({"commitId": {}, "commitMessage": "s".repeat(301)}),
            ),
            (nothing.clone(), json!({"commitMessage": "two\nlines"})),
        ] {
            let reading = read(&phase, &task);
            let found = recorded(&reading);

            assert_eq!(found, recorded(&without), "{phase} {task}");
            assert_eq!(found.repository, None);
            assert_eq!(found.base, None);
            assert_eq!(plan(&reading), plan(&without), "{phase} {task}");
        }
    }

    #[test]
    fn usable_values_change_neither_the_plan_nor_its_stamp() {
        let nothing = json!({});
        let with = read(
            &json!({"repository": "/made-up/walks", "baseCommit": id('1')}),
            &json!({"baseCommit": id('2'), "commitId": id('3'), "commitMessage": "Walk"}),
        );

        assert_eq!(plan(&with), plan(&read(&nothing, &nothing)));
    }

    #[test]
    fn only_a_completed_implementation_is_finished_work() {
        for (task, finished) in [
            (json!({}), true),
            (json!({"type": "verification"}), false),
            (json!({"status": "in_progress"}), false),
            (json!({"status": "dropped"}), false),
        ] {
            let found = recorded(&read(&json!({}), &task));

            assert_eq!(found.tasks.len(), 1, "{task}");
            assert_eq!(found.tasks[0].completed_implementation, finished, "{task}");
        }
    }
}

mod stamps {
    use super::*;

    #[test]
    fn equal_plans_have_equal_stamps() {
        let (one, other) = (Fixture::with_one_task(), Fixture::with_one_task());
        for fixture in [&one, &other] {
            fixture.date("PHASES.json", -20);
            fixture.date("one/TASKS.json", -10);
        }
        let mut reading = one.read();
        let stamped = stamp(&reading);
        assert_eq!(stamped, stamp(&other.read()));
        assert_eq!(summary(&reading)["stamp"], stamped);
        reading.look(at(100));
        assert_eq!(stamp(&reading), stamped);

        one.write_phases(&json!([{"id": 1, "dir": "one", "notes": "not shown"}]));
        one.date("PHASES.json", -20);
        reading.look(at(101));
        assert_eq!(stamp(&reading), stamped);
    }

    #[test]
    fn every_shown_change_changes_the_stamp() {
        let phase = json!({"id": 1, "dir": "one"});
        let task = json!({"id": 1});
        let read_dated = |phase: &Value, task: &Value, phases_at: i64, tasks_at: i64| {
            let fixture = Fixture::with_phases(&json!([phase]));
            fixture.write_tasks("one", &json!([task]));
            fixture.date("PHASES.json", phases_at);
            fixture.date("one/TASKS.json", tasks_at);
            stamp(&fixture.read())
        };
        let read = |phase: &Value, task: &Value| read_dated(phase, task, 0, 0);
        let with = |base: &Value, name: &str, value: Value| {
            let mut changed = base.clone();
            changed[name] = value;
            changed
        };
        let mut stamps = vec![
            read(&phase, &task),
            read_dated(&phase, &task, 1, 0),
            read_dated(&phase, &task, 0, 1),
        ];
        for (name, value) in [
            ("id", json!(2)),
            ("title", json!("t")),
            ("status", json!("s")),
            ("blockedBy", json!([3])),
            ("upstreamGate", json!("g")),
            ("branch", json!("b")),
            ("prUrl", json!("https://example.org/1")),
            ("commitUrl", json!(COMMIT)),
            ("commitUrl", json!("left out")),
            ("dir", json!("..")),
            ("dir", json!("not-split")),
            ("startedAt", json!("2026-01-05T09:00:00Z")),
            ("completedAt", json!("2026-01-05T09:00:00Z")),
            ("description", json!("d")),
        ] {
            stamps.push(read(&with(&phase, name, value), &task));
        }
        for (name, value) in [
            ("id", json!(2)),
            ("title", json!("t")),
            ("type", json!("y")),
            ("model", json!("m")),
            ("status", json!("s")),
            ("blockedBy", json!([3])),
            ("review", json!({"outcome": "o"})),
            ("review", json!({"decision": "d"})),
            ("review", json!("left out")),
            ("startedAt", json!("2026-01-05T09:00:00Z")),
            ("completedAt", json!("2026-01-05T09:00:00Z")),
            ("description", json!("d")),
        ] {
            stamps.push(read(&phase, &with(&task, name, value)));
        }
        // A blocked phase says the same whenever its split began.
        let told_stamp = |split_started_at: &str| {
            let fixture = Fixture::with_phases(&json!([
                {"id": 1, "dir": "one", "status": "in_progress", "blockedBy": [2]},
            ]));
            let tasks = json!({"tasks": [], "splitStartedAt": split_started_at});
            fixture.write("one/TASKS.json", &tasks.to_string());
            fixture.date("PHASES.json", 0);
            fixture.date("one/TASKS.json", 0);
            told(&fixture.read(), 0)["stamp"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        stamps.push(told_stamp("2025-12-15T06:00:00Z"));
        stamps.push(told_stamp("2025-12-15T06:30:00Z"));
        let count = stamps.len();
        stamps.sort();
        stamps.dedup();
        assert_eq!(stamps.len(), count);
    }

    #[test]
    fn a_problem_and_its_end_change_the_stamp() {
        let fixture = Fixture::with_one_task();
        fixture.date("PHASES.json", -20);
        let mut reading = fixture.read();
        let good = stamp(&reading);
        let content = fs::read_to_string(fixture.root().join("PHASES.json")).unwrap();
        fixture.remove("PHASES.json");
        reading.look(at(1));
        let failed = stamp(&reading);
        assert_ne!(failed, good);
        reading.look(at(2));
        assert_eq!(stamp(&reading), failed);
        fixture.write("PHASES.json", &content);
        fixture.date("PHASES.json", -20);
        reading.look(at(3));
        assert_eq!(stamp(&reading), good);
    }
}
