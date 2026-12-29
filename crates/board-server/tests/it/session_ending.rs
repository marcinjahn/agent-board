//! Ending a controllable session from the board.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::common::{Harness, Reply};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, StatusCode, header};
use board_core::pause;
use board_server::SessionHostTimings;
use board_session_host::end::EndTimings;
use board_session_host::socket_dir::{NameClaim, SessionName, SocketDirectory};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

/// How long an ending may take to be over.
const SETTLED_WITHIN: Duration = Duration::from_secs(20);
/// The waits of an ending that is to fail soon. A session host that says nothing still has the two
/// seconds in which it may answer, so the ending is seen under way before it fails.
const GIVES_UP_SOON: EndTimings = EndTimings {
    grace: Duration::from_millis(100),
    after_force: Duration::from_millis(100),
};
const POLL: Duration = Duration::from_millis(50);
/// How long the board may take to answer while a session is being ended.
const ANSWERED_WITHIN: Duration = Duration::from_secs(1);
const NOT_CONTROLLABLE: &str = "this session is not controllable";
const ENDED: &str = "this session has ended";
const HOST_GUARD_REFUSAL: &str = "open the board at http://127.0.0.1";
const ENDING: &str = "/api/sessions/s/ending";
const ENDING_BY_NAME: &str = "/api/start/work/ending";

/// A board with a control-socket directory of its own.
struct Desk {
    board: Harness,
    sockets: TempDir,
}

impl Desk {
    fn new() -> Self {
        Self::build(true, EndTimings::default())
    }

    /// A server that knows no control-socket directory.
    fn without_control_sockets() -> Self {
        Self::build(false, EndTimings::default())
    }

    /// A server that soon gives up on a session host that does not go.
    fn giving_up_soon() -> Self {
        Self::build(true, GIVES_UP_SOON)
    }

