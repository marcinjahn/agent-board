//! The routes that start, pause, resume, silence and tag sessions, send them the user's messages and
//! open windows for them: a session is refused there, and a caller without a credential is served.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::File;
use std::sync::Arc;

use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::{Method, Request, StatusCode};
use board_core::session_tag::SessionTag;
use board_core::{pause, time};
use board_session_host::socket_dir::SessionName;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::callers_record::{Host, bearer};
use crate::common::Reply;
use crate::pause::live;
use crate::resumed_start::{Bench, SID};
use crate::start_session::serve_listings;

const WORKING: &str = "working";
const PAUSED: &str = "paused";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    ResumedStart,
    Start,
    Pause,
    Resume,
    PauseAll,
    Silence,
    Tag,
    Message,
}

const ACTIONS: [Action; 8] = [
    Action::ResumedStart,
    Action::Start,
    Action::Pause,
    Action::Resume,
    Action::PauseAll,
    Action::Silence,
    Action::Tag,
    Action::Message,
];

/// A board on which each of the actions has something to do: an ended session that can be started
/// again, a live session at work and a live paused one.
struct Sessions {
    bench: Bench,
    _lifelines: [File; 2],
    hosts: Vec<JoinHandle<()>>,
}

impl Sessions {
    fn new() -> Self {
        let bench = Bench::with_ended("host");
        let board = &bench.desk.board;
        let mut hosts = Vec::new();
        let lifelines = [WORKING, PAUSED].map(|sid| {
            board.write_board(
                sid,
                &json!({
                    "version": 1,
                    "seq": 1,
                    "session": {
                        "title": "Work",
                        "derivedState": {
                            "state": "working",
                            "reason": "prompt",
                            "since": "2025-12-15T06:00:00.000Z",
                        },
                    },
                    "items": {},
                    "deliveries": {},
                    "link": {
                        "name": sid,
                        "programPid": std::process::id(),
                        "location": "host",
                        "cwd": bench.desk.directory(),
                        "takesDeliveries": true,
                    },
                }),
            );
            let name: SessionName = sid.parse().expect("a session name");
            hosts.push(serve_listings(
                &bench.desk.sockets(),
                &name,
                Vec::new(),
                || None,
                Arc::default(),
            ));
            live(board, sid)
        });
        let at = time::parse("2025-12-15T07:00:00.000Z").expect("a time");
        board.change_board(PAUSED, |board| {
            assert!(pause::press(board, PAUSED, false, at).changed);
        });
        Self {
            bench,
            _lifelines: lifelines,
            hosts,
        }
    }

    /// Serves the session host that a start waits for.
    fn expect_start(&mut self) {
        self.hosts.push(serve_listings(
            &self.bench.desk.sockets(),
            &self.bench.desk.name(),
            vec![4240, 1],
            || None,
            Arc::default(),
        ));
    }

    fn request(&self, action: Action, secret: Option<&str>) -> Request<Body> {
        let (path, body) = match action {
            Action::ResumedStart => (format!("/api/sessions/{SID}/resumed-start"), json!({})),
            Action::Start => (
                "/api/start".to_owned(),
                json!({"directory": self.bench.desk.directory(), "location": "host"}),
            ),
            Action::Pause => (
                format!("/api/sessions/{WORKING}/pause"),
                json!({"force": false}),
            ),
            Action::Resume => (format!("/api/sessions/{PAUSED}/resume"), json!({})),
            Action::PauseAll => ("/api/pauses".to_owned(), json!({"force": false})),
            Action::Silence => (
                format!("/api/sessions/{WORKING}/silenced"),
                json!({"silenced": true}),
            ),
            Action::Tag => (
                format!("/api/sessions/{WORKING}/tag"),
                json!({"tag": SessionTag::Teal.word()}),
            ),
            Action::Message => (
                format!("/api/sessions/{WORKING}/messages"),
                json!({"text": "Run the tests"}),
            ),
        };
        self.post(&path, &body, secret)
    }

    fn post(&self, path: &str, body: &Value, secret: Option<&str>) -> Request<Body> {
        let mut request = self
            .bench
            .desk
            .board
            .request(Method::POST, path)
            .header(CONTENT_TYPE, "application/json");
        if let Some(secret) = secret {
            request = request.header(AUTHORIZATION, bearer(secret));
        }
        request
            .body(Body::from(body.to_string()))
            .expect("a request")
    }

    fn boards(&self) -> [Value; 3] {
        [SID, WORKING, PAUSED].map(|sid| self.bench.desk.board.read_board(sid))
    }
}

impl Drop for Sessions {
    fn drop(&mut self) {
        for host in &self.hosts {
            host.abort();
        }
    }
}

