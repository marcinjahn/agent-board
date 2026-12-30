//! The files that the tasks and phases of a session's plan have changed.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::common::{Harness, Reply};
use axum::http::StatusCode;
use board_core::config::{Config, TaskActivitySetting};
use board_core::task_changes::DenyList;
use board_server::{ReadSettings, UserConfiguration};
use serde_json::{Value, json};
use tempfile::TempDir;

const INITIATIVE: &str = "/api/sessions/s/initiative";
/// A word of every line that the tasks write.
const WRITTEN: &str = "numbat";
/// An id with what a path has to encode, and as a path has it.
const ODD_PHASE: (&str, &str) = ("p 1/%", "p%201%2F%25");
const ODD_TASK: (&str, &str) = ("t 2/%", "t%202%2F%25");

/// A board whose session names a plan over a repository.
///
/// The branch `phase` has one commit, "Add settings", of the task 1. The task 2 works on top of it
/// in a workspace of its own.
pub(super) struct Project {
    board: Harness,
    root: TempDir,
}

impl Project {
    pub(super) fn new() -> Self {
        Self::with_config(|_| {})
    }

    fn with_config(adjust: impl FnOnce(&mut Config)) -> Self {
        let project = Self {
            board: Harness::with_config(adjust),
            root: tempfile::tempdir().expect("a directory for the project"),
        };
        project.make_repository();
        project.name_plan();
        project
    }

    pub(super) fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    pub(super) fn write(&self, name: &str, content: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        fs::write(path, content).expect("written");
    }

