//! Sessions naming the directory of the initiative they carry out, and what the board shows of it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use common::{Harness, Reply};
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
        let board = Harness::new();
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
    assert_eq!(
        summary["current"],
        json!({"id": "2", "title": "Second", "done": 1, "total": 2, "split": true})
    );
    assert_eq!(desk.view("s").await["initiative"], summary);
    let plan = desk.plan("s").await;
    assert_eq!(plan.status, StatusCode::OK);
    let plan = plan.json();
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
            "session none has no board yet; create it with `session-board session`"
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
    let item = json!({"kind": "action", "title": "T"});

    for reply in [
        desk.name("s", &directory).await,
        desk.name("s", &missing).await,
        desk.plan("s").await,
        board.get("/api/board").await,
        board.get("/api/sessions/s").await,
        board.patch("/api/sessions/s", &json!({"now": "n"})).await,
        board.patch("/api/sessions/s/items/i", &item).await,
        board.post("/api/sessions/s/shown", &json!({})).await,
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
async fn patching_a_session_changes_neither_its_directory_nor_its_summary() {
    let desk = Desk::new(&["s", "other"]);
    desk.name("s", &desk.initiative("walk")).await;
    let stored = desk.board.read_board("s")["session"]["initiativeDir"].clone();
    let other = desk.initiative("other");
    let body = json!({"initiativeDir": other, "initiative": {"slug": "sent"}, "now": "n"});

    let patched = desk.board.patch("/api/sessions/s", &body).await.json();
    assert_eq!(patched["initiative"]["slug"], "walk");
    assert_eq!(
        desk.board.read_board("s")["session"]["initiativeDir"],
        stored
    );

    let patched = desk.board.patch("/api/sessions/other", &body).await.json();
    assert_eq!(patched["now"], "n");
    assert_eq!(patched.get("initiative"), None);
    let session = desk.board.read_board("other")["session"].clone();
    assert_eq!(session.get("initiativeDir"), None);
    assert_eq!(session.get("initiative"), None);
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
