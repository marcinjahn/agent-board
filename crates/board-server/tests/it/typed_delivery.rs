//! Typed delivery: what the server hands to which session host, in which order, and what it
//! records of it. The session hosts are sockets that play one.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::{Harness, PORT, Reply, Served, capture_logs, logged};
use axum::http::StatusCode;
use axum::http::header::{HOST, ORIGIN};
use board_server::{DeliveryTimings, SessionHostTimings};
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{NameClaim, SessionName, SocketDirectory};
use futures_util::SinkExt;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::{TcpStream, UnixListener, UnixStream};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message as PageMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{WebSocketStream, client_async};

mod messages;
mod pauses;

const PROGRAM_PID: u32 = 48211;
/// Longer than anything a test waits for takes.
const PATIENCE: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(10);
/// How long a test waits to see that nothing is typed.
const QUIET: Duration = Duration::from_millis(300);
/// How long a delivery may take that nothing holds up. A session host that hangs holds one up for
/// five seconds.
const UNHINDERED: Duration = Duration::from_secs(3);
/// How long a server waits for the handshake in the tests of a session host that never answers it.
const HANDSHAKE: Duration = Duration::from_millis(100);
/// How often a server sweeps its boards in the tests of the sweep.
const SWEEP: Duration = Duration::from_millis(20);
const HANDED_BACK_AT: &str = "2025-12-15T10:00:00Z";
const PULL: &str = "https://github.com/example-org/shop/pull/42";
/// The row of the deployment of [`PULL`].
const ROW: &str = "deploy-shop-42";
/// What a board files the delivery of a request for [`ROW`] under.
const REQUEST: &str = "deploy-shop-42#request";

/// How a session host treats those that connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manner {
    Takes,
    /// Takes what it is given, and closes the connection only when the test lets it.
    ClosesWhenTold,
    /// Never answers the handshake, and closes the connection only when the test lets it.
    Hangs,
    SpeaksAnotherVersion,
    /// Closes the connection instead of answering the handshake.
    HangsUp,
    /// Closes the connection once the handshake is done.
    ClosesEarly,
}

#[derive(Debug, Default)]
struct Heard {
    /// The messages delivered and the input of pages, in the order they came.
    typed: Mutex<Vec<String>>,
    connected: AtomicUsize,
    joined: AtomicUsize,
}

/// A socket that plays the session host of one session.
struct Host {
    heard: Arc<Heard>,
    closing: Arc<Semaphore>,
    task: JoinHandle<()>,
    _claim: NameClaim,
}

impl Host {
    fn typed(&self) -> Vec<String> {
        self.heard.typed.lock().expect("what was typed").clone()
    }

    fn connected(&self) -> usize {
        self.heard.connected.load(Ordering::SeqCst)
    }

    fn joined(&self) -> usize {
        self.heard.joined.load(Ordering::SeqCst)
    }

    /// Closes the connection of one delivery to a host that closes it only when told.
    fn close_one(&self) {
        self.closing.add_permits(1);
    }

    async fn until_typed(&self, expected: &[&str]) {
        until(&format!("typed {expected:?}"), || {
            self.typed().len() >= expected.len()
        })
        .await;
        assert_eq!(self.typed(), expected);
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
    let mut hello = Hello::new(Role::SessionHost);
    match manner {
        Manner::Hangs => {
            until_told_to_close(&closing).await;
            return;
        }
        Manner::HangsUp => return,
        Manner::SpeaksAnotherVersion => hello.versions = vec![u16::MAX],
        Manner::Takes | Manner::ClosesWhenTold | Manner::ClosesEarly => {}
    }
    if protocol::accept(&mut stream, &hello).await.is_err() || manner == Manner::ClosesEarly {
        return;
    }
    if protocol::write_message(&mut stream, &Message::SessionInfo(info))
        .await
        .is_err()
    {
        return;
    }
    let mut delivered = false;
    while let Ok(Some(message)) = protocol::read_message(&mut stream).await {
        let typed = match message {
            Message::Deliver { text } => {
                delivered = true;
                text
            }
            Message::Input(bytes) => String::from_utf8(bytes).expect("UTF-8 input"),
            Message::Join => {
                heard.joined.fetch_add(1, Ordering::SeqCst);
                continue;
            }
            Message::ConfirmHandled => {
                if protocol::write_message(&mut stream, &Message::Handled)
                    .await
                    .is_err()
                {
                    return;
                }
                continue;
            }
            _ => continue,
        };
        heard.typed.lock().expect("what was typed").push(typed);
    }
    if delivered && manner == Manner::ClosesWhenTold {
        until_told_to_close(&closing).await;
    }
}

async fn until_told_to_close(closing: &Semaphore) {
    closing
        .acquire()
        .await
        .expect("the semaphore is open")
        .forget();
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
        Self::waiting(DeliveryTimings::default())
    }