    fn git(&self, directory: &str, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").expect("a search path"))
            .env("HOME", self.path("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Example")
            .env("GIT_AUTHOR_EMAIL", "example@example.com")
            .env("GIT_COMMITTER_NAME", "Example")
            .env("GIT_COMMITTER_EMAIL", "example@example.com")
            // The maintenance a commit leaves running can prune the worktree that the next
            // command is adding.
            .args(["-c", "maintenance.auto=false"])
            .arg("-C")
            .arg(self.path(directory))
            .args(arguments)
            .output()
            .expect("git runs");
        assert!(output.status.success(), "{arguments:?}: {output:?}");
        String::from_utf8(output.stdout).expect("text")
    }

    fn commit(&self, subject: &str) {
        self.git("repository", &["add", "-A"]);
        self.git("repository", &["commit", "-q", "-m", subject]);
    }

    fn id(&self, revision: &str) -> String {
        let id = self.git("repository", &["rev-parse", revision]);
        id.trim_end().to_owned()
    }

    fn make_repository(&self) {
        fs::create_dir(self.path("home")).expect("a home");
        self.git("", &["init", "-q", "-b", "main", "repository"]);
        self.write("repository/src/a.rs", "old\n");
        self.commit("before");

        self.git("repository", &["switch", "-q", "-c", "conflict"]);
        self.write("repository/JJ-CONFLICT-README", "conflict\n");
        self.commit("Add conflict");

        self.git("repository", &["switch", "-q", "-c", "phase", "main"]);
        for name in ["src/a.rs", ".env", "Cargo.lock", "keys.vault"] {
            self.write(&format!("repository/{name}"), &format!("{WRITTEN}\n"));
        }
        self.commit("Add settings");
        fs::create_dir(self.path("repository/sub")).expect("a directory");

        let add = ["worktree", "add", "-q", "--detach", "../workspace", "phase"];
        self.git("repository", &add);
        self.write(
            "workspace/src/a.rs",
            &format!("{WRITTEN}\n{WRITTEN} more\n"),
        );
        self.write("workspace/notes.txt", &format!("{WRITTEN} notes\n"));
    }

    fn name_plan(&self) {
        let repository = self.path("repository");
        let pushed = |branch: &str| {
            let head = self.id(branch);
            format!("https://github.com/example/project/commit/{head}")
        };
        let phase = json!({
            "status": "in_progress",
            "repository": repository,
            "baseCommit": self.id("main"),
            "commitUrl": pushed("phase"),
        });
        let tasks = |first: &str, second: &str| {
            json!([
                {"id": first, "title": "Settings", "type": "implementation", "status": "completed",
                    "commitMessage": "Add settings"},
                {"id": second, "title": "Notes", "type": "implementation", "status": "in_progress",
                    "commitMessage": "Add notes", "workspace": self.path("workspace")},
                {"id": "3", "title": "Later", "type": "implementation", "status": "pending",
                    "commitMessage": "Add more"},
            ])
        };
        let with = |id: &str, dir: &str, changes: Value| {
            let mut entry = phase.clone();
            let entry_fields = entry.as_object_mut().expect("an object");
            entry_fields.insert("id".to_owned(), json!(id));
            entry_fields.insert("dir".to_owned(), json!(dir));
            for (name, value) in changes.as_object().expect("an object") {
                if value.is_null() {
                    entry_fields.remove(name);
                } else {
                    entry_fields.insert(name.clone(), value.clone());
                }
            }
            entry
        };
        let phases = [
            with("1", "one", json!({})),
            with("2", "two", json!({"repository": null})),
            with("3", "three", json!({"baseCommit": self.id("phase")})),
            with("4", "four", json!({"baseCommit": null})),
            with("5", "five", json!({"repository": repository.join("sub")})),
            with("6", "six", json!({"commitUrl": pushed("conflict")})),
            with(ODD_PHASE.0, "odd", json!({})),
            with("7", "seven", json!({})),
        ];
        for (dir, tasks) in [
            ("one", tasks("1", "2")),
            ("two", tasks("1", "2")),
            ("three", tasks("1", "2")),
            ("four", tasks("1", "2")),
            ("five", tasks("1", "2")),
            (
                "six",
                json!([{"id": "1", "title": "Conflict", "commitMessage": "Add conflict"}]),
            ),
            ("odd", tasks("1", ODD_TASK.0)),
            (
                "seven",
                json!([
                    {"id": "1", "title": "Settings", "commitMessage": "Add settings"},
                    {"id": "2", "title": "More settings", "commitMessage": "Add settings"},
                ]),
            ),
        ] {
            let file = json!({"tasks": tasks}).to_string();
            self.write(&format!("plan/{dir}/TASKS.json"), &file);
        }
        let file = json!({"initiative": "sample", "phases": phases}).to_string();
        self.write("plan/PHASES.json", &file);
        self.board.write_board(
            "s",
            &json!({"version": 1, "seq": 1, "session": {"title": "s"}, "items": {},
                "deliveries": {}}),
        );
    }

    /// Names the plan and gives back the project.
    pub(super) async fn named(self) -> Self {
        let directory = json!({"directory": self.path("plan")});
        let reply = self.board.post(INITIATIVE, &directory).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        self
    }

    /// Reads the repositories with `program` in place of `git`.
    fn reading_with(mut self, program: &Path, call_limit: Duration) -> Self {
        let settings = ReadSettings {
            program: program.into(),
            call_limit,
            user_configuration: UserConfiguration {
                home: Some(self.path("home")),
                config_home: None,
            },
            ..ReadSettings::default()
        };
        self.board.app = self.board.app.reading_repositories_with(settings);
        self
    }

    /// A program that runs `text`.
    fn script(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        self.write(name, &format!("#!/bin/sh\n{text}\n"));
        fs::set_permissions(&path, Permissions::from_mode(0o755)).expect("mode");
        path
    }

    /// The reply to a question below the initiative, which names no directory of the machine.
    async fn get(&self, below: &str) -> Reply {
        let reply = self.board.get(&format!("{INITIATIVE}/{below}")).await;
        for directory in [self.root.path(), self.board.dir.path()] {
            let directory = directory.to_str().expect("text");
            assert!(!reply.text().contains(directory), "{}", reply.text());
        }
        reply
    }

    pub(super) async fn told(&self, below: &str) -> Value {
        let reply = self.get(below).await;
        assert_eq!(reply.status, StatusCode::OK, "{below}: {}", reply.text());
        reply.json()
    }
}

/// The four questions about the changes of the phase 1 and of its task in work.
const QUESTIONS: [&str; 4] = [
    "phases/1/tasks/2/changes",
    "phases/1/tasks/2/changes/file?path=src%2Fa.rs",
    "phases/1/changes",
    "phases/1/changes/file?path=src%2Fa.rs",
];

fn file<'a>(list: &'a Value, path: &str) -> &'a Value {
    let files = list["files"].as_array().expect("files");
    let found = files.iter().find(|file| file["path"] == path);
    found.unwrap_or_else(|| panic!("{path} is not in {list}"))
}

