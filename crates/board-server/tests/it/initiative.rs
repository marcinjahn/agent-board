//! Sessions naming the directory of the initiative they carry out, and what the board shows of it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::common::{Harness, Reply};
use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use board_server::{GithubSettings, PullRequestRefreshSettings};
use serde_json::{Value, json};
use tempfile::TempDir;

/// The board, with sessions that have content, and a place for initiatives.
struct Desk {
    board: Harness,
    initiatives: TempDir,
}

fn route(sid: &str) -> String {
    format!("/api/sessions/{sid}/initiative")
}

impl Desk {
    fn new(sessions: &[&str]) -> Self {
        Self::over(Harness::new(), sessions)
    }

    fn over(board: Harness, sessions: &[&str]) -> Self {
        for sid in sessions {
            board.write_board(sid, &board_of(&json!({"title": sid})));
        }
        Self {
            board,
            initiatives: tempfile::tempdir().expect("a directory for initiatives"),
        }
    }

    /// Makes an initiative with a completed phase and one in progress that has two tasks.
    fn initiative(&self, slug: &str) -> PathBuf {
        let directory = self.initiatives.path().join(slug);
        fs::create_dir_all(directory.join("two")).expect("the phase's directory");
        write_json(
            &directory.join("PHASES.json"),
            &json!({"initiative": slug, "phases": [
                {"id": 1, "title": "First", "dir": "one", "status": "completed"},
                {"id": 2, "title": "Second", "dir": "two", "status": "in_progress"},
            ]}),
        );
        write_json(
            &directory.join("two/TASKS.json"),
            &json!({"tasks": [
                {"id": 1, "title": "Done", "status": "completed"},
                {"id": 2, "title": "Open", "status": "pending"},
            ]}),
        );
        directory
    }

    /// Changes the stored board of the session.
    fn edit_board(&self, sid: &str, edit: impl FnOnce(&mut Value)) {
        let mut board = self.board.read_board(sid);
        edit(&mut board);
        self.board.write_board(sid, &board);
    }