    /// A desk whose server waits for the session hosts it types into as `delivery` says.
    fn waiting(delivery: DeliveryTimings) -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let path = sockets.path().to_owned();
        let board = Harness::with_session_host_timings(
            |config| {
                config.control_sockets = Some(path);
                config.deploy_owners = ["example-org".to_owned()].into();
            },
            SessionHostTimings {
                delivery,
                ..SessionHostTimings::default()
            },
        );
        Self { board, sockets }
    }

    /// A desk whose server looks for input that is due as often as a test can wait for.
    fn sweeping() -> Self {
        let Self { board, sockets } = Self::new();
        Self {
            board: board.sweeping_every(SWEEP),
            sockets,
        }
    }

    fn host(&self, name: &str, manner: Manner) -> Host {
        self.host_that(name, manner, true)
    }

    fn host_that(&self, name: &str, manner: Manner, takes_deliveries: bool) -> Host {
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
            program_pid: PROGRAM_PID,
            session_host_pids: vec![48210, 1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries,
            resumed_start: None,
        };
        let task = tokio::spawn({
            let heard = Arc::clone(&heard);
            let closing = Arc::clone(&closing);
            async move {
                while let Ok((stream, _)) = listener.accept().await {
                    heard.connected.fetch_add(1, Ordering::SeqCst);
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

    /// Marks the session as running for as long as the file is kept.
    fn live(&self, sid: &str) -> File {
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    async fn hand_back(&self, sid: &str, item: &str, input: &Value) {
        let path = format!("/api/sessions/{sid}/items/{item}/user");
        let reply = self.board.post(&path, input).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    }

    /// What the stored delivery of the item says of typed delivery, null when nothing.
    fn recorded(&self, sid: &str, item: &str) -> Value {
        self.board.read_board(sid)["deliveries"][item]["typed"].clone()
    }

    async fn until_recorded(&self, sid: &str, item: &str, typed: &str) {
        until(&format!("recorded {sid}/{item} as {typed}"), || {
            self.recorded(sid, item) == typed
        })
        .await;
    }

    /// The board holds what became of an input before the events tell it.
    async fn until_told(&self, count: usize) {
        until(&format!("told {count} events"), || {
            self.told().len() >= count
        })
        .await;
    }

    /// The events of typed delivery so far, as event and item.
    fn told(&self) -> Vec<(String, String)> {
        let text = |value: &Value| value.as_str().expect("a text").to_owned();
        self.board
            .events()
            .iter()
            .filter(|event| event["event"] == "typed_sent" || event["event"] == "typed_failed")
            .map(|event| (text(&event["event"]), text(&event["item"])))
            .collect()
    }

    /// Opens the terminal of the session as the board's page does.
    async fn page(&self, served: &Served, sid: &str) -> Page {
        let address = served.address();
        let mut request = format!("ws://{address}/api/sessions/{sid}/terminal")
            .into_client_request()
            .expect("an upgrade request");
        let own = format!("127.0.0.1:{PORT}");
        let origin = format!("http://{own}");
        let headers = request.headers_mut();
        headers.insert(HOST, own.parse().expect("a host header"));
        headers.insert(ORIGIN, origin.parse().expect("an origin header"));
        let stream = TcpStream::connect(address).await.expect("connected");
        let (socket, _) = client_async(request, stream).await.expect("a terminal");
        Page(socket)
    }
}

struct Page(WebSocketStream<TcpStream>);

impl Page {
    async fn frame(&mut self, kind: &str) {
        let frame = json!({"type": kind}).to_string();
        self.0
            .send(PageMessage::text(frame))
            .await
            .expect("a frame is sent");
    }

    async fn input(&mut self, text: &str) {
        self.0
            .send(PageMessage::binary(text.as_bytes().to_vec()))
            .await
            .expect("input is sent");
    }
}

fn board_with(items: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 10,
        "session": {"title": "Work"},
        "items": items,
        "deliveries": {},
    })
}

/// A board linked to session host `name`, which takes deliveries.
fn linked(name: &str, items: &Value) -> Value {
    let mut board = linked_without_the_flag(name, items);
    board["link"]["takesDeliveries"] = json!(true);
    board
}

/// A board linked to session host `name`, which had not said that it takes deliveries.
fn linked_without_the_flag(name: &str, items: &Value) -> Value {
    let mut board = board_with(items);
    board["link"] =
        json!({"name": name, "programPid": PROGRAM_PID, "location": "host", "cwd": "/work"});
    board
}

fn decision(title: &str) -> Value {
    json!({"kind": "decision", "status": "open", "title": title})
}

fn action(title: &str) -> Value {
    json!({"kind": "action", "status": "open", "title": title})
}

fn answered(title: &str, seq: u32) -> Value {
    let mut item = decision(title);
    item["user"] = json!({"answer": "A", "at": HANDED_BACK_AT, "seq": seq});
    item
}

/// The message of the answer `answer` to the item `item` titled `title`, without its mark.
fn answer_text(item: &str, title: &str, answer: &str) -> String {
    format!("Board: my answer to \"{title}\" (item {item}): {answer} ")
}

/// The messages typed, without their marks.
fn without_marks(typed: &[String]) -> Vec<String> {
    typed
        .iter()
        .map(|text| {
            let mark = text.find("[[board:").expect("a mark");
            text[..mark].to_owned()
        })
        .collect()
}

async fn until_typed_texts(host: &Host, expected: &[String]) {
    until(&format!("typed {expected:?}"), || {
        host.typed().len() >= expected.len()
    })
    .await;
    assert_eq!(without_marks(&host.typed()), expected);
}

#[tokio::test]
async fn an_answer_and_a_ticked_action_are_typed_with_their_marks_and_recorded() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let items = json!({"pick": decision("Which?"), "todo": action("Log in")});
    desk.board
        .write_board("s1234567-rest", &linked("work", &items));
    let _live = desk.live("s1234567-rest");

    desk.hand_back("s1234567-rest", "pick", &json!({"answer": "A"}))
        .await;
    host.until_typed(&["Board: my answer to \"Which?\" (item pick): A [[board:s1234567-11]]"])
        .await;
    desk.hand_back("s1234567-rest", "todo", &json!({"done": true}))
        .await;
    until("typed both", || host.typed().len() == 2).await;

    assert_eq!(
        host.typed()[1],
        "Board: I have done \"Log in\" (item todo). [[board:s1234567-12]]"
    );
    assert_eq!(host.joined(), 0);
    assert_eq!(desk.recorded("s1234567-rest", "pick"), "sent");
    assert_eq!(desk.recorded("s1234567-rest", "todo"), "sent");
    assert_eq!(
        desk.told(),
        [
            ("typed_sent".to_owned(), "pick".to_owned()),
            ("typed_sent".to_owned(), "todo".to_owned()),
        ]
    );
}

#[tokio::test]
async fn what_an_agent_marks_as_done_is_typed_as_well() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    desk.board
        .write_board("s", &linked("work", &json!({"todo": action("Log in")})));
    let _live = desk.live("s");

    let reply = desk
        .board
        .post(
            "/api/sessions/s/items/todo/done",
            &json!({"note": "as told"}),
        )
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    until_typed_texts(
        &host,
        &["Board: an agent marked \"Log in\" (item todo) as done: as told ".to_owned()],
    )
    .await;
}

#[tokio::test]
async fn only_a_session_whose_link_takes_deliveries_is_typed_into() {
    let items = json!({"pick": decision("Which?")});
    for (way, board, live, typed) in [
        (
            "linked with the flag",
            linked("work", &items),
            true,
            json!("sent"),
        ),
        (
            "linked without the flag",
            linked_without_the_flag("work", &items),
            true,
            json!(null),
        ),
        ("not linked", board_with(&items), true, json!(null)),
        ("ended", linked("work", &items), false, json!("failed")),
        (
            "without its session host",
            linked("gone", &items),
            true,
            json!("failed"),
        ),
    ] {
        let desk = Desk::new();
        let host = desk.host("work", Manner::Takes);
        desk.board.write_board("s", &board);
        let _live = live.then(|| desk.live("s"));

        desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
        tokio::time::sleep(QUIET).await;

        assert_eq!(desk.recorded("s", "pick"), typed, "{way}");
        assert_eq!(host.typed().len(), usize::from(typed == "sent"), "{way}");
    }
}

#[tokio::test]
async fn the_state_of_the_session_does_not_matter() {
    let desk = Desk::new();
    let states = [
        None,
        Some(("working", "prompt")),
        Some(("working", "report")),
        Some(("working", "background")),
        Some(("working", "call")),
        Some(("blocked", "question")),
        Some(("blocked", "plan")),
        Some(("blocked", "permission")),
        Some(("your_turn", "finished")),
        Some(("your_turn", "error")),
        Some(("your_turn", "interrupted")),
        Some(("your_turn", "started")),
    ];
    for (number, state) in states.into_iter().enumerate() {
        let sid = format!("s{number}");
        let name = format!("work{number}");
        let host = desk.host(&name, Manner::Takes);
        let mut board = linked(&name, &json!({"pick": decision("Which?")}));
        if let Some((state, reason)) = state {
            board["session"]["derivedState"] =
                json!({"state": state, "reason": reason, "since": "2025-12-15T10:00:00.000Z"});
        }
        desk.board.write_board(&sid, &board);
        let _live = desk.live(&sid);
        let shown = desk.board.get(&format!("/api/sessions/{sid}")).await.json();
        assert_eq!(
            shown["derivedState"]["reason"].as_str(),
            state.map(|(_, reason)| reason)
        );

        desk.hand_back(&sid, "pick", &json!({"answer": "A"})).await;

        until_typed_texts(&host, &[answer_text("pick", "Which?", "A")]).await;
        assert_eq!(host.joined(), 0, "{state:?}");
    }
}

#[tokio::test]
async fn a_dialog_or_an_ended_turn_neither_starts_a_delivery_nor_holds_one_up() {
    let question = json!({"event": "PreToolUse", "tool": "AskUserQuestion", "callId": "c1"});
    let mut answered_question = question.clone();
    answered_question["event"] = json!("PostToolUse");
    let cases = [
        ("mirroredItems", vec![question.clone()]),
        (
            "mirroredItems",
            vec![json!({"event": "PreToolUse", "tool": "ExitPlanMode", "callId": "c1"})],
        ),
        (
            "mirroredItems",
            vec![json!({"event": "PermissionRequest", "tool": "Bash"})],
        ),
        (
            "mirroredItems",
            vec![json!({"event": "PermissionRequest", "tool": "Bash", "agentId": "a1"})],
        ),
        ("mirroredItems", vec![question, answered_question]),
        (
            "excerpt",
            vec![json!({"event": "Stop", "excerpt": "Done."})],
        ),
    ];
    for (shown_as, events) in cases {
        let desk = Desk::new();
        let host = desk.host("work", Manner::Takes);
        desk.board
            .write_board("s", &linked("work", &json!({"pick": decision("Which?")})));
        let _live = desk.live("s");
        let start = jiff::Timestamp::now();
        for (number, mut event) in (0..).zip(events) {
            event["name"] = json!("work");
            let at = start + jiff::SignedDuration::from_millis(number);
            event["at"] = json!(board_core::time::format_millis(at));
            let reply = desk.board.post("/api/sessions/s/events", &event).await;
            assert_eq!(reply.json()["result"], "taken", "{event}");
        }
        let session = desk.board.get("/api/board").await.json()["sessions"][0].clone();
        assert!(session.get(shown_as).is_some(), "{session}");

        tokio::time::sleep(QUIET).await;
        assert_eq!(host.typed(), Vec::<String>::new(), "{session}");
        assert_eq!(desk.told(), []);

        desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
        until_typed_texts(&host, &[answer_text("pick", "Which?", "A")]).await;
    }
}

#[tokio::test]
async fn several_inputs_are_typed_one_after_the_other_in_the_order_they_were_given() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::ClosesWhenTold);
    let items = json!({
        "a": decision("Third"),
        "b": answered("Second", 7),
        "c": answered("First", 4),
    });
    desk.board.write_board("s", &linked("work", &items));
    let _live = desk.live("s");
    drop(desk.board.app.spawn_background());

    let mut expected = Vec::new();
    for (item, title) in [("c", "First"), ("b", "Second"), ("a", "Third")] {
        expected.push(answer_text(item, title, "A"));
        until_typed_texts(&host, &expected).await;
        if title == "First" {
            desk.hand_back("s", "a", &json!({"answer": "A"})).await;
        }
        tokio::time::sleep(QUIET).await;
        assert_eq!(host.typed().len(), expected.len(), "{title} is not in yet");
        host.close_one();
    }
}