fn denied() -> Value {
    json!({"state": "notShown", "reason": "denied"})
}

fn assert_written(diff: &Value) {
    assert_eq!(diff["state"], "shown", "{diff}");
    let text = diff["text"].as_str().expect("text");
    assert!(text.contains(WRITTEN), "{text}");
}

#[tokio::test]
async fn a_task_in_work_is_told_from_its_working_files() {
    let project = Project::new().named().await;

    let changes = &project.told("phases/1/tasks/2/changes").await["changes"];
    assert_eq!(changes["from"], "workingFiles");
    assert_eq!(changes["sum"]["files"], 2);
    assert_eq!(changes["moreFiles"], 0);
    for absent in ["subject", "url"] {
        assert!(changes.get(absent).is_none(), "{changes}");
    }
    assert_eq!(file(changes, "src/a.rs")["change"], "modified");
    assert_eq!(file(changes, "notes.txt")["change"], "added");
    assert_written(&file(changes, "notes.txt")["diff"]);

    let asked = "phases/1/tasks/2/changes/file?path=src%2Fa.rs";
    let one = &project.told(asked).await["file"];
    assert_eq!((&one["added"], &one["removed"]), (&json!(1), &json!(0)));
    assert_written(&one["diff"]);
}

#[tokio::test]
async fn a_released_task_is_told_from_its_commit() {
    let project = Project::new().named().await;
    let head = project.id("phase");

    let changes = &project.told("phases/1/tasks/1/changes").await["changes"];
    assert_eq!(changes["from"], "commit");
    assert_eq!(changes["subject"], "Add settings");
    assert!(changes["url"].as_str().expect("a page").ends_with(&head));
    assert_eq!(
        changes["sum"],
        json!({"files": 4, "added": 4, "removed": 1, "uncounted": 0})
    );
    assert_eq!(file(changes, ".env")["diff"], denied());
    assert_eq!(
        file(changes, "Cargo.lock")["diff"],
        json!({"state": "folded"})
    );
    assert_written(&file(changes, "src/a.rs")["diff"]);

    let below = "phases/1/tasks/1/changes/file?path=";
    let env = &project.told(&format!("{below}.env")).await["file"];
    assert_eq!(env["diff"], denied());
    let lock = &project.told(&format!("{below}Cargo.lock")).await["file"];
    assert_written(&lock["diff"]);
}

#[tokio::test]
async fn a_phase_is_told_with_the_files_of_each_of_its_tasks() {
    let project = Project::new().named().await;
    let head = project.id("phase");

    let changes = &project.told("phases/1/changes").await["changes"];
    assert_eq!(changes["endsAt"], "Add settings");
    let compare = changes["compareUrl"].as_str().expect("a page");
    assert!(compare.ends_with(&head), "{compare}");
    assert_eq!(changes["sum"]["files"], 4);
    assert_written(&file(changes, "src/a.rs")["diff"]);
    let tasks = changes["tasks"].as_array().expect("tasks");
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["task"], "1");
    assert_eq!(tasks[0]["subject"], "Add settings");
    assert_eq!(tasks[0]["sum"]["files"], 4);
    assert!(tasks[0]["url"].as_str().expect("a page").ends_with(&head));

    let one = &project.told("phases/1/changes/file?path=src%2Fa.rs").await["file"];
    assert_written(&one["diff"]);
    let of_task = "phases/1/changes/file?path=notes.txt&task=2";
    assert_written(&project.told(of_task).await["file"]["diff"]);
}