    /// Makes the session live for as long as the returned lifeline is kept.
    fn hold_lifeline(&self, sid: &str) -> File {
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("the lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("a lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    /// The session's initiative in the board's payload, and its plan, whose stamps are equal.
    async fn told(&self, sid: &str) -> (Value, Value) {
        let polled = self.board.get("/api/board").await;
        self.assert_tells_no_path(&polled);
        let polled = polled.json();
        let sessions = polled["sessions"].as_array().expect("a list");
        let session = sessions.iter().find(|session| session["id"] == sid);
        let summary = session.expect("the session")["initiative"].clone();
        let plan = self.plan(sid).await;
        self.assert_tells_no_path(&plan);
        let plan = plan.json();
        assert!(plan["stamp"].is_string(), "{plan}");
        assert_eq!(summary["stamp"], plan["stamp"]);
        (summary, plan)
    }

    async fn name(&self, sid: &str, directory: &Path) -> Reply {
        let directory = directory.to_str().expect("a UTF-8 path");
        self.board
            .post(&route(sid), &json!({"directory": directory}))
            .await
    }

    async fn plan(&self, sid: &str) -> Reply {
        self.board.get(&route(sid)).await
    }

    async fn view(&self, sid: &str) -> Value {
        self.board.get(&format!("/api/sessions/{sid}")).await.json()
    }

    /// Checks that the reply tells nothing of where the initiatives are.
    fn assert_tells_no_path(&self, reply: &Reply) {
        let path = self.initiatives.path().to_str().expect("a UTF-8 path");
        let body = reply.text();
        assert!(!body.contains(path), "{body}");
        assert!(!body.contains("initiativeDir"), "{body}");
    }

    async fn assert_refused(&self, sid: &str, directory: &Path, reason: &str) {
        let reply = self.name(sid, directory).await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{}",
            directory.display()
        );
        assert_eq!(reply.error(), reason);
    }
}

fn board_of(session: &Value) -> Value {
    json!({"version": 1, "seq": 1, "session": session, "items": {}, "deliveries": {}})
}

fn write_json(path: &Path, content: &Value) {
    fs::write(path, content.to_string()).expect("a planning file");
}

#[tokio::test]
async fn a_session_that_names_its_initiative_shows_its_summary_and_plan() {
    let desk = Desk::new(&["s"]);

    let reply = desk.name("s", &desk.initiative("walk")).await;

    assert_eq!(reply.status, StatusCode::OK);
    let summary = reply.json()["initiative"].clone();
    assert_eq!(summary["slug"], "walk");
    assert_eq!(summary["total"], 2);
    assert_eq!(desk.view("s").await["initiative"], summary);
    let plan = desk.plan("s").await;
    assert_eq!(plan.status, StatusCode::OK);
    let plan = plan.json();
    assert_eq!(
        summary["current"],
        json!({
            "id": "2", "title": "Second", "done": 1, "total": 2, "split": true,
            "changed": plan["phases"][1]["changed"],
            "says": {"text": "next: Task 2 Open", "mark": "open", "short": "next: Task 2"},
        })
    );
    assert_eq!(plan["stamp"], summary["stamp"]);
    assert_eq!(plan["phases"][1]["tasks"][1]["title"], "Open");
}

#[tokio::test]
async fn a_session_names_another_initiative_and_takes_it_back() {
    let desk = Desk::new(&["s"]);
    desk.name("s", &desk.initiative("first")).await;

    let other = desk.name("s", &desk.initiative("second")).await;
    assert_eq!(other.json()["initiative"]["slug"], "second");
    assert_eq!(desk.plan("s").await.json()["slug"], "second");

    let taken_back = desk
        .board
        .post(&route("s"), &json!({"directory": null}))
        .await;
    assert_eq!(taken_back.status, StatusCode::OK);
    assert_eq!(taken_back.json().get("initiative"), None);
    assert_eq!(desk.plan("s").await.status, StatusCode::NOT_FOUND);
    let polled = desk.board.get("/api/board").await.json();
    assert_eq!(polled["sessions"][0].get("initiative"), None);
}

#[tokio::test]
async fn a_refused_directory_leaves_the_named_one_in_place() {
    let desk = Desk::new(&["s"]);
    let named = desk.initiative("walk");
    desk.name("s", &named).await;
    let place = desk.initiatives.path();
    let empty = place.join("empty");
    fs::create_dir(&empty).expect("a directory");
    let huge = place.join("huge");
    fs::create_dir(&huge).expect("a directory");
    fs::write(huge.join("PHASES.json"), " ".repeat(4 * 1024 * 1024 + 1)).expect("a file");
    let linked = place.join("linked");
    fs::create_dir(&linked).expect("a directory");
    symlink(named.join("PHASES.json"), linked.join("PHASES.json")).expect("a symlink");
    let pipe = place.join("pipe");
    fs::create_dir(&pipe).expect("a directory");
    let made = Command::new("mkfifo")
        .arg(pipe.join("PHASES.json"))
        .status();
    assert!(made.expect("mkfifo runs").success());

    let not_absolute = "the initiative directory must be given as an absolute path";
    for (directory, reason) in [
        (PathBuf::from("walk"), not_absolute),
        (PathBuf::new(), not_absolute),
        (
            place.join("none"),
            "the initiative directory does not exist",
        ),
        (
            named.join("PHASES.json"),
            "the initiative directory is not a directory",
        ),
        (empty, "PHASES.json is missing"),
        (huge, "PHASES.json is too large"),
        (linked, "PHASES.json is not a regular file"),
        (pipe, "PHASES.json is not a regular file"),
    ] {
        desk.assert_refused("s", &directory, reason).await;
    }
    assert_eq!(desk.view("s").await["initiative"]["slug"], "walk");
}

#[tokio::test]
async fn a_body_without_a_directory_or_null_is_refused() {
    let desk = Desk::new(&["s"]);
    for body in [
        json!({}),
        json!({"directory": 5}),
        json!({"directory": ["/"]}),
        json!({"directory": {"path": "/"}}),
        json!({"directory": false}),
        json!([null]),
    ] {
        let reply = desk.board.post(&route("s"), &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
    }
    for directory in ["/\0".to_owned(), "/x".repeat(1024 * 1024)] {
        let body = json!({"directory": directory});
        let reply = desk.board.post(&route("s"), &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn a_session_without_a_board_neither_names_an_initiative_nor_has_a_plan() {
    let desk = Desk::new(&[]);
    let named = desk.name("none", &desk.initiative("walk")).await;
    let taken_back = desk
        .board
        .post(&route("none"), &json!({"directory": null}))
        .await;
    for reply in [named, taken_back, desk.plan("none").await] {
        assert_eq!(reply.status, StatusCode::NOT_FOUND);
        assert_eq!(
            reply.error(),
            "session none has no board; a session gets one when it is started with `agent-board launch`"
        );
    }
    assert!(!desk.board.path("boards/none.json").exists());
}

#[tokio::test]
async fn no_reply_tells_the_path_of_the_directory() {
    let desk = Desk::new(&["s"]);
    let board = &desk.board;
    let directory = desk.initiative("walk");
    let missing = desk.initiatives.path().join("missing");
    let item = json!({"kind": "action", "title": "T", "phase": "2"});

    for reply in [
        desk.name("s", &directory).await,
        desk.name("s", &missing).await,
        desk.plan("s").await,
        board.get("/api/board").await,
        board.get("/api/sessions/s").await,
        board.patch("/api/sessions/s/items/i", &item).await,
        desk.plan("s").await,
        board.post("/api/sessions/s/archived", &json!({})).await,
    ] {
        desk.assert_tells_no_path(&reply);
    }

    fs::remove_dir_all(&directory).expect("the initiative is removed");
    let restarted = Harness::new();
    restarted.write_board("s", &board.read_board("s"));
    let polled = restarted.get("/api/board").await;
    let summary = &polled.json()["sessions"][0]["initiative"];
    assert_eq!(
        summary["problem"]["reason"],
        "the initiative directory does not exist"
    );
    desk.assert_tells_no_path(&polled);
    desk.assert_tells_no_path(&restarted.get(&route("s")).await);
}

#[tokio::test]
async fn stored_values_that_name_no_readable_directory_are_not_shown() {
    let desk = Desk::new(&[]);
    for (sid, directory) in [
        ("number", json!(5)),
        ("object", json!({"path": "/"})),
        ("relative", json!("crates")),
        ("null", json!(null)),
    ] {
        let session = json!({"initiativeDir": directory, "initiative": {"slug": "stored"}});
        desk.board.write_board(sid, &board_of(&session));
    }

    let polled = desk.board.get("/api/board").await;

    let sessions = polled.json()["sessions"].clone();
    assert_eq!(sessions.as_array().expect("a list").len(), 4);
    for session in sessions.as_array().expect("a list") {
        assert_eq!(session.get("initiativeDir"), None);
        assert_eq!(session.get("initiative"), None);
        let sid = session["id"].as_str().expect("an id");
        assert_eq!(desk.plan(sid).await.status, StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn a_symlink_in_the_place_of_the_named_directory_is_not_followed() {
    let desk = Desk::new(&["s"]);
    let named = desk.initiative("walk");
    let secret = desk.initiative("secret");
    desk.name("s", &named).await;
    let stored = desk.board.read_board("s");
    fs::remove_dir_all(&named).expect("the initiative is removed");
    symlink(&secret, &named).expect("a symlink");

    let restarted = Harness::new();
    restarted.write_board("s", &stored);
    let plan = restarted.get(&route("s")).await.json();

    assert_eq!(plan["slug"], "walk");
    assert_eq!(plan["phases"], json!([]));
    assert!(plan["problem"]["reason"].is_string(), "{plan}");
}

#[tokio::test]
async fn an_ended_session_has_its_plan_after_a_restart_of_the_server() {
    let desk = Desk::new(&["s"]);
    desk.name("s", &desk.initiative("walk")).await;
    let restarted = Harness::new();
    restarted.write_board("s", &desk.board.read_board("s"));

    let polled = restarted.get("/api/board").await.json();
    assert_eq!(polled["sessions"][0]["live"], false);
    assert_eq!(polled["sessions"][0]["initiative"]["slug"], "walk");
    assert_eq!(restarted.get(&route("s")).await.json()["slug"], "walk");
}

#[tokio::test]
async fn sessions_with_one_directory_share_its_reading() {
    let desk = Desk::new(&["one", "two", "none"]);
    let directory = desk.initiative("walk");
    desk.name("one", &directory).await;
    desk.name("two", &directory.join("two/..")).await;

    let polled = desk.board.get("/api/board").await.json();

    let shown = |sid: &str| {
        let sessions = polled["sessions"].as_array().expect("a list");
        let session = sessions.iter().find(|session| session["id"] == sid);
        session.expect("the session").get("initiative").cloned()
    };
    assert_eq!(shown("one").expect("a summary")["slug"], "walk");
    assert_eq!(shown("one"), shown("two"));
    assert_eq!(shown("none"), None);
    let stored = |sid| desk.board.read_board(sid)["session"]["initiativeDir"].clone();
    assert_eq!(stored("one"), stored("two"));
}

#[tokio::test]
async fn each_session_is_told_the_plan_by_its_own_state() {
    let desk = Desk::new(&["idle", "working", "ended"]);
    let directory = desk.initiative("walk");
    write_json(
        &directory.join("two/TASKS.json"),
        &json!({"tasks": [{"id": 1, "title": "Build", "status": "in_progress"}]}),
    );
    let _lifelines = ["idle", "working"].map(|sid| desk.hold_lifeline(sid));
    for (sid, state, reason) in [
        ("idle", "your_turn", "finished"),
        ("working", "working", "prompt"),
    ] {
        desk.edit_board(sid, |board| {
            board["session"]["derivedState"] =
                json!({"state": state, "reason": reason, "since": "2025-12-15T07:00:00.000Z"});
        });
    }

    let mut stamps = Vec::new();
    for (sid, phase, short, task, mark) in [
        (
            "idle",
            "its session is idle · Build",
            "its session is idle",
            "its session is idle",
            "other",
        ),
        ("working", "working: Build", "", "in progress", "running"),
        (
            "ended",
            "its session has ended · Build",
            "its session has ended",
            "its session has ended",
            "other",
        ),
    ] {
        desk.name(sid, &directory).await;
        let (summary, plan) = desk.told(sid).await;
        let says = json!({"text": phase, "mark": mark, "short": short});
        assert_eq!(summary["current"]["says"], says);
        assert_eq!(plan["phases"][1]["says"], says);
        let row = json!({"text": task, "mark": mark});
        assert_eq!(plan["phases"][1]["tasks"][0]["says"], row);
        assert!(!stamps.contains(&plan["stamp"]), "{sid}");
        stamps.push(plan["stamp"].clone());
    }
}

#[tokio::test]
async fn a_split_under_way_is_told_by_the_summary_and_the_plan() {
    let desk = Desk::new(&["s"]);
    let directory = desk.initiative("walk");
    write_json(
        &directory.join("two/TASKS.json"),
        &json!({"splitStartedAt": "2026-03-02T09:00:00Z", "tasks": []}),
    );
    desk.name("s", &directory).await;

    let (summary, plan) = desk.told("s").await;

    let text = "in progress, its split into tasks is not finished";
    let short = "its split into tasks is not finished · its session has ended";
    let says = json!({"text": text, "mark": "other", "short": short});
    assert_eq!(summary["current"]["says"], says);
    assert_eq!(plan["phases"][1]["says"], says);
    assert_eq!(plan["phases"][1]["splitStartedAt"], "2026-03-02T09:00:00Z");
}

#[tokio::test]
async fn an_open_item_that_names_the_phase_is_told_until_it_is_answered() {
    let desk = Desk::new(&["s"]);
    desk.name("s", &desk.initiative("walk")).await;
    let next = json!({"text": "next: Task 2 Open", "mark": "open", "short": "next: Task 2"});
    let (before, _) = desk.told("s").await;
    assert_eq!(before["current"]["says"], next);

    let item = json!({"kind": "decision", "title": "Pick a colour", "phase": "2"});
    let written = desk.board.patch("/api/sessions/s/items/pick", &item).await;
    assert_eq!(written.status, StatusCode::OK);
    let (waiting, plan) = desk.told("s").await;
    let asks = "waits for you: Pick a colour";
    let says = json!({"text": asks, "mark": "waiting", "short": asks});
    assert_eq!(waiting["current"]["says"], says);
    assert_eq!(plan["phases"][1]["says"], says);
    assert_eq!(
        before["groups"],
        json!({"waiting": 0, "work": 1, "next": 0, "completed": 1})
    );
    assert_eq!(
        waiting["groups"],
        json!({"waiting": 1, "work": 0, "next": 0, "completed": 1})
    );
    assert_ne!(waiting["stamp"], before["stamp"]);

    let answered = desk
        .board
        .post("/api/sessions/s/items/pick/user", &json!({"answer": "Red"}))
        .await;
    assert_eq!(answered.status, StatusCode::OK);
    let (after, plan) = desk.told("s").await;
    assert_eq!(after["current"]["says"], next);
    assert_eq!(plan["phases"][1]["says"], next);
    assert_eq!(after["stamp"], before["stamp"]);
}

#[tokio::test]
async fn a_step_the_user_did_is_told_until_the_session_records_it() {
    let desk = Desk::new(&["s"]);
    let directory = desk.initiative("walk");
    write_json(
        &directory.join("two/TASKS.json"),
        &json!({"tasks": [
            {"id": 1, "title": "Done", "status": "completed"},
            {"id": 2, "title": "Press the button", "type": "user", "status": "pending"},
        ]}),
    );
    desk.name("s", &directory).await;
    let _lifeline = desk.hold_lifeline("s");
    let item = json!({"kind": "action", "title": "Press it", "phase": "2", "task": "2"});
    let written = desk.board.patch("/api/sessions/s/items/press", &item).await;
    assert_eq!(written.status, StatusCode::OK);

    let (asked, plan) = desk.told("s").await;
    let asks = "waits for you: Press the button";
    let says = json!({"text": asks, "mark": "waiting", "short": asks});
    assert_eq!(asked["current"]["says"], says);
    assert_eq!(plan["phases"][1]["says"], says);
    assert_eq!(
        plan["phases"][1]["tasks"][1]["says"],
        json!({"text": "waits for you", "mark": "waiting"})
    );

    let ticked = desk
        .board
        .post("/api/sessions/s/items/press/user", &json!({"done": true}))
        .await;
    assert_eq!(ticked.status, StatusCode::OK);
    let (handed_back, plan) = desk.told("s").await;
    let phase_says = "you did Task 2, but the session has not recorded it";
    let short = "you did Task 2, not recorded yet";
    let says = json!({"text": phase_says, "mark": "waiting", "short": short});
    assert_eq!(handed_back["current"]["says"], says);
    assert_eq!(plan["phases"][1]["says"], says);
    assert_eq!(
        plan["phases"][1]["tasks"][1]["says"],
        json!({"text": "done by you, not recorded", "mark": "waiting"})
    );
    assert_ne!(handed_back["stamp"], asked["stamp"]);

    // The message with the tick, typed into the session and not yet reported back by it.
    let reference = desk.board.read_board("s")["items"]["press"]["user"]["seq"].clone();
    desk.edit_board("s", |board| {
        board["link"] = json!({
            "name": "work", "programPid": std::process::id(), "location": "host", "cwd": "/work",
            "takesDeliveries": true,
        });
        board["deliveries"]["press"] =
            json!({"ref": reference, "confirmed": false, "typed": "sent", "typedAt": 1.0});
    });
    let prompted = json!({
        "name": "work", "event": "UserPromptSubmit", "at": "2025-12-15T11:00:00.000Z",
        "marks": [format!("[[board:s-{reference}]]")],
    });
    report(&desk, &prompted).await;
    assert_eq!(desk.view("s").await["items"][0]["status"], "done");
    assert_eq!(
        desk.board.read_board("s")["session"]["derivedState"]["state"],
        "working"
    );
    let (taken_up, plan) = desk.told("s").await;
    assert_eq!(taken_up["current"]["says"], says);
    assert_eq!(plan["phases"][1]["says"], says);
    assert_eq!(
        plan["phases"][1]["tasks"][1]["says"],
        json!({"text": "done by you, not recorded", "mark": "waiting"})
    );

    report(
        &desk,
        &json!({"name": "work", "event": "Stop", "at": "2025-12-15T11:00:01.000Z"}),
    )
    .await;
    let (unrecorded, plan) = desk.told("s").await;
    let says = json!({"text": phase_says, "mark": "warn", "short": short});
    assert_eq!(unrecorded["current"]["says"], says);
    assert_eq!(plan["phases"][1]["says"], says);
    assert_eq!(
        plan["phases"][1]["tasks"][1]["says"],
        json!({"text": "done by you, not recorded", "mark": "warn"})
    );
    assert_ne!(unrecorded["stamp"], taken_up["stamp"]);
}

/// The session `s` reports an event.
async fn report(desk: &Desk, event: &Value) {
    let reply = desk.board.post("/api/sessions/s/events", event).await;
    assert_eq!(reply.json()["result"], "taken", "{event}");
}

#[tokio::test]
async fn a_malformed_item_does_not_keep_the_plan_from_being_told() {
    let desk = Desk::new(&["s"]);
    desk.name("s", &desk.initiative("walk")).await;
    desk.edit_board("s", |board| {
        board["items"] = json!({
            "bad": {"kind": "action", "title": "Bad", "phase": "2", "user": "done"},
            "good": {"kind": "action", "title": "Good", "phase": " 2 "},
        });
    });

    let plan = desk.plan("s").await;

    assert_eq!(plan.status, StatusCode::OK);
    assert_eq!(
        plan.json()["phases"][1]["says"]["text"],
        "waits for you: Good"
    );
}

#[tokio::test]
async fn a_new_answer_of_github_alone_changes_the_stamp() {
    let github = tempfile::tempdir().expect("a directory for gh");
    let program = github.path().join("gh");
    let script = format!("#!/bin/sh\n. '{}/answer'\n", github.path().display());
    fs::write(&program, script).expect("the stand-in");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("an executable");
    let answer = |state: &str| {
        let checks = json!({"data": {"repository": {"object": {
            "statusCheckRollup": {"state": state},
        }}}});
        let part = github.path().join("answer.part");
        fs::write(&part, format!("printf '%s' '{checks}'")).expect("an answer");
        fs::rename(part, github.path().join("answer")).expect("the answer in place");
    };
    answer("PENDING");

    let board = Harness::with_pull_request_refresh(PullRequestRefreshSettings {
        github: GithubSettings {
            program: program.into(),
            timeout: Duration::from_secs(60),
        },
        pause: Duration::from_millis(20),
    });
    let desk = Desk::over(board, &["s"]);
    let _lifeline = desk.hold_lifeline("s");
    desk.edit_board("s", |board| {
        board["session"]["derivedState"] = json!({
            "state": "working", "reason": "prompt", "since": "2025-12-15T07:00:00.000Z",
        });
        board["link"] = json!({
            "name": "work", "programPid": std::process::id(), "location": "cage", "cwd": "/work",
        });
    });
    let directory = desk.initiative("walk");
    let commit = format!(
        "https://github.com/example-owner/example-repo/commit/{:040}",
        1
    );
    write_json(
        &directory.join("PHASES.json"),
        &json!({"phases": [
            {"id": 1, "dir": "two", "status": "in_progress", "commitUrl": commit},
        ]}),
    );
    write_json(
        &directory.join("two/TASKS.json"),
        &json!({"tasks": [{"id": 1, "title": "Done", "status": "completed"}]}),
    );
    desk.name("s", &directory).await;
    let refreshing = desk.board.app.spawn_background().expect("background tasks");

    until_told(&desk, "waits for CI: running").await;
    let (running, _) = desk.told("s").await;
    answer("FAILURE");
    until_told(&desk, "CI failed").await;
    let (failed, plan) = desk.told("s").await;

    assert_ne!(failed["stamp"], running["stamp"]);
    assert_eq!(failed["current"]["changed"], running["current"]["changed"]);
    assert_eq!(
        plan["phases"][0]["says"],
        json!({"text": "CI failed", "mark": "warn", "short": "CI failed"})
    );
    refreshing.abort();
}

/// Waits until the current phase of the session `s` says `text`.
async fn until_told(desk: &Desk, text: &str) {
    let told = async {
        while desk.view("s").await["initiative"]["current"]["says"]["text"] != text {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let told = tokio::time::timeout(Duration::from_secs(10), told).await;
    assert!(told.is_ok(), "waited in vain for {text}");
}

#[tokio::test]
async fn a_manifest_without_the_newer_fields_gives_what_it_gave_and_what_is_told() {
    let desk = Desk::new(&["s"]);
    desk.name("s", &desk.initiative("walk")).await;

    let (summary, plan) = desk.told("s").await;

    let changed = &plan["phases"][1]["changed"];
    assert!(plan["changed"].is_string() && changed.is_string(), "{plan}");
    let task = |id: &str, title: &str, status: &str, says: Value| {
        json!({
            "id": id, "title": title, "type": null, "model": null, "status": status,
            "blockedBy": [], "outcome": null, "decision": null, "startedAt": null,
            "completedAt": null, "description": null, "says": says,
        })
    };
    let done = json!({"text": "done", "mark": "done"});
    let next = json!({"text": "next: Task 2 Open", "mark": "open", "short": "next: Task 2"});
    let ready = json!({"text": "ready\u{a0}·\u{a0}its session has ended", "mark": "open"});
    assert_eq!(
        plan,
        json!({
            "slug": "walk", "stamp": plan["stamp"], "changed": plan["changed"],
            "leftOut": null, "problem": null,
            "phases": [
                {
                    "id": "1", "title": "First", "status": "completed", "blockedBy": [],
                    "upstreamGate": null, "branch": null, "prUrl": null, "commitUrl": null,
                    "startedAt": null, "completedAt": null, "description": null,
                    "tasks": null, "leftOut": null, "problem": null,
                    "says": {"text": "done", "mark": "done", "short": ""},
                },
                {
                    "id": "2", "title": "Second", "status": "in_progress", "blockedBy": [],
                    "upstreamGate": null, "branch": null, "prUrl": null, "commitUrl": null,
                    "startedAt": null, "completedAt": null, "description": null, "waitsFor": [],
                    "changed": changed, "leftOut": null, "problem": null, "says": next,
                    "tasks": [
                        task("1", "Done", "completed", done.clone()),
                        task("2", "Open", "pending", ready),
                    ],
                },
            ],
        })
    );
    assert_eq!(
        summary,
        json!({
            "slug": "walk", "stamp": plan["stamp"], "total": 2,
            "counts": {"completed": 1, "in_progress": 1},
            "groups": {"waiting": 0, "work": 1, "next": 0, "completed": 1},
            "current": {
                "id": "2", "title": "Second", "done": 1, "total": 2, "split": true,
                "changed": changed, "says": next,
            },
            "currentCount": 1, "problem": null,
        })
    );
}

#[tokio::test]
async fn both_routes_refuse_a_foreign_host_and_naming_needs_json() {
    let desk = Desk::new(&["s"]);
    let body = || Body::from(json!({"directory": null}).to_string());
    let before = desk.board.read_board("s");
    let json = "application/json";
    let foreign_get = Harness::request_to("evil.example", Method::GET, &route("s"))
        .body(Body::empty())
        .expect("a request");
    let foreign_post = Harness::request_to("evil.example", Method::POST, &route("s"))
        .header(header::CONTENT_TYPE, json)
        .body(body())
        .expect("a request");
    let not_json = desk
        .board
        .request(Method::POST, &route("s"))
        .header(header::CONTENT_TYPE, "text/plain")
        .body(body())
        .expect("a request");

    for request in [foreign_get, foreign_post] {
        assert_eq!(desk.board.send(request).await.status, StatusCode::FORBIDDEN);
    }
    let refused = desk.board.send(not_json).await.status;
    assert!(refused.is_client_error(), "{refused}");
    assert_eq!(desk.board.read_board("s"), before);
}
