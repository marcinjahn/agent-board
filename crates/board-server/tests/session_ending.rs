//! Ending a controllable session from the board.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs::{self, File};
use std::time::Duration;

use axum::http::StatusCode;
use common::Harness;
use serde_json::{Value, json};
use tempfile::TempDir;

/// How long an ending that needs no waiting may take to be over.
const SETTLED_WITHIN: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);

/// A board with a control-socket directory of its own.
struct Desk {
    board: Harness,
    _sockets: TempDir,
}

impl Desk {
    fn new() -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let path = sockets.path().to_owned();
        let board = Harness::with_config(|config| config.control_sockets = Some(path));
        Self {
            board,
            _sockets: sockets,
        }
    }

    /// Writes the board of session `sid`, linked to session host `name`.
    fn linked(&self, sid: &str, name: &str) {
        self.board.write_board(
            sid,
            &json!({
                "version": 1,
                "seq": 3,
                "session": {"title": "Work"},
                "items": {},
                "deliveries": {},
                "link": {"name": name, "programPid": 48211, "location": "host", "cwd": "/work"},
            }),
        );
    }

    /// Marks the session as running for as long as the file is kept.
    fn live(&self, sid: &str) -> File {
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    /// The `end_requested` events recorded so far.
    fn end_requests(&self) -> Vec<Value> {
        self.board
            .events()
            .into_iter()
            .filter(|event| event["event"] == "end_requested")
            .collect()
    }

    /// Waits until `done` holds, and fails the test if it does not soon.
    async fn until(&self, what: &str, mut done: impl AsyncFnMut(&Self) -> bool) {
        let deadline = tokio::time::Instant::now() + SETTLED_WITHIN;
        while !done(self).await {
            assert!(tokio::time::Instant::now() < deadline, "never {what}");
            tokio::time::sleep(POLL).await;
        }
    }
}

#[tokio::test]
async fn a_session_whose_session_host_is_gone_is_answered_at_once_and_shown_as_ended() {
    let desk = Desk::new();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");

    let reply = desk.board.post("/api/sessions/s/ending", &json!({})).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json(), json!({"ending": {"state": "ending"}}));
    desk.until("shown as ended", async |desk| {
        desk.board.get("/api/sessions/s").await.json()["ending"] == json!({"state": "ended"})
    })
    .await;
    desk.until("recorded", async |desk| !desk.end_requests().is_empty())
        .await;
    let events = desk.end_requests();
    assert_eq!(events.len(), 1, "{events:?}");
    let mut event = events[0].clone();
    event.as_object_mut().expect("an event object").remove("at");
    assert_eq!(
        event,
        json!({
            "event": "end_requested",
            "session": "s",
            "name": "work",
            "remote": "127.0.0.1",
            "outcome": "gone",
        })
    );
}
