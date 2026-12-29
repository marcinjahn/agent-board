//! The session tags the server tells the session hosts, which draw them as the tag edge. The
//! session hosts are sockets that play one.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use board_core::session_tag::SessionTag;
use board_server::{DeliveryTimings, SessionHostTimings};
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{NameClaim, SessionName, SocketDirectory};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::common::{Harness, Reply, capture_logs, logged};

/// Longer than anything a test waits for takes.
const PATIENCE: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(10);
/// How long an answer may take that no session host holds up.
const UNHINDERED: Duration = Duration::from_secs(5);
/// How long the server waits for a session host here, so that a wait shows in the time of an
/// answer.
const HELD_UP: Duration = Duration::from_secs(60);

/// How a session host treats those that connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manner {
    Takes,
    /// Takes a session tag, and closes the connection only when the test lets it.
    ClosesWhenTold,
    /// Never answers the handshake.
    Silent,
    /// Closes the connection once it was sent a session tag, as one that does not know it.
    Old,
}

#[derive(Debug, Default)]
struct Heard {
    tags: Mutex<Vec<Option<SessionTag>>>,
    /// Connections that a silent session host holds open.
    held: Mutex<Vec<UnixStream>>,
}

/// A socket that plays the session host of one session.
struct Host {
    heard: Arc<Heard>,
    closing: Arc<Semaphore>,
    task: JoinHandle<()>,
    _claim: NameClaim,
}

impl Host {
    fn told(&self) -> Vec<Option<SessionTag>> {
        self.heard.tags.lock().expect("the tags").clone()
    }

    async fn until_told(&self, expected: &[Option<SessionTag>]) {
        until(&format!("told {expected:?}"), || {
            self.told().len() >= expected.len()
        })
        .await;
        assert_eq!(self.told(), expected);
    }

    async fn until_connected_to_in_silence(&self) {
        until("connected to", || {
            !self.heard.held.lock().expect("the connections").is_empty()
        })
        .await;
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn play_host(
    mut stream: UnixStream,
    manner: Manner,
    info: SessionInfo,
    heard: Arc<Heard>,
    closing: Arc<Semaphore>,
) {
    if manner == Manner::Silent {
        heard.held.lock().expect("the connections").push(stream);
        return;
    }
    let hello = Hello::new(Role::SessionHost);
    if protocol::accept(&mut stream, &hello).await.is_err()
        || protocol::write_message(&mut stream, &Message::SessionInfo(info))
            .await
            .is_err()
    {
        return;
    }
    while let Ok(Some(message)) = protocol::read_message(&mut stream).await {
        let Message::SessionTag { tag } = message else {
            continue;
        };
        heard.tags.lock().expect("the tags").push(tag);
        match manner {
            Manner::Old => return,
            Manner::ClosesWhenTold => closing
                .acquire()
                .await
                .expect("the semaphore is open")
                .forget(),
            Manner::Takes | Manner::Silent => {}
        }
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "never {what}");
        tokio::time::sleep(POLL).await;
    }
}

/// A board with a control-socket directory of its own.
struct Desk {
    board: Harness,
    sockets: TempDir,
}

impl Desk {
    fn new() -> Self {
        Self::with_tag_edge(true)
    }

    fn with_tag_edge(tag_edge: bool) -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let path = sockets.path().to_owned();
        let board = Harness::with_session_host_timings(
            |config| {
                config.control_sockets = Some(path);
                config.tag_edge = tag_edge;
            },
            SessionHostTimings {
                delivery: DeliveryTimings {
                    handshake: HELD_UP,
                    write: HELD_UP,
                    close: HELD_UP,
                },
                ..SessionHostTimings::default()
            },
        );
        Self { board, sockets }
    }