#[tokio::test]
async fn an_added_pattern_keeps_back_the_diff_of_its_files() {
    let project = Project::with_config(|config| {
        config.changes_deny = DenyList::with_added(["*.vault"]).expect("a pattern");
    })
    .named()
    .await;

    for below in ["phases/1/changes", "phases/1/tasks/1/changes"] {
        let changes = &project.told(below).await["changes"];
        assert_eq!(file(changes, "keys.vault")["diff"], denied());
        let one = project.told(&format!("{below}/file?path=keys.vault")).await;
        assert_eq!(one["file"]["diff"], denied());
    }
}

#[tokio::test]
async fn only_the_path_of_a_changed_file_is_answered() {
    let project = Project::new().named().await;

    for below in ["phases/1/changes/file", "phases/1/tasks/2/changes/file"] {
        for path in [
            "path=unchanged.txt",
            "path=..%2Frepository%2Fsrc%2Fa.rs",
            "path=src%2F..%2Fsrc%2Fa.rs",
            "path=%2Fetc%2Fhostname",
            "path=src%252Fa.rs",
        ] {
            let reply = project.get(&format!("{below}?{path}")).await;
            assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{path}");
            assert_eq!(reply.error(), "the file is not one of the changed ones");
        }
        for query in ["", "?path="] {
            let reply = project.get(&format!("{below}{query}")).await;
            assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{query}");
            assert_eq!(reply.error(), "path must name a changed file");
        }
    }
}

#[tokio::test]
async fn a_task_or_a_phase_that_the_plan_does_not_have_is_not_found() {
    let project = Project::new().named().await;

    for (below, what) in [
        ("phases/1/tasks/9/changes", "task"),
        ("phases/1/tasks/9/changes/file?path=a", "task"),
        ("phases/1/changes/file?path=a&task=9", "task"),
        ("phases/9/changes", "phase"),
        ("phases/9/changes/file?path=a", "phase"),
    ] {
        let reply = project.get(below).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{below}");
        assert_eq!(reply.error(), format!("the plan has no such {what}"));
    }
}

#[tokio::test]
async fn what_cannot_be_told_is_answered_with_its_kind() {
    let project = Project::new().named().await;
    let not_recorded = |reason: &str| json!({"kind": "notRecorded", "reason": reason});

    for (below, told) in [
        ("phases/2/changes", not_recorded("nothingKnown")),
        ("phases/1/tasks/3/changes", not_recorded("commitNotFound")),
        ("phases/3/changes", not_recorded("baseDoesNotFit")),
        ("phases/4/changes", not_recorded("baseNotRecorded")),
        ("phases/5/changes", json!({"kind": "cannotBeRead"})),
        ("phases/6/changes", json!({"kind": "hasConflict"})),
        ("phases/7/tasks/1/changes", not_recorded("commitAmbiguous")),
    ] {
        assert_eq!(project.told(below).await["unavailable"], told, "{below}");
    }
}

#[tokio::test]
async fn a_private_directory_open_to_others_is_told_as_why_working_files_cannot_be_read() {
    let project = Project::new().named().await;
    let private = project.board.dir.path().join("private");
    fs::create_dir_all(&private).expect("a directory");
    fs::set_permissions(&private, Permissions::from_mode(0o755)).expect("mode");

    let reply = project.told("phases/1/tasks/2/changes").await;

    assert_eq!(
        reply["unavailable"],
        json!({"kind": "cannotBeRead", "reason": "privateDirectoryOpen"})
    );
}

#[tokio::test]
async fn a_git_that_fails_is_told_as_failed() {
    let project = Project::new();
    let program = project.script(
        "failing",
        "for argument; do [ \"$argument\" = diff ] && exit 2; done\nexec git \"$@\"",
    );
    let project = project
        .reading_with(&program, Duration::from_secs(10))
        .named()
        .await;

    let reply = project.told("phases/1/changes").await;
    assert_eq!(reply["unavailable"], json!({"kind": "failed"}));
}