#[tokio::test]
async fn a_session_that_does_not_answer_holds_up_no_other() {
    let desk = Desk::new();
    let hanging = desk.host("hanging", Manner::Hangs);
    let host = desk.host("work", Manner::Takes);
    let items = json!({"pick": decision("Which?")});
    desk.board.write_board("h", &linked("hanging", &items));
    desk.board.write_board("s", &linked("work", &items));
    let _live = [desk.live("h"), desk.live("s")];

    let started = Instant::now();
    desk.hand_back("h", "pick", &json!({"answer": "A"})).await;
    desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
    until_typed_texts(&host, &[answer_text("pick", "Which?", "A")]).await;

    assert!(started.elapsed() < UNHINDERED, "{:?}", started.elapsed());
    assert_eq!(desk.recorded("h", "pick"), json!(null));
    hanging.close_one();
    desk.until_recorded("h", "pick", "failed").await;
}

#[tokio::test]
async fn an_input_replaced_or_taken_back_before_its_turn_is_not_typed() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::ClosesWhenTold);
    let items = json!({
        "first": decision("First"),
        "pick": decision("Which?"),
        "todo": action("Log in"),
    });
    desk.board.write_board("s", &linked("work", &items));
    let _live = desk.live("s");
    desk.hand_back("s", "first", &json!({"answer": "A"})).await;
    let first = answer_text("first", "First", "A");
    until_typed_texts(&host, std::slice::from_ref(&first)).await;

    desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
    desk.hand_back("s", "todo", &json!({"done": true})).await;
    desk.hand_back("s", "pick", &json!({"answer": "B"})).await;
    desk.hand_back("s", "todo", &json!({"done": false})).await;
    host.close_one();
    host.close_one();

    until_typed_texts(&host, &[first, answer_text("pick", "Which?", "B")]).await;
    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed().len(), 2);
    assert_eq!(desk.recorded("s", "todo"), json!(null));
}