    /// The session host `name`, whose program is this test.
    fn host(&self, name: &str, manner: Manner) -> Host {
        let session: SessionName = name.parse().expect("a session name");
        let directory = SocketDirectory::new(self.sockets.path().to_owned());
        let claim = directory.claim(&session).expect("the name is free");
        let listener = UnixListener::bind(directory.socket_path(&session)).expect("a socket");
        let heard = Arc::new(Heard::default());
        let closing = Arc::new(Semaphore::new(0));
        let info = SessionInfo {
            name: name.to_owned(),
            kind: SessionKind::Claude,
            location: SessionLocation::Host,
            directory: "/work".to_owned(),
            program_pid: std::process::id(),
            session_host_pids: vec![1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: true,
            resumed_start: None,
        };
        let task = tokio::spawn({
            let heard = Arc::clone(&heard);
            let closing = Arc::clone(&closing);
            async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(play_host(
                        stream,
                        manner,
                        info.clone(),
                        Arc::clone(&heard),
                        Arc::clone(&closing),
                    ));
                }
            }
        });
        Host {
            heard,
            closing,
            task,
            _claim: claim,
        }
    }

    /// Writes the board of session `sid`, linked to the session host of the same name.
    fn write_linked(&self, sid: &str, tag: Option<SessionTag>) {
        let link = json!({
            "name": sid,
            "programPid": std::process::id(),
            "location": "host",
            "cwd": "/work",
        });
        self.write(sid, tag, Some(link));
    }

    fn write(&self, sid: &str, tag: Option<SessionTag>, link: Option<Value>) {
        let mut board = json!({
            "version": 1,
            "seq": 1,
            "session": {"title": "Work"},
            "items": {},
        });
        if let Some(tag) = tag {
            board["session"]["tag"] = json!(tag.word());
        }
        if let Some(link) = link {
            board["link"] = link;
        }
        self.board.write_board(sid, &board);
    }

    /// Marks the session as running for as long as the file is kept.
    fn live(&self, sid: &str) -> File {
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    async fn press(&self, sid: &str, tag: Option<SessionTag>) -> Reply {
        let body = json!({"tag": tag.map(SessionTag::word)});
        let reply = self
            .board
            .post(&format!("/api/sessions/{sid}/tag"), &body)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        reply
    }

    async fn register(&self, sid: &str, again: bool) {
        let mut body = json!({"hostPid": std::process::id(), "cwd": "/work"});
        if again {
            body["again"] = json!(true);
        }
        let reply = self
            .board
            .post(&format!("/api/sessions/{sid}/registration"), &body)
            .await;
        assert_eq!(reply.json(), json!({"controllable": true}));
    }

    /// Finishes once nothing is being sent to a session host.
    async fn settled(&self) {
        tokio::time::timeout(PATIENCE, self.board.app.connections_closed())
            .await
            .expect("every sending ends");
    }
}

#[tokio::test]
async fn a_tag_that_is_set_changed_and_removed_reaches_the_session_host() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    desk.write_linked("work", None);
    let steps = [Some(SessionTag::Sky), Some(SessionTag::Pink), None];

    for (step, tag) in steps.into_iter().enumerate() {
        desk.press("work", tag).await;

        host.until_told(&steps[..=step]).await;
    }

    desk.settled().await;
    assert_eq!(host.told(), steps);
}

#[tokio::test]
async fn presses_while_a_tag_is_being_sent_end_with_the_last_one() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::ClosesWhenTold);
    desk.write_linked("work", None);

    desk.press("work", Some(SessionTag::Sky)).await;
    host.until_told(&[Some(SessionTag::Sky)]).await;
    desk.press("work", Some(SessionTag::Pink)).await;
    desk.press("work", Some(SessionTag::Teal)).await;
    assert_eq!(host.told(), [Some(SessionTag::Sky)]);
    host.closing.add_permits(Semaphore::MAX_PERMITS);

    desk.settled().await;
    assert_eq!(host.told(), [Some(SessionTag::Sky), Some(SessionTag::Teal)]);
}

#[tokio::test]
async fn two_quick_presses_end_with_the_later_tag() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    desk.write_linked("work", None);

    desk.press("work", Some(SessionTag::Lime)).await;
    desk.press("work", Some(SessionTag::Purple)).await;

    desk.settled().await;
    assert_eq!(host.told().last(), Some(&Some(SessionTag::Purple)));
}

#[tokio::test]
async fn a_registration_tells_the_session_host_the_tag_or_that_there_is_none() {
    for tag in [Some(SessionTag::Teal), None] {
        let desk = Desk::new();
        let host = desk.host("work", Manner::Takes);
        desk.write("s", tag, None);

        desk.register("s", false).await;
        host.until_told(&[tag]).await;
        desk.settled().await;
        desk.register("s", true).await;

        host.until_told(&[tag, tag]).await;
    }
}