fn status_and_body(reply: &Reply) -> (StatusCode, Value) {
    (reply.status, reply.json())
}

#[tokio::test]
async fn a_sessions_key_is_refused_where_sessions_are_started_paused_tagged_and_written_to() {
    let sessions = Sessions::new();
    let board = &sessions.bench.desk.board;
    let own = Host::serve(&sessions.bench.desk.sockets(), "own");
    let before = sessions.boards();

    let mut answers = Vec::new();
    for action in ACTIONS {
        let request = sessions.request(action, Some(own.key.expose()));
        let on_port = board.send(request).await;
        let request = sessions.request(action, Some(own.key.expose()));
        let on_owners_channel = board.send_over_owners_channel(request).await;
        answers.push((
            action,
            [on_port, on_owners_channel].map(|reply| status_and_body(&reply)),
        ));
    }

    let refused = (
        StatusCode::FORBIDDEN,
        json!({"error": "this is not for a session"}),
    );
    let expected = ACTIONS.map(|action| (action, [refused.clone(), refused.clone()]));
    assert_eq!(answers, expected);
    assert_eq!(sessions.bench.starts(), Vec::<String>::new());
    assert_eq!(sessions.boards(), before);
    assert_eq!(board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_sessions_key_sends_no_message_to_its_own_session_either() {
    let sessions = Sessions::new();
    let board = &sessions.bench.desk.board;
    let own = Host::serve(&sessions.bench.desk.sockets(), "own");
    let mut linked = board.read_board(WORKING);
    linked["link"]["name"] = json!("own");
    board.write_board("own", &linked);
    let _lifeline = live(board, "own");
    let path = "/api/sessions/own/messages";
    let request = sessions.post(path, &json!({"text": "Hello"}), Some(own.key.expose()));

    let reply = board.send(request).await;

    assert_eq!(
        status_and_body(&reply),
        (
            StatusCode::FORBIDDEN,
            json!({"error": "this is not for a session"})
        )
    );
    assert_eq!(board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_sessions_key_opens_no_window() {
    let sessions = Sessions::new();
    let board = &sessions.bench.desk.board;
    let own = Host::serve(&sessions.bench.desk.sockets(), "own");
    let path = format!("/api/sessions/{WORKING}/window");
    let request = || sessions.post(&path, &json!({}), Some(own.key.expose()));

    let on_port = board.send(request()).await;
    let on_owners_channel = board.send_over_owners_channel(request()).await;

    for reply in [on_port, on_owners_channel] {
        assert_eq!(
            status_and_body(&reply),
            (
                StatusCode::FORBIDDEN,
                json!({"error": "this is not for a session"})
            )
        );
    }
    assert_eq!(sessions.bench.starts(), Vec::<String>::new());
    assert_eq!(board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_caller_without_a_credential_may_ask_for_a_window() {
    let sessions = Sessions::new();
    let request = sessions.post(&format!("/api/sessions/{SID}/window"), &json!({}), None);

    let reply = sessions.bench.desk.board.send(request).await;

    assert_eq!(
        status_and_body(&reply),
        (
            StatusCode::CONFLICT,
            json!({"error": "this session has ended"})
        )
    );
}

#[tokio::test]
async fn a_caller_without_a_credential_is_served_there() {
    let mut statuses = Vec::new();
    for action in ACTIONS {
        let mut sessions = Sessions::new();
        if matches!(action, Action::ResumedStart | Action::Start) {
            sessions.expect_start();
        }

        let request = sessions.request(action, None);
        let reply = sessions.bench.desk.board.send(request).await;

        let (status, answer) = status_and_body(&reply);
        statuses.push((action, status));
        if status != StatusCode::OK {
            continue;
        }
        match action {
            Action::ResumedStart | Action::Start => {
                assert_eq!(
                    answer,
                    json!({"name": sessions.bench.desk.name().as_str()}),
                    "{action:?}"
                );
                assert_eq!(sessions.bench.starts().len(), 1, "{action:?}");
            }
            Action::Pause => assert_eq!(answer["pause"]["state"], "pausing", "{answer}"),
            Action::Resume => assert_eq!(answer, json!({"pause": null})),
            Action::PauseAll => assert_eq!(answer["asked"][0]["sid"], WORKING, "{answer}"),
            Action::Silence => assert!(answer["silenced"]["since"].is_string(), "{answer}"),
            Action::Tag => assert_eq!(answer["tag"], SessionTag::Teal.word(), "{answer}"),
            Action::Message => assert!(answer["id"].is_string(), "{answer}"),
        }
    }

    assert_eq!(statuses, ACTIONS.map(|action| (action, StatusCode::OK)));
}