    fn build(with_sockets: bool, ending: EndTimings) -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let path = sockets.path().to_owned();
        let board = Harness::with_session_host_timings(
            |config| config.control_sockets = with_sockets.then_some(path),
            SessionHostTimings {
                ending,
                ..SessionHostTimings::default()
            },
        );
        Self { board, sockets }
    }

    /// A session host that holds its name and accepts connections but never says anything, which
    /// the ending of the session linked to `name` gives up on after waiting for it to go.
    /// Without the name held, its socket would count as a leftover and be removed.
    fn stalled(&self, name: &str) -> Stalled {
        let name: SessionName = name.parse().expect("a session name");
        let directory = SocketDirectory::new(self.sockets.path().to_owned());
        let claim = directory.claim(&name).expect("the name is free");
        let listener = UnixListener::bind(directory.socket_path(&name)).expect("a socket");
        let accepted = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&accepted);
        let task = tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((connection, _)) = listener.accept().await {
                held.push(connection);
                counted.fetch_add(1, Ordering::SeqCst);
            }
        });
        Stalled {
            accepted,
            task,
            _claim: claim,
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

    /// Asks to end session `sid`, as a client at `remote` does.
    async fn end_from(&self, sid: &str, remote: SocketAddr) -> Reply {
        let request = self
            .board
            .request(Method::POST, &format!("/api/sessions/{sid}/ending"))
            .header(header::CONTENT_TYPE, "application/json")
            .extension(ConnectInfo(remote))
            .body(Body::from("{}"))
            .expect("request");
        self.board.send(request).await
    }

    async fn end(&self, sid: &str) -> Reply {
        self.end_from(sid, SocketAddr::from(([127, 0, 0, 1], 47434)))
            .await
    }

    /// What the board poll shows of the ending of session `sid`, if anything.
    async fn shown(&self, sid: &str) -> Option<Value> {
        let session = self.board.get(&format!("/api/sessions/{sid}")).await.json();
        session.get("ending").cloned()
    }

    /// The `end_requested` events recorded so far.
    fn end_requests(&self) -> Vec<Value> {
        self.board
            .events()
            .into_iter()
            .filter(|event| event["event"] == "end_requested")
            .map(|mut event| {
                event.as_object_mut().expect("an event object").remove("at");
                event
            })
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

/// A session host that holds connections open without answering.
struct Stalled {
    accepted: Arc<AtomicUsize>,
    task: JoinHandle<()>,
    _claim: NameClaim,
}

impl Stalled {
    fn accepted(&self) -> usize {
        self.accepted.load(Ordering::SeqCst)
    }
}

impl Drop for Stalled {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn not_answering(name: &str) -> String {
    format!("nothing answers on the control socket of session {name}")
}

fn failed(name: &str) -> Value {
    json!({"state": "failed", "reason": not_answering(name)})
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
    assert_eq!(
        events[0],
        json!({
            "event": "end_requested",
            "session": "s",
            "name": "work",
            "remote": "127.0.0.1",
            "outcome": "gone",
        })
    );
}

#[tokio::test]
async fn owners_channel_an_end_over_it_is_recorded_without_a_remote_address() {
    let desk = Desk::new();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");

    let reply = desk
        .board
        .post_over_owners_channel(ENDING, &json!({}))
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    desk.until("recorded", async |desk| !desk.end_requests().is_empty())
        .await;
    assert_eq!(desk.end_requests()[0].get("remote"), None);
}

#[tokio::test]
async fn a_request_without_json_is_refused_and_ends_nothing() {
    let desk = Desk::new();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");

    let reply = desk
        .board
        .send(
            desk.board
                .request(Method::POST, ENDING)
                .body(Body::empty())
                .expect("request"),
        )
        .await;

    assert_eq!(reply.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(reply.error(), "send application/json");
    assert_eq!(desk.shown("s").await, None);
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_request_with_a_foreign_host_is_refused_and_ends_nothing() {
    let desk = Desk::new();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");

    let reply = desk
        .board
        .send(
            Harness::request_to("evil.example", Method::POST, ENDING)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .expect("request"),
        )
        .await;

    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.error(), HOST_GUARD_REFUSAL);
    assert_eq!(desk.shown("s").await, None);
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_session_without_a_board_is_a_404() {
    let desk = Desk::new();

    let reply = desk.end("ghost").await;

    let unknown = desk.board.get("/api/sessions/ghost").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(
        (reply.status, reply.error()),
        (unknown.status, unknown.error())
    );
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_session_id_that_is_not_valid_is_a_404() {
    let desk = Desk::new();
    desk.linked("s x", "work");

    let reply = desk.end("s%20x").await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_board_without_a_link_is_not_controllable() {
    let desk = Desk::new();
    desk.board.write_board(
        "s",
        &json!({"version": 1, "seq": 3, "session": {}, "items": {}, "deliveries": {}}),
    );
    let _lifeline = desk.live("s");

    let reply = desk.end("s").await;

    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.error(), NOT_CONTROLLABLE);
    assert_eq!(
        desk.end_requests(),
        [json!({
            "event": "end_requested",
            "session": "s",
            "remote": "127.0.0.1",
            "outcome": "refused",
            "error": NOT_CONTROLLABLE,
            "status": 409,
        })]
    );
    assert_eq!(desk.shown("s").await, None);
}

#[tokio::test]
async fn a_server_without_a_control_socket_directory_cannot_end() {
    let desk = Desk::without_control_sockets();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");

    let reply = desk.end("s").await;

    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.error(), NOT_CONTROLLABLE);
    assert_eq!(desk.end_requests().len(), 1);
    assert_eq!(desk.shown("s").await, None);
}

#[tokio::test]
async fn a_linked_session_that_is_not_live_has_ended() {
    let desk = Desk::new();
    desk.linked("s", "work");

    let reply = desk.end("s").await;

    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.error(), ENDED);
    assert_eq!(
        desk.end_requests(),
        [json!({
            "event": "end_requested",
            "session": "s",
            "remote": "127.0.0.1",
            "outcome": "refused",
            "error": ENDED,
            "status": 409,
        })]
    );
    assert_eq!(desk.shown("s").await, None);
}

/// Has Pause pressed on the board of session `s`, whose message is not typed yet.
fn press_pause(desk: &Desk) {
    let pressed = desk.board.change_board("s", |board| {
        pause::press(board, "s", false, jiff::Timestamp::now())
    });
    assert!(pressed.changed);
}

fn has_pause(desk: &Desk) -> bool {
    desk.board
        .change_board("s", |board| pause::exists(board))
}

#[tokio::test]
async fn ending_a_paused_session_that_is_not_live_ends_its_pause() {
    let desk = Desk::new();
    desk.linked("s", "work");
    press_pause(&desk);

    let reply = desk.end("s").await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json(), json!({"pauseEnded": true}));
    assert!(!has_pause(&desk));
    assert_eq!(
        desk.end_requests(),
        [json!({
            "event": "end_requested",
            "session": "s",
            "remote": "127.0.0.1",
            "outcome": "pause_ended",
        })]
    );
    assert_eq!(desk.shown("s").await, None);
}

#[tokio::test]
async fn a_refused_ending_leaves_the_pause() {
    let desk = Desk::without_control_sockets();
    desk.linked("s", "work");
    press_pause(&desk);
    let _lifeline = desk.live("s");

    let reply = desk.end("s").await;

    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.error(), NOT_CONTROLLABLE);
    assert!(has_pause(&desk));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_ending_ends_the_pause_and_leaves_nothing_to_type() {
    let desk = Desk::giving_up_soon();
    desk.linked("s", "work");
    press_pause(&desk);
    let _lifeline = desk.live("s");
    let _host = desk.stalled("work");

    let reply = desk.end("s").await;

    assert_eq!(reply.json(), json!({"ending": {"state": "ending"}}));
    assert!(!has_pause(&desk));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_that_does_not_answer_is_shown_ending_then_failed_with_the_reason() {
    let desk = Desk::giving_up_soon();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");
    let _host = desk.stalled("work");

    let started = tokio::time::Instant::now();
    let reply = desk.end("s").await;

    assert!(
        started.elapsed() < ANSWERED_WITHIN,
        "{:?}",
        started.elapsed()
    );
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json(), json!({"ending": {"state": "ending"}}));
    assert_eq!(desk.shown("s").await, Some(json!({"state": "ending"})));
    desk.until("shown as failed", async |desk| {
        desk.shown("s").await == Some(failed("work"))
    })
    .await;
    desk.until("recorded", async |desk| !desk.end_requests().is_empty())
        .await;
    assert_eq!(
        desk.end_requests(),
        [json!({
            "event": "end_requested",
            "session": "s",
            "name": "work",
            "remote": "127.0.0.1",
            "outcome": "failed",
            "error": not_answering("work"),
        })]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_request_joins_the_ending_in_progress() {
    let desk = Desk::giving_up_soon();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");
    let host = desk.stalled("work");

    let first = desk.end("s").await;
    let second = desk
        .end_from("s", SocketAddr::from(([198, 51, 100, 7], 52000)))
        .await;

    for reply in [&first, &second] {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        assert_eq!(reply.json(), json!({"ending": {"state": "ending"}}));
    }
    desk.until("recorded", async |desk| desk.end_requests().len() >= 2)
        .await;
    assert_eq!(host.accepted(), 1);
    assert_eq!(
        desk.end_requests(),
        [
            json!({
                "event": "end_requested",
                "session": "s",
                "name": "work",
                "remote": "127.0.0.1",
                "outcome": "failed",
                "error": not_answering("work"),
            }),
            json!({
                "event": "end_requested",
                "session": "s",
                "name": "work",
                "remote": "198.51.100.7",
                "outcome": "failed",
                "error": not_answering("work"),
                "joined": true,
            }),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn using_the_control_again_clears_the_failure() {
    let desk = Desk::giving_up_soon();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");
    let _host = desk.stalled("work");
    desk.end("s").await;
    desk.until("shown as failed", async |desk| {
        desk.shown("s").await == Some(failed("work"))
    })
    .await;

    let reply = desk.end("s").await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(desk.shown("s").await, Some(json!({"state": "ending"})));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_board_poll_and_another_write_are_answered_while_ending() {
    let desk = Desk::new();
    desk.linked("s", "work");
    desk.board.write_board(
        "other",
        &json!({"version": 1, "seq": 3, "session": {}, "items": {}, "deliveries": {}}),
    );
    let _lifeline = desk.live("s");
    let _host = desk.stalled("work");
    desk.end("s").await;

    let poll = tokio::time::timeout(ANSWERED_WITHIN, desk.board.get("/api/board"))
        .await
        .expect("the board poll is answered while ending");
    let write = tokio::time::timeout(
        ANSWERED_WITHIN,
        desk.board.patch(
            "/api/sessions/other/items/i",
            &json!({"kind": "note", "title": "Other"}),
        ),
    )
    .await
    .expect("another write is answered while ending");

    assert_eq!(poll.status, StatusCode::OK, "{}", poll.text());
    assert_eq!(write.status, StatusCode::OK, "{}", write.text());
    assert_eq!(desk.shown("s").await, Some(json!({"state": "ending"})));
}

#[tokio::test]
async fn ending_by_a_name_the_server_did_not_start_is_an_unknown_path() {
    let desk = Desk::new();
    let host = desk.stalled("work");

    let reply = desk.board.post(ENDING_BY_NAME, &json!({})).await;

    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.text());
    assert_eq!(reply.error(), format!("nothing at POST {ENDING_BY_NAME}"));
    assert_eq!(host.accepted(), 0);
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn ending_by_the_name_of_a_registered_session_is_refused_with_its_sid() {
    let desk = Desk::new();
    desk.linked("s", "work");
    let _lifeline = desk.live("s");

    let reply = desk.board.post(ENDING_BY_NAME, &json!({})).await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({"error": "this session has registered", "sid": "s"})
    );
    let mut events = desk.end_requests();
    for event in &mut events {
        event
            .as_object_mut()
            .expect("an event object")
            .remove("remote");
    }
    assert_eq!(
        events,
        [json!({
            "event": "end_requested",
            "name": "work",
            "outcome": "refused",
            "error": "this session has registered",
            "status": 409,
        })]
    );
    assert_eq!(desk.shown("s").await, None);
}