#[tokio::test]
async fn an_input_that_cannot_be_typed_is_recorded_as_failed_and_not_tried_again() {
    for manner in [
        Manner::Hangs,
        Manner::SpeaksAnotherVersion,
        Manner::HangsUp,
        Manner::ClosesEarly,
    ] {
        let desk = if manner == Manner::Hangs {
            Desk::waiting(DeliveryTimings {
                handshake: HANDSHAKE,
                ..DeliveryTimings::default()
            })
        } else {
            Desk::new()
        };
        let host = desk.host("work", manner);
        let items = json!({"pick": decision("Which?"), "todo": action("Log in")});
        desk.board.write_board("s", &linked("work", &items));
        let _live = desk.live("s");

        desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
        desk.until_recorded("s", "pick", "failed").await;
        desk.hand_back("s", "todo", &json!({"done": true})).await;
        desk.until_recorded("s", "todo", "failed").await;

        assert_eq!(host.typed(), Vec::<String>::new(), "{manner:?}");
        let expected: Vec<_> = ["pick", "todo"]
            .into_iter()
            .flat_map(|item| ["typed_sent", "typed_failed"].map(|event| (event, item)))
            .map(|(event, item)| (event.to_owned(), item.to_owned()))
            .collect();
        desk.until_told(expected.len()).await;
        assert_eq!(desk.told(), expected, "{manner:?}");
    }
}

#[tokio::test]
async fn a_started_server_types_what_is_due_and_nothing_that_was_sent() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let items = json!({"sent": answered("Sent", 4), "due": answered("Due", 7)});
    let mut board = linked("work", &items);
    board["deliveries"]["sent"] = typed_long_ago(4, "sent");
    desk.board.write_board("s", &board);
    let _live = desk.live("s");
    let mut archived = linked("work", &items);
    archived["session"]["archived"] = json!(true);
    desk.board.write_board("archived", &archived);

    drop(desk.board.app.spawn_background());
    until_typed_texts(&host, &[answer_text("due", "Due", "A")]).await;
    tokio::time::sleep(QUIET).await;

    assert_eq!(host.typed().len(), 1);
    assert_eq!(desk.recorded("archived", "due"), json!(null));
}

#[tokio::test]
async fn a_started_server_does_not_type_a_delivery_that_is_being_sent_again() {
    const RECENT_ENOUGH_TO_BE_SENDING: f64 = 4e9;
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let items = json!({"sent": answered("Sent", 4), "due": answered("Due", 7)});
    let mut board = linked("work", &items);
    board["deliveries"]["sent"] =
        json!({"ref": 4, "typed": "sent", "typedAt": RECENT_ENOUGH_TO_BE_SENDING});
    desk.board.write_board("s", &board);
    let _live = desk.live("s");

    drop(desk.board.app.spawn_background());
    until_typed_texts(&host, &[answer_text("due", "Due", "A")]).await;
    tokio::time::sleep(QUIET).await;

    assert_eq!(host.typed().len(), 1);
    assert_eq!(desk.shown("s", "sent").await["typed"], "sending");
    assert_eq!(
        desk.board.read_board("s")["deliveries"]["sent"],
        board["deliveries"]["sent"]
    );
}

#[tokio::test]
async fn an_answer_given_before_the_session_host_takes_deliveries_is_typed_once_it_does() {
    let desk = Desk::sweeping();
    let refuses = desk.host_that("before", Manner::Takes, false);
    let items = json!({"pick": decision("Which?")});
    desk.board
        .write_board("s", &linked_without_the_flag("before", &items));
    let _live = desk.live("s");
    drop(desk.board.app.spawn_background());
    desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
    tokio::time::sleep(QUIET).await;
    assert_eq!(desk.recorded("s", "pick"), json!(null));

    let host = desk.host("after", Manner::Takes);
    let mut board = desk.board.read_board("s");
    board["link"] = linked("after", &json!({}))["link"].clone();
    desk.board.write_board("s", &board);

    until_typed_texts(&host, &[answer_text("pick", "Which?", "A")]).await;
    assert_eq!(refuses.typed(), Vec::<String>::new());
}

#[tokio::test]
async fn a_sweep_leaves_an_archived_board_alone() {
    let desk = Desk::sweeping();
    let host = desk.host("work", Manner::Takes);
    let mut board = linked("work", &json!({"pick": answered("Which?", 4)}));
    board["session"]["archived"] = json!(true);
    desk.board.write_board("s", &board);
    let _live = desk.live("s");
    drop(desk.board.app.spawn_background());

    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed(), Vec::<String>::new());
    assert_eq!(desk.recorded("s", "pick"), json!(null));

    board["session"]["archived"] = json!(false);
    desk.board.write_board("s", &board);
    until_typed_texts(&host, &[answer_text("pick", "Which?", "A")]).await;
}

#[tokio::test]
async fn a_board_that_cannot_be_checked_is_logged_once_and_stops_no_other() {
    capture_logs();
    let desk = Desk::sweeping();
    let host = desk.host("work", Manner::Takes);
    desk.board.write_board_text("a-unreadable", "{");
    let odd = json!({"pick": {"kind": "decision", "status": "open", "user": "A"}});
    desk.board.write_board("b-unchecked", &linked("odd", &odd));
    drop(desk.board.app.spawn_background());
    tokio::time::sleep(QUIET).await;

    let good = linked("work", &json!({"pick": answered("Which?", 4)}));
    desk.board.write_board("c-good", &good);
    let _live = desk.live("c-good");

    until_typed_texts(&host, &[answer_text("pick", "Which?", "A")]).await;
    let log = logged();
    let marker = "cannot check the board of session b-unchecked for input to type:\n";
    assert_eq!(log.matches(marker).count(), 1, "{log}");
}