#[tokio::test]
async fn a_git_that_is_too_old_is_told_as_why_nothing_can_be_read() {
    let project = Project::new();
    let program = project.script(
        "old",
        "case \"$*\" in *' -C / version') echo git version 2.44.9 ;; *) exec git \"$@\" ;; esac",
    );
    let project = project
        .reading_with(&program, Duration::from_secs(10))
        .named()
        .await;

    for below in QUESTIONS {
        let reply = project.told(below).await;
        assert_eq!(
            reply["unavailable"],
            json!({"kind": "cannotBeRead", "reason": "gitTooOld"}),
            "{below}"
        );
    }
}

#[tokio::test]
async fn without_git_no_changes_are_told_and_the_board_still_is() {
    let project = Project::new();
    let missing = project.path("no-git");
    let project = project
        .reading_with(&missing, Duration::from_secs(10))
        .named()
        .await;

    for below in QUESTIONS {
        let reply = project.told(below).await;
        assert_eq!(
            reply["unavailable"],
            json!({"kind": "notStarted"}),
            "{below}"
        );
    }
    for path in ["/api/board", INITIATIVE] {
        let reply = project.board.get(path).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}");
    }
}

#[tokio::test]
async fn with_task_activity_off_no_git_is_started() {
    let project = Project::with_config(|config| {
        config.task_activity = TaskActivitySetting::Off;
    });
    let program = project.script("marking", "touch \"${0%/*}/started\"\nexit 1");
    let project = project
        .reading_with(&program, Duration::from_secs(10))
        .named()
        .await;

    for below in QUESTIONS {
        let reply = project.told(below).await;
        assert_eq!(
            reply["unavailable"],
            json!({"kind": "switchedOff"}),
            "{below}"
        );
    }
    assert!(!project.path("started").exists());
}

#[tokio::test]
async fn the_board_is_answered_while_a_repository_is_being_read() {
    let project = Project::new();
    let program = project.script("hanging", "touch \"${0%/*}/started\"\nexec sleep 30");
    let project = project
        .reading_with(&program, Duration::from_secs(2))
        .named()
        .await;
    let started = project.path("started");

    let reading = project.told("phases/1/changes");
    tokio::pin!(reading);
    tokio::select! {
        reply = &mut reading => panic!("the reading ended first: {reply}"),
        () = async {
            while !started.exists() {
                tokio::task::yield_now().await;
            }
            // Reading the plan takes the board-write lock.
            let plan = project.board.get(INITIATIVE).await;
            assert_eq!(plan.status, StatusCode::OK, "{}", plan.text());
        } => {}
    }

    assert_eq!(reading.await["unavailable"], json!({"kind": "timedOut"}));
}

#[tokio::test]
async fn the_board_and_the_plan_hold_nothing_of_the_changes() {
    let project = Project::new().named().await;
    for below in QUESTIONS {
        assert!(project.told(below).await.get("unavailable").is_none());
    }

    for path in ["/api/board", INITIATIVE] {
        let reply = project.board.get(path).await;
        for held in [WRITTEN, "src/a.rs", "notes.txt"] {
            assert!(!reply.text().contains(held), "{held} in {}", reply.text());
        }
    }
}

#[tokio::test]
async fn the_ids_in_a_path_are_read_as_the_plan_has_them() {
    let project = Project::new().named().await;
    let (phase, task) = (ODD_PHASE.1, ODD_TASK.1);

    for below in [
        format!("phases/{phase}/agents"),
        format!("phases/{phase}/tasks/{task}/timeline"),
        format!("phases/{phase}/tasks/{task}/changes"),
        format!("phases/{phase}/tasks/{task}/changes/file?path=notes.txt"),
        format!("phases/{phase}/changes"),
        format!("phases/{phase}/changes/file?path=notes.txt&task={task}"),
    ] {
        let reply = project.told(&below).await;
        assert!(reply.get("unavailable").is_none(), "{below}: {reply}");
    }
}