#[tokio::test]
async fn a_new_session_id_brings_the_session_host_the_tag_that_moved_to_it() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    desk.write("old", Some(SessionTag::Teal), None);
    desk.register("old", false).await;
    host.until_told(&[Some(SessionTag::Teal)]).await;
    desk.settled().await;

    desk.register("new", false).await;

    assert_eq!(desk.board.read_board("new")["session"]["tag"], "teal");
    host.until_told(&[Some(SessionTag::Teal), Some(SessionTag::Teal)])
        .await;
}

#[tokio::test]
async fn the_start_of_the_server_reaches_the_live_sessions_with_a_tag_only() {
    let desk = Desk::new();
    let tagged = desk.host("tagged", Manner::Takes);
    let untagged = desk.host("untagged", Manner::Takes);
    let ended = desk.host("ended", Manner::Takes);
    let unlinked = desk.host("unlinked", Manner::Takes);
    desk.write_linked("tagged", Some(SessionTag::Teal));
    desk.write_linked("untagged", None);
    desk.write_linked("ended", Some(SessionTag::Pink));
    desk.write("unlinked", Some(SessionTag::Sky), None);
    let _live = ["tagged", "untagged", "unlinked"].map(|sid| desk.live(sid));

    let _background = desk.board.app.spawn_background();

    // The pass starts all its sendings at once, so the others would be under way by now.
    tagged.until_told(&[Some(SessionTag::Teal)]).await;
    desk.settled().await;
    assert_eq!(tagged.told(), [Some(SessionTag::Teal)]);
    for other in [&untagged, &ended, &unlinked] {
        assert_eq!(other.told(), []);
    }
    desk.board.app.shutdown().cancel();
}

#[tokio::test]
async fn with_the_tag_edge_switched_off_the_session_host_is_told_none_for_every_tag() {
    let desk = Desk::with_tag_edge(false);
    let host = desk.host("work", Manner::Takes);
    desk.write_linked("work", Some(SessionTag::Teal));
    let _live = desk.live("work");

    let _background = desk.board.app.spawn_background();
    host.until_told(&[None]).await;
    desk.settled().await;
    let reply = desk.press("work", Some(SessionTag::Lime)).await;

    assert_eq!(reply.json()["tag"], "lime");
    host.until_told(&[None, None]).await;
    desk.settled().await;
    desk.register("work", true).await;
    host.until_told(&[None, None, None]).await;
    desk.board.app.shutdown().cancel();
}

#[tokio::test]
async fn a_session_host_that_does_not_take_the_tag_changes_nothing_of_the_answer() {
    capture_logs();
    for manner in [None, Some(Manner::Silent), Some(Manner::Old)] {
        let desk = Desk::new();
        let host = manner.map(|manner| desk.host("work", manner));
        desk.write_linked("work", None);

        let asked = Instant::now();
        let reply = desk.press("work", Some(SessionTag::Sky)).await;
        assert!(asked.elapsed() < UNHINDERED, "{manner:?}");

        assert_eq!(reply.json()["tag"], "sky", "{manner:?}");
        if let (Some(Manner::Silent), Some(host)) = (manner, &host) {
            host.until_connected_to_in_silence().await;
        }
        // The board can be written while the session host is waited for.
        let asked = Instant::now();
        let reply = desk.press("work", Some(SessionTag::Pink)).await;
        assert!(asked.elapsed() < UNHINDERED, "{manner:?}");
        assert_eq!(
            reply.json(),
            desk.board.get("/api/sessions/work").await.json()
        );

        // A stop does not wait for a session host that does not answer.
        desk.board.app.shutdown().cancel();
        desk.settled().await;
        let events: Vec<Value> = desk
            .board
            .events()
            .iter()
            .map(|event| event["event"].clone())
            .collect();
        assert_eq!(events, ["tag_changed", "tag_changed"], "{manner:?}");
    }
    assert_eq!(logged(), "");
}

#[tokio::test]
async fn none_for_a_session_without_a_tag_is_not_sent() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    desk.write_linked("work", None);

    desk.press("work", None).await;
    desk.settled().await;
    assert_eq!(host.told(), []);

    desk.press("work", Some(SessionTag::Sky)).await;
    host.until_told(&[Some(SessionTag::Sky)]).await;
}