#[tokio::test]
async fn nothing_is_typed_twice_when_the_sweep_and_requests_meet() {
    let desk = Desk::new();
    let desk = Desk {
        board: desk.board.sweeping_every(Duration::from_millis(1)),
        sockets: desk.sockets,
    };
    let host = desk.host("work", Manner::Takes);
    let ids: Vec<String> = (0..12).map(|number| format!("pick{number}")).collect();
    let items: Value = ids
        .iter()
        .map(|id| (id.clone(), decision(id)))
        .collect::<serde_json::Map<_, _>>()
        .into();
    desk.board.write_board("s", &linked("work", &items));
    let _live = desk.live("s");
    drop(desk.board.app.spawn_background());

    for id in &ids {
        desk.hand_back("s", id, &json!({"answer": "A"})).await;
        tokio::time::sleep(Duration::from_millis(3)).await;
    }
    let expected: Vec<String> = ids.iter().map(|id| answer_text(id, id, "A")).collect();
    until_typed_texts(&host, &expected).await;
    tokio::time::sleep(QUIET).await;

    assert_eq!(host.typed().len(), ids.len());
}

/// The row of a request that waits, as the server stores it under [`ROW`].
fn requested_row(reference: u32) -> Value {
    json!({
        "kind": "deploy", "repo": "shop", "number": 42, "title": "shop#42", "url": PULL,
        "runs": [], "order": 1, "status": "open", "deployState": "requested",
        "requestSeq": reference, "seq": reference,
    })
}

#[tokio::test]
async fn a_deploy_request_is_typed_once_and_its_mark_confirms_it() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let items = json!({ROW: requested_row(2), "due": answered("Due", 7)});
    desk.board.write_board("s", &linked("work", &items));
    let _live = desk.live("s");

    drop(desk.board.app.spawn_background());
    host.until_typed(&[
        "Board: deploy requested: https://github.com/example-org/shop/pull/42 \
         (deployment deploy-shop-42) [[board:s-2]]",
        "Board: my answer to \"Due\" (item due): A [[board:s-7]]",
    ])
    .await;
    assert_eq!(desk.recorded("s", REQUEST), "sent");
    assert_eq!(desk.shown("s", ROW).await["typed"], "sending");

    desk.prompt("s", "work", &["[[board:s-2]]"]).await;
    tokio::time::sleep(QUIET).await;

    let shown = desk.shown("s", ROW).await;
    assert_eq!(shown["typed"], "delivered");
    assert_eq!(shown.get("pending"), None);
    assert_eq!(shown["status"], "open");
    assert_eq!(shown["deployState"], "requested");
    assert_eq!(host.typed().len(), 2);
}

#[tokio::test]
async fn a_stopping_server_ends_the_delivery_under_way_and_starts_no_other() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::ClosesWhenTold);
    let items = json!({
        "first": answered("First", 4),
        "second": answered("Second", 7),
        "third": decision("Third"),
    });
    desk.board.write_board("s", &linked("work", &items));
    let _live = desk.live("s");
    drop(desk.board.app.spawn_background());
    until_typed_texts(&host, &[answer_text("first", "First", "A")]).await;

    desk.board.app.shutdown().cancel();
    let closed = desk.board.app.connections_closed();
    tokio::pin!(closed);
    tokio::time::timeout(QUIET, &mut closed)
        .await
        .expect_err("the server waits for the delivery under way");
    host.close_one();
    tokio::time::timeout(UNHINDERED, closed)
        .await
        .expect("nothing is left to wait for");
    desk.hand_back("s", "third", &json!({"answer": "A"})).await;
    tokio::time::sleep(QUIET).await;

    assert_eq!(host.typed().len(), 1);
    assert_eq!(desk.recorded("s", "first"), "sent");
    assert_eq!(desk.recorded("s", "second"), json!(null));
    assert_eq!(desk.recorded("s", "third"), json!(null));
}

#[tokio::test]
async fn a_delivery_waits_for_the_page_that_holds_the_prompt() {
    let desk = Desk::new();
    let served = desk.board.serve().await;
    let host = desk.host("work", Manner::Takes);
    desk.board
        .write_board("s", &linked("work", &json!({"pick": decision("Which?")})));
    let _live = desk.live("s");
    let mut page = desk.page(&served, "s").await;
    page.frame("holdPrompt").await;
    page.input("one ").await;
    host.until_typed(&["one "]).await;

    desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed(), ["one "]);
    assert_eq!(desk.recorded("s", "pick"), json!(null));
    desk.hand_back("s", "pick", &json!({"answer": "B"})).await;
    page.input("two").await;
    host.until_typed(&["one ", "two"]).await;
    page.frame("releasePrompt").await;

    until("typed after the release", || host.typed().len() == 3).await;
    assert!(host.typed()[2].starts_with(&answer_text("pick", "Which?", "B")));
    assert_eq!(host.joined(), 1, "only the page joins");
}

#[tokio::test]
async fn a_page_that_asks_for_the_prompt_waits_for_the_delivery_under_way() {
    let desk = Desk::new();
    let served = desk.board.serve().await;
    let host = desk.host("work", Manner::ClosesWhenTold);
    desk.board
        .write_board("s", &linked("work", &json!({"pick": decision("Which?")})));
    let _live = desk.live("s");
    let mut page = desk.page(&served, "s").await;
    desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
    until_typed_texts(&host, &[answer_text("pick", "Which?", "A")]).await;

    page.frame("holdPrompt").await;
    page.input("one ").await;
    page.input("two").await;
    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed().len(), 1, "the page's input waits");
    host.close_one();

    until("typed the page's input", || host.typed().len() == 3).await;
    assert_eq!(host.typed()[1..], ["one ", "two"]);
}

#[tokio::test]
async fn a_delivery_that_waits_for_the_prompt_is_not_recorded_when_the_server_stops() {
    let desk = Desk::new();
    let served = desk.board.serve().await;
    let host = desk.host("work", Manner::Takes);
    desk.board
        .write_board("s", &linked("work", &json!({"pick": decision("Which?")})));
    let _live = desk.live("s");
    let mut page = desk.page(&served, "s").await;
    page.frame("holdPrompt").await;
    page.input("draft").await;
    host.until_typed(&["draft"]).await;
    desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
    tokio::time::sleep(QUIET).await;

    desk.board.app.shutdown().cancel();
    tokio::time::timeout(UNHINDERED, desk.board.app.connections_closed())
        .await
        .expect("the waiting delivery ends");

    assert_eq!(host.typed(), ["draft"]);
    assert_eq!(desk.recorded("s", "pick"), json!(null));
    assert_eq!(desk.told(), []);
}

const SUBMITTED_AT: &str = "2025-12-15T11:00:00.000Z";

impl Desk {
    /// The session reports a submitted prompt that held `marks`, from session host `name`.
    async fn prompt(&self, sid: &str, name: &str, marks: &[&str]) -> Value {
        let mut event = json!({"name": name, "event": "UserPromptSubmit", "at": SUBMITTED_AT});
        if !marks.is_empty() {
            event["marks"] = json!(marks);
        }
        let reply = self
            .board
            .post(&format!("/api/sessions/{sid}/events"), &event)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        reply.json()["result"].clone()
    }

    async fn call(&self, sid: &str, item: &str, body: &Value) -> Reply {
        let path = format!("/api/sessions/{sid}/items/{item}/user");
        self.board.post(&path, body).await
    }

    async fn shown(&self, sid: &str, item: &str) -> Value {
        let session = self.board.get(&format!("/api/sessions/{sid}")).await.json();
        session["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|shown| shown["id"] == item)
            .expect("the item is shown")
            .clone()
    }
}

/// The delivery of an answer with the number `reference` that was typed long ago.
fn typed_long_ago(reference: u32, typed: &str) -> Value {
    json!({"ref": reference, "confirmed": false, "typed": typed, "typedAt": 1.0})
}

/// A linked board whose answered decision `pick` was typed long ago.
fn board_with_typed_answer(typed: &str) -> Value {
    let mut board = linked("work", &json!({"pick": answered("Which?", 4)}));
    board["deliveries"]["pick"] = typed_long_ago(4, typed);
    board
}

#[tokio::test]
async fn a_reported_mark_confirms_its_input_and_closes_the_item() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let items = json!({"pick": decision("Which?"), "todo": action("Log in")});
    desk.board.write_board("s", &linked("work", &items));
    let _live = desk.live("s");
    desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
    desk.hand_back("s", "todo", &json!({"done": true})).await;
    until("typed both", || host.typed().len() == 2).await;
    let marks = ["[[board:s-11]]", "[[board:s-12]]", "[[board:s-11]]"];

    assert_eq!(desk.prompt("s", "work", &marks).await, "taken");

    let board = desk.board.read_board("s");
    assert_eq!(board["session"]["derivedState"]["state"], "working");
    for item in ["pick", "todo"] {
        let shown = desk.shown("s", item).await;
        assert_eq!(shown["status"], "done", "{item}");
        assert_eq!(shown["typed"], "delivered", "{item}");
        assert!(shown["resolvedAt"].is_string(), "{item}");
        assert_eq!(board["deliveries"][item]["confirmed"], true, "{item}");
    }
    assert_eq!(desk.prompt("s", "work", &marks).await, "taken");
    assert_eq!(desk.board.read_board("s")["items"], board["items"]);

    let events = desk.board.events();
    let named = |name: &str| events.iter().filter(|event| event["event"] == name).count();
    assert_eq!(named("confirmed"), 2);
    assert_eq!(named("session_event"), 2);
    assert!(events.iter().all(|event| event.get("marks").is_none()));
}

#[tokio::test]
async fn a_reply_to_a_report_is_typed_and_its_mark_closes_the_report() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let report = json!({
        "kind": "report", "status": "open", "title": "Tests are green", "body": "All of them.",
    });
    desk.board
        .write_board("s", &linked("work", &json!({"tests": report})));
    let _live = desk.live("s");

    desk.hand_back("s", "tests", &json!({"answer": "Now ship it"}))
        .await;
    let text = "Board: my reply to \"Tests are green\" (item tests): Now ship it [[board:s-11]]";
    host.until_typed(&[text]).await;
    desk.until_recorded("s", "tests", "sent").await;
    assert_eq!(desk.shown("s", "tests").await["status"], "open");

    assert_eq!(desk.prompt("s", "work", &["[[board:s-11]]"]).await, "taken");

    let shown = desk.shown("s", "tests").await;
    assert_eq!(shown["status"], "done");
    assert_eq!(shown["typed"], "delivered");
    assert_eq!(shown["user"]["answer"], "Now ship it");
    assert!(shown["resolvedAt"].is_string());
    let events = desk.board.events();
    assert!(events.iter().any(|event| event["event"] == "confirmed"));
    assert!(!json!(events).to_string().contains("All of them."));
}

#[tokio::test]
async fn acknowledging_a_report_types_nothing() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let report = json!({"kind": "report", "status": "open", "title": "Done", "body": "Text"});
    desk.board
        .write_board("s", &linked("work", &json!({"r": report})));
    let _live = desk.live("s");

    let reply = desk.call("s", "r", &json!({"close": true})).await;
    tokio::time::sleep(QUIET).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["status"], "done");
    assert_eq!(host.typed(), Vec::<String>::new());
}

#[tokio::test]
async fn an_action_reopened_after_its_mark_shows_no_tick_and_one_tick_is_typed_anew() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let items = json!({"todo": action("Log in")});
    desk.board.write_board("s", &linked("work", &items));
    let _live = desk.live("s");
    desk.hand_back("s", "todo", &json!({"done": true})).await;
    host.until_typed(&["Board: I have done \"Log in\" (item todo). [[board:s-11]]"])
        .await;
    desk.prompt("s", "work", &["[[board:s-11]]"]).await;
    assert_eq!(desk.shown("s", "todo").await["typed"], "delivered");

    let change = json!({"status": "open", "note": "not logged in yet"});
    let reply = desk
        .board
        .patch("/api/sessions/s/items/todo", &change)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());

    let shown = desk.shown("s", "todo").await;
    assert_eq!(shown["status"], "open");
    assert_eq!(shown["note"], "not logged in yet");
    for gone in ["user", "typed", "pending", "resolvedAt"] {
        assert!(shown.get(gone).is_none(), "{gone}");
    }

    desk.hand_back("s", "todo", &json!({"done": true})).await;
    until("typed again", || host.typed().len() == 2).await;
    let seq = desk.shown("s", "todo").await["user"]["seq"].clone();
    let mark = format!("[[board:s-{seq}]]");
    assert!(host.typed()[1].ends_with(&mark));
    desk.prompt("s", "work", &[&mark]).await;
    let shown = desk.shown("s", "todo").await;
    assert_eq!(shown["status"], "done");
    assert_eq!(shown["typed"], "delivered");
}

#[tokio::test]
async fn an_action_reopened_before_its_mark_shows_no_tick_and_the_late_mark_changes_nothing() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let items = json!({"todo": action("Log in")});
    desk.board.write_board("s", &linked("work", &items));
    let _live = desk.live("s");
    desk.hand_back("s", "todo", &json!({"done": true})).await;
    host.until_typed(&["Board: I have done \"Log in\" (item todo). [[board:s-11]]"])
        .await;
    desk.until_recorded("s", "todo", "sent").await;

    let change = json!({"status": "open", "note": "not logged in yet"});
    let reply = desk
        .board
        .patch("/api/sessions/s/items/todo", &change)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert!(desk.shown("s", "todo").await.get("user").is_none());

    desk.hand_back("s", "todo", &json!({"done": true})).await;
    until("typed again", || host.typed().len() == 2).await;
    desk.until_recorded("s", "todo", "sent").await;
    let ticked = desk.shown("s", "todo").await;
    desk.prompt("s", "work", &["[[board:s-11]]"]).await;
    assert_eq!(desk.shown("s", "todo").await, ticked);

    let mark = format!("[[board:s-{}]]", ticked["user"]["seq"]);
    assert!(host.typed()[1].ends_with(&mark));
    desk.prompt("s", "work", &[&mark]).await;
    assert_eq!(desk.shown("s", "todo").await["status"], "done");
    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed().len(), 2);
}

#[tokio::test]
async fn a_late_mark_confirms_an_input_that_stood_as_unconfirmed_or_failed() {
    for (typed, stood) in [("sent", "unconfirmed"), ("failed", "failed")] {
        let desk = Desk::new();
        desk.board.write_board("s", &board_with_typed_answer(typed));
        assert_eq!(desk.shown("s", "pick").await["typed"], stood);

        desk.prompt("s", "work", &["[[board:s-4]]"]).await;

        let shown = desk.shown("s", "pick").await;
        assert_eq!(shown["status"], "done", "{typed}");
        assert_eq!(shown["typed"], "delivered", "{typed}");
    }
}

#[tokio::test]
async fn a_prompt_without_the_mark_of_an_input_of_its_session_changes_no_item() {
    for (way, name, marks, result) in [
        ("unknown input", "work", &["[[board:s-9]]"][..], "taken"),
        ("another session", "work", &["[[board:t-4]]"][..], "taken"),
        (
            "another session host",
            "other",
            &["[[board:s-4]]"][..],
            "dropped",
        ),
        ("no mark", "work", &[][..], "taken"),
    ] {
        let desk = Desk::new();
        desk.board
            .write_board("s", &board_with_typed_answer("sent"));
        let before = desk.board.read_board("s");

        assert_eq!(desk.prompt("s", name, marks).await, result, "{way}");

        let after = desk.board.read_board("s");
        assert_eq!(after["items"], before["items"], "{way}");
        assert_eq!(after["deliveries"], before["deliveries"], "{way}");
    }
}

#[tokio::test]
async fn closing_a_decision_gives_no_answer_to_a_session_of_either_kind() {
    for takes_deliveries in [true, false] {
        let desk = Desk::new();
        let host = desk.host("work", Manner::Takes);
        let items = json!({"pick": decision("Which?")});
        let board = if takes_deliveries {
            linked("work", &items)
        } else {
            linked_without_the_flag("work", &items)
        };
        desk.board.write_board("s", &board);
        let _live = desk.live("s");

        let reply = desk.call("s", "pick", &json!({"close": true})).await;
        tokio::time::sleep(QUIET).await;

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let closed = reply.json();
        assert_eq!(closed["status"], "done");
        assert_eq!(closed["note"], "closed by the user");
        assert!(closed["resolvedAt"].is_string());
        assert_eq!(closed.get("user"), None);
        assert_eq!(host.typed(), Vec::<String>::new());
    }
}

#[tokio::test]
async fn an_answered_decision_that_was_not_confirmed_can_be_closed() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    desk.board
        .write_board("s", &board_with_typed_answer("sent"));
    let _live = desk.live("s");

    let reply = desk.call("s", "pick", &json!({"close": true})).await;
    tokio::time::sleep(QUIET).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["status"], "done");
    assert_eq!(reply.json().get("typed"), None);
    assert_eq!(host.typed(), Vec::<String>::new());
}

#[tokio::test]
async fn a_call_that_is_refused_leaves_the_board_as_it_was() {
    let desk = Desk::new();
    let mut items = json!({
        "open": decision("Open"),
        "todo": action("Log in"),
        "closed": decision("Closed"),
        "sending": answered("Sending", 4),
        "delivered": answered("Delivered", 5),
        "waiting": answered("Waiting", 6),
    });
    items["closed"]["status"] = json!("done");
    let mut board = linked("work", &items);
    board["deliveries"]["sending"] = typed_long_ago(4, "sent");
    board["deliveries"]["sending"]["typedAt"] = json!(4e9);
    board["deliveries"]["delivered"] = typed_long_ago(5, "sent");
    board["deliveries"]["delivered"]["confirmed"] = json!(true);
    desk.board.write_board("s", &board);
    let before = desk.board.read_board("s");

    let bad = [
        json!({"close": false}),
        json!({"sendAgain": 1}),
        json!({"close": true, "done": true}),
        json!({"close": true, "answer": "A"}),
        json!({"close": true, "sendAgain": true}),
        json!({"sendAgain": true, "done": false}),
        json!({"sendAgain": true, "answer": "A"}),
    ];
    for body in bad {
        let reply = desk.call("s", "open", &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
    }
    for (call, item, status) in [
        ("close", "todo", StatusCode::CONFLICT),
        ("close", "closed", StatusCode::CONFLICT),
        ("close", "absent", StatusCode::NOT_FOUND),
        ("sendAgain", "open", StatusCode::CONFLICT),
        ("sendAgain", "closed", StatusCode::CONFLICT),
        ("sendAgain", "sending", StatusCode::CONFLICT),
        ("sendAgain", "delivered", StatusCode::CONFLICT),
        ("sendAgain", "waiting", StatusCode::CONFLICT),
        ("sendAgain", "absent", StatusCode::NOT_FOUND),
    ] {
        let reply = desk.call("s", item, &json!({call: true})).await;
        assert_eq!(reply.status, status, "{call} {item}: {}", reply.text());
    }

    assert_eq!(desk.board.read_board("s"), before);
}

#[tokio::test]
async fn a_failed_or_unconfirmed_message_is_typed_again_under_the_same_number() {
    for typed in ["failed", "sent"] {
        let desk = Desk::new();
        let host = desk.host("work", Manner::Takes);
        desk.board.write_board("s", &board_with_typed_answer(typed));
        let _live = desk.live("s");

        let reply = desk.call("s", "pick", &json!({"sendAgain": true})).await;

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        host.until_typed(&["Board: my answer to \"Which?\" (item pick): A [[board:s-4]]"])
            .await;
        assert_eq!(desk.recorded("s", "pick"), "sent", "{typed}");
        assert_eq!(desk.shown("s", "pick").await["typed"], "sending");
    }
}

#[tokio::test]
async fn an_input_sent_again_twice_at_once_is_typed_once() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    desk.board
        .write_board("s", &board_with_typed_answer("failed"));
    let _live = desk.live("s");
    let body = json!({"sendAgain": true});

    let (first, second) =
        tokio::join!(desk.call("s", "pick", &body), desk.call("s", "pick", &body));
    until("typed", || !host.typed().is_empty()).await;
    tokio::time::sleep(QUIET).await;

    let mut statuses = [first.status, second.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    assert_eq!(host.typed().len(), 1);
}

/// The board of a deploy hub linked to session host `name`, last written with the number `seq`.
fn hub(name: &str, seq: u32) -> Value {
    let mut board = linked(name, &json!({}));
    board["session"]["views"] = json!(["deployments"]);
    board["seq"] = json!(seq);
    board
}

fn request_text(sid: &str, reference: &Value) -> String {
    format!("Board: deploy requested: {PULL} (deployment {ROW}) [[board:{sid}-{reference}]]")
}

impl Desk {
    /// Requests the deployment of [`PULL`] as the userscript does. Returns the reply.
    async fn request(&self) -> Value {
        let reply = self
            .board
            .post("/api/deploy-requests", &json!({"url": PULL}))
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        reply.json()
    }

    async fn request_status(&self) -> Value {
        let path = format!("/api/deploy-requests?url={PULL}");
        self.board.get(&path).await.json()
    }
}

#[tokio::test]
async fn a_request_is_typed_once_into_a_declared_hub() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    desk.board.write_board("hub", &hub("work", 10));
    let _live = desk.live("hub");
    assert_eq!(desk.request_status().await["hubListening"], true);

    let placed = desk.request().await;

    assert_eq!(placed["session"], "hub");
    assert_eq!(placed["hubListening"], true);
    assert_eq!(placed["item"]["pending"], true);
    let reference = &placed["item"]["requestSeq"];
    host.until_typed(&[&request_text("hub", reference)]).await;
    assert_eq!(desk.request_status().await["item"]["typed"], "sending");

    let mark = format!("[[board:hub-{reference}]]");
    desk.prompt("hub", "work", &[&mark]).await;
    assert_eq!(desk.request().await["item"]["typed"], "delivered");

    let moved = desk
        .board
        .post(
            &format!("/api/sessions/hub/deployments/{ROW}/state"),
            &json!({"state": "deploying"}),
        )
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.text());
    assert_eq!(desk.request().await["item"]["deployState"], "deploying");
    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed().len(), 1);
}

#[tokio::test]
async fn of_two_hubs_the_one_written_last_is_given_the_request() {
    let desk = Desk::new();
    let older = desk.host("older", Manner::Takes);
    let newer = desk.host("newer", Manner::Takes);
    desk.board.write_board("older", &hub("older", 10));
    desk.board.write_board("newer", &hub("newer", 20));
    let _live = ["older", "newer"].map(|sid| desk.live(sid));

    let placed = desk.request().await;

    assert_eq!(placed["session"], "newer");
    let text = request_text("newer", &placed["item"]["requestSeq"]);
    newer.until_typed(&[&text]).await;
    assert_eq!(older.typed(), Vec::<String>::new());
}

#[tokio::test]
async fn an_unconfirmed_request_is_typed_again_when_the_user_asks() {
    for typed in ["failed", "sent"] {
        let desk = Desk::new();
        let host = desk.host("work", Manner::Takes);
        let mut board = hub("work", 10);
        board["items"][ROW] = requested_row(4);
        board["deliveries"][REQUEST] = typed_long_ago(4, typed);
        desk.board.write_board("hub", &board);
        let _live = desk.live("hub");
        desk.request().await;
        tokio::time::sleep(QUIET).await;
        assert_eq!(host.typed(), Vec::<String>::new(), "{typed}");

        let reply = desk.call("hub", ROW, &json!({"sendAgain": true})).await;

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        host.until_typed(&[&request_text("hub", &json!(4))]).await;
        assert_eq!(desk.recorded("hub", REQUEST), "sent", "{typed}");
    }
}

#[tokio::test]
async fn a_request_the_hub_ended_before_taking_goes_to_the_next_hub() {
    let desk = Desk::new();
    let ended = desk.host("ended", Manner::HangsUp);
    desk.board.write_board("ended", &hub("ended", 10));
    let live = desk.live("ended");
    assert_eq!(desk.request().await["session"], "ended");
    desk.until_recorded("ended", REQUEST, "failed").await;
    drop(live);

    let kept = desk.request().await;
    assert_eq!(kept["session"], "ended");
    assert_eq!(kept["hubListening"], false);

    let next = desk.host("next", Manner::Takes);
    desk.board.write_board("next", &hub("next", 5));
    let _live = desk.live("next");
    let placed = desk.request().await;

    assert_eq!(placed["session"], "next");
    let text = request_text("next", &placed["item"]["requestSeq"]);
    next.until_typed(&[&text]).await;
    assert_eq!(ended.typed(), Vec::<String>::new());
    assert_eq!(
        desk.board.read_board("ended")["items"][ROW]["status"],
        "dropped"
    );
}
