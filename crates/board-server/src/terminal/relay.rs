//! Relays one page's terminal WebSocket to one session host, as a browser viewer.
//!
//! Three parts run side by side: a task that reads from the session host and queues what the page
//! is to be shown, a task that writes that queue (and the keepalives) to the page, and the relay
//! itself, which reads what the page sends, passes it on to the session host and decides when to
//! join the session again or end.

use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{self, CloseFrame, WebSocket, close_code};
use board_session_host::Size;
use board_session_host::client::{self, ClientError, Connection};
use board_session_host::protocol::{self, Message, Role};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use jiff::Timestamp;
use serde_json::Value;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use super::frames::{PageFrame, ServerFrame};
use super::queue::{Outgoing, PAGE_QUEUE_BYTES, PageQueue, Pushed};
use crate::state::AppState;

/// How often the page is sent a WebSocket Ping and an `alive` frame.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(20);
/// How long the page may send nothing at all before its connection counts as dead.
const PAGE_SILENCE_LIMIT: Duration = Duration::from_secs(60);
/// How many times a session host whose connection was lost is looked for again.
const LOOKUP_ATTEMPTS: u32 = 3;
/// How long to wait between two looks for a lost session host.
const LOOKUP_INTERVAL: Duration = Duration::from_secs(1);
/// How long after a `key_input` event the next one is recorded at the earliest.
const KEY_INPUT_EVENT_INTERVAL: Duration = Duration::from_secs(60);
/// How long the closing frame may take to reach a page.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

/// The session a page's terminal shows.
#[derive(Debug, Clone)]
pub(crate) struct Target {
    /// The session's id, as the event log names it.
    pub session: String,
    /// The session host's name.
    pub name: SessionName,
    /// Where the session host is looked for again.
    pub directory: SocketDirectory,
}

/// Relays `socket` to the session host `host` was opened to, whose handshake is done, until
/// either ends or the server shuts down. Every connection and task it opens is closed and ended
/// by the time it returns.
pub(crate) async fn relay(
    app: Arc<AppState>,
    socket: WebSocket,
    target: Target,
    host: Connection,
    remote: Option<IpAddr>,
) {
    Relay::new(app, target, remote, Settings::default())
        .run(socket, host)
        .await;
}

/// The timings of a relay.
#[derive(Debug, Clone, Copy)]
struct Settings {
    keepalive_interval: Duration,
    page_silence_limit: Duration,
    lookup_attempts: u32,
    lookup_interval: Duration,
    key_input_event_interval: Duration,
    close_timeout: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keepalive_interval: KEEPALIVE_INTERVAL,
            page_silence_limit: PAGE_SILENCE_LIMIT,
            lookup_attempts: LOOKUP_ATTEMPTS,
            lookup_interval: LOOKUP_INTERVAL,
            key_input_event_interval: KEY_INPUT_EVENT_INTERVAL,
            close_timeout: CLOSE_TIMEOUT,
        }
    }
}

struct Relay {
    shutdown: CancellationToken,
    target: Arc<Target>,
    queue: PageQueue,
    events: TerminalEvents,
    settings: Settings,
}

impl Relay {
    fn new(app: Arc<AppState>, target: Target, remote: Option<IpAddr>, settings: Settings) -> Self {
        let target = Arc::new(target);
        Self {
            shutdown: app.shutdown.clone(),
            events: TerminalEvents::new(app, &target, remote, settings.key_input_event_interval),
            target,
            queue: PageQueue::new(PAGE_QUEUE_BYTES),
            settings,
        }
    }

    async fn run(mut self, socket: WebSocket, host: Connection) {
        let (sink, mut page) = socket.split();
        let mut writer = tokio::spawn(write_page(
            sink,
            self.queue.clone(),
            self.shutdown.clone(),
            self.settings,
        ));
        let mut host = Host::Joining(Box::pin(join_or_look_again(
            host,
            Arc::clone(&self.target),
            self.queue.clone(),
            self.settings,
        )));
        let silence = tokio::time::sleep(self.settings.page_silence_limit);
        tokio::pin!(silence);
        let mut writer_ended = false;

        loop {
            tokio::select! {
                biased;
                () = self.shutdown.cancelled() => break,
                _ = &mut writer => {
                    writer_ended = true;
                    break;
                }
                () = &mut silence => break,
                frame = page.next() => {
                    let Some(Ok(frame)) = frame else { break };
                    silence
                        .as_mut()
                        .reset(Instant::now() + self.settings.page_silence_limit);
                    if matches!(frame, ws::Message::Close(_)) {
                        break;
                    }
                    // What the page sends while the relay joins again is dropped: it was sent
                    // without the session's current screen in sight.
                    if let Host::Joined(joined) = &mut host
                        && let Some(request) = page_request(frame)
                    {
                        self.forward(request, joined).await;
                    }
                }
                change = host.changed() => match change {
                    Change::Joined => {}
                    Change::Departed(Departure::Exited(exit_code)) => {
                        self.end(Some(exit_code));
                        host = Host::Ended;
                    }
                    Change::Departed(Departure::Lost | Departure::Overflowed) => {
                        host = Host::Joining(Box::pin(look_again(
                            Arc::clone(&self.target),
                            self.queue.clone(),
                            self.settings,
                        )));
                    }
                    Change::NotFound => {
                        self.end(None);
                        host = Host::Ended;
                    }
                },
            }
        }

        host.close().await;
        if !writer_ended {
            // On shutdown the writer closes the WebSocket as going away by itself, within its
            // close timeout; otherwise the page is gone or does not answer.
            if !self.shutdown.is_cancelled() {
                writer.abort();
            }
            let _ = writer.await;
        }
        self.events.finish().await;
    }

    /// Passes what the page sent on to the session host.
    async fn forward(&mut self, request: PageRequest, joined: &mut Joined) {
        match request {
            PageRequest::Input(bytes) => {
                self.events.key_input(Instant::now());
                for chunk in bytes.chunks(protocol::MAX_PAYLOAD) {
                    joined.send(&Message::Input(chunk.to_vec())).await;
                }
            }
            PageRequest::Message(text) => {
                self.events.message(&text);
                joined.send(&Message::Message { text }).await;
            }
            PageRequest::Fit(size) => joined.send(&Message::TakeSize(size)).await,
        }
    }

    /// Tells the page the session ended, after everything already queued; the writer then closes
    /// the WebSocket normally.
    fn end(&self, exit_code: Option<u8>) {
        let ended = Outgoing::Frame(ServerFrame::Ended { exit_code });
        if self.queue.push(ended.clone()) == Pushed::Overflowed {
            // The overflow emptied the queue, so the frame fits now.
            self.queue.push(ended);
        }
        self.queue.close();
    }
}

/// The relay's connection to the session host.
enum Host {
    /// Joining, on the connection the relay started with or on a new one.
    Joining(Pin<Box<dyn Future<Output = Option<Joined>> + Send>>),
    Joined(Joined),
    /// The session ended, or its session host could not be found again.
    Ended,
}

/// What became of the connection to the session host.
enum Change {
    Joined,
    Departed(Departure),
    /// The session host could not be joined again.
    NotFound,
}

impl Host {
    /// Waits until the connection changes. Cancelling the wait loses nothing.
    async fn changed(&mut self) -> Change {
        match self {
            Self::Joining(joining) => {
                if let Some(joined) = joining.await {
                    *self = Self::Joined(joined);
                    Change::Joined
                } else {
                    *self = Self::Ended;
                    Change::NotFound
                }
            }
            Self::Joined(joined) => {
                Change::Departed((&mut joined.reader).await.unwrap_or(Departure::Lost))
            }
            Self::Ended => std::future::pending().await,
        }
    }

    async fn close(self) {
        if let Self::Joined(joined) = self {
            joined.close().await;
        }
    }
}

/// A connection to the session host on which the relay joined as a browser viewer.
struct Joined {
    writer: OwnedWriteHalf,
    /// Reads from the session host into the page's queue until the connection must be replaced
    /// or the session ended.
    reader: JoinHandle<Departure>,
}

impl Joined {
    /// Sends `message` to the session host. A message too long for one frame is dropped, and a
    /// connection that fails is noticed by the reader.
    async fn send(&mut self, message: &Message) {
        if let Err(error) = protocol::write_message(&mut self.writer, message).await {
            tracing::debug!("cannot pass the page's input on to the session host: {error}");
        }
    }

    /// Closes both halves of the connection, which makes the session host remove the viewer.
    async fn close(self) {
        self.reader.abort();
        let _ = self.reader.await;
    }
}

/// Why the reader stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Departure {
    /// The program ended with this exit code.
    Exited(u8),
    /// The connection ended without telling why.
    Lost,
    /// The page fell too far behind, and its queue was emptied.
    Overflowed,
}

/// Joins on the connection the relay started with, or, when that fails, looks for the session
/// host again.
async fn join_or_look_again(
    connection: Connection,
    target: Arc<Target>,
    queue: PageQueue,
    settings: Settings,
) -> Option<Joined> {
    match join(connection, queue.clone()).await {
        Some(joined) => Some(joined),
        None => look_again(target, queue, settings).await,
    }
}

/// Opens new connections to the session host and joins on the first that works, giving up once
/// the session host is gone or after the attempts the settings allow.
async fn look_again(target: Arc<Target>, queue: PageQueue, settings: Settings) -> Option<Joined> {
    for attempt in 0..settings.lookup_attempts {
        if attempt > 0 {
            tokio::time::sleep(settings.lookup_interval).await;
        }
        match client::connect(&target.directory, &target.name, Role::Server).await {
            Ok(connection) => {
                if let Some(joined) = join(connection, queue.clone()).await {
                    return Some(joined);
                }
            }
            Err(ClientError::NoSuchSession(_)) => return None,
            Err(error) => tracing::debug!("cannot reach session {}: {error}", target.name),
        }
    }
    None
}

/// Joins as a browser viewer on `connection`: the session host's first message describes the
/// session, and once joined it sends the size, the snapshot and whether this viewer is the
/// responder, so the page is told to reset before that.
async fn join(connection: Connection, queue: PageQueue) -> Option<Joined> {
    let (mut reader, mut writer) = connection.stream.into_split();
    let Ok(Some(Message::SessionInfo(_))) = protocol::read_message(&mut reader).await else {
        return None;
    };
    if queue.push(Outgoing::Frame(ServerFrame::Reset)) != Pushed::Queued {
        return None;
    }
    protocol::write_message(&mut writer, &Message::Join)
        .await
        .ok()?;
    Some(Joined {
        writer,
        reader: tokio::spawn(read_host(reader, queue)),
    })
}

/// Queues what the session host sends for the page, without ever waiting for the page.
async fn read_host(mut reader: OwnedReadHalf, queue: PageQueue) -> Departure {
    loop {
        let Ok(Some(message)) = protocol::read_message(&mut reader).await else {
            return Departure::Lost;
        };
        match translate(message) {
            Some(Step::Show(item)) => match queue.push(item) {
                Pushed::Queued => {}
                Pushed::Overflowed => return Departure::Overflowed,
                // The page is told the session ended already; nothing more is shown.
                Pushed::Closed => return Departure::Lost,
            },
            Some(Step::Exit(exit_code)) => return Departure::Exited(exit_code),
            None => {}
        }
    }
}

/// What a message from the session host means for the page.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Show(Outgoing),
    Exit(u8),
}

fn translate(message: Message) -> Option<Step> {
    let item = match message {
        Message::Output(bytes) | Message::Snapshot(bytes) => Outgoing::Bytes(bytes),
        Message::Size(Size { cols, rows }) => Outgoing::Frame(ServerFrame::Size { cols, rows }),
        Message::Responder { responder } => Outgoing::Frame(ServerFrame::Responder { responder }),
        Message::Resync => Outgoing::Frame(ServerFrame::Reset),
        Message::Exit { exit_code } => return Some(Step::Exit(exit_code)),
        _ => return None,
    };
    Some(Step::Show(item))
}

/// What a page asks of the session host.
#[derive(Debug, PartialEq, Eq)]
enum PageRequest {
    Input(Vec<u8>),
    Message(String),
    Fit(Size),
}

/// What the page's `frame` asks for, if anything. Pings are answered by the WebSocket itself.
fn page_request(frame: ws::Message) -> Option<PageRequest> {
    match frame {
        ws::Message::Binary(bytes) => Some(PageRequest::Input(bytes.into())),
        ws::Message::Text(text) => match PageFrame::parse(text.as_str())? {
            PageFrame::Message { text } => Some(PageRequest::Message(text)),
            PageFrame::Fit { cols, rows } => Some(PageRequest::Fit(Size { cols, rows })),
        },
        ws::Message::Ping(_) | ws::Message::Pong(_) | ws::Message::Close(_) => None,
    }
}

/// Writes the page's queue and the keepalives to the WebSocket until the queue is closed and
/// drained, the server shuts down or the page cannot be written to, then closes the WebSocket
/// with the code that says which.
async fn write_page(
    mut sink: SplitSink<WebSocket, ws::Message>,
    queue: PageQueue,
    shutdown: CancellationToken,
    settings: Settings,
) {
    let mut keepalive = tokio::time::interval_at(
        Instant::now() + settings.keepalive_interval,
        settings.keepalive_interval,
    );
    keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let code = 'writing: loop {
        let messages = tokio::select! {
            biased;
            () = shutdown.cancelled() => break close_code::AWAY,
            item = queue.next() => match item {
                Some(item) => [Some(page_message(item)), None],
                None => break close_code::NORMAL,
            },
            _ = keepalive.tick() => [
                Some(ws::Message::Ping(Bytes::new())),
                Some(page_message(Outgoing::Frame(ServerFrame::Alive))),
            ],
        };
        for message in messages.into_iter().flatten() {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => break 'writing close_code::AWAY,
                sent = sink.send(message) => if sent.is_err() {
                    return;
                },
            }
        }
    };
    let close = ws::Message::Close(Some(CloseFrame {
        code,
        reason: ws::Utf8Bytes::default(),
    }));
    let _ = tokio::time::timeout(settings.close_timeout, sink.send(close)).await;
}

fn page_message(item: Outgoing) -> ws::Message {
    match item {
        Outgoing::Bytes(bytes) => ws::Message::Binary(bytes.into()),
        Outgoing::Frame(frame) => ws::Message::Text(frame.text().into()),
    }
}

/// The event-log entries of one page's terminal, written off the async workers.
struct TerminalEvents {
    app: Arc<AppState>,
    /// The fields every entry starts with.
    identity: Vec<(&'static str, Value)>,
    key_inputs: KeyInputThrottle,
    writing: JoinSet<()>,
}

impl TerminalEvents {
    fn new(
        app: Arc<AppState>,
        target: &Target,
        remote: Option<IpAddr>,
        key_input_interval: Duration,
    ) -> Self {
        Self {
            app,
            identity: identity_fields(target, remote),
            key_inputs: KeyInputThrottle::new(key_input_interval),
            writing: JoinSet::new(),
        }
    }

    fn message(&mut self, text: &str) {
        let mut fields = self.identity.clone();
        fields.push(("text", text.into()));
        self.record("message", fields);
    }

    /// Records that the page typed, unless it was recorded recently.
    fn key_input(&mut self, now: Instant) {
        if self.key_inputs.admit(now) {
            self.record("key_input", self.identity.clone());
        }
    }

    fn record(&mut self, name: &'static str, fields: Vec<(&'static str, Value)>) {
        while self.writing.try_join_next().is_some() {}
        let app = Arc::clone(&self.app);
        self.writing.spawn_blocking(move || {
            app.events().record(Timestamp::now(), name, fields);
        });
    }

    /// Waits until every entry is written.
    async fn finish(mut self) {
        while self.writing.join_next().await.is_some() {}
    }
}

/// The session's id, the session host's name and the page's address, when it is known.
fn identity_fields(target: &Target, remote: Option<IpAddr>) -> Vec<(&'static str, Value)> {
    let mut fields = vec![
        ("session", target.session.as_str().into()),
        ("name", target.name.as_str().into()),
    ];
    if let Some(remote) = remote {
        fields.push(("remote", remote_text(remote).into()));
    }
    fields
}

/// Lets one `key_input` event through per interval.
#[derive(Debug)]
struct KeyInputThrottle {
    interval: Duration,
    last: Option<Instant>,
}

impl KeyInputThrottle {
    const fn new(interval: Duration) -> Self {
        Self {
            interval,
            last: None,
        }
    }

    fn admit(&mut self, now: Instant) -> bool {
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < self.interval)
        {
            return false;
        }
        self.last = Some(now);
        true
    }
}

/// The peer's address as the event log writes it: an IPv4 address mapped into IPv6 as IPv4.
fn remote_text(remote: IpAddr) -> String {
    remote.to_canonical().to_string()
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use board_session_host::protocol::{SessionInfo, SessionLocation};
    use tokio::net::UnixStream;
    use tokio::time::timeout;

    use super::*;

    #[test]
    fn output_and_snapshots_are_shown_as_terminal_bytes() {
        assert_eq!(
            translate(Message::Output(b"hello".to_vec())),
            Some(Step::Show(Outgoing::Bytes(b"hello".to_vec())))
        );
        assert_eq!(
            translate(Message::Snapshot(b"\x1b[H".to_vec())),
            Some(Step::Show(Outgoing::Bytes(b"\x1b[H".to_vec())))
        );
    }

    #[test]
    fn a_size_becomes_a_size_frame() {
        assert_eq!(
            translate(Message::Size(Size {
                cols: 120,
                rows: 40
            })),
            Some(Step::Show(Outgoing::Frame(ServerFrame::Size {
                cols: 120,
                rows: 40
            })))
        );
    }

    #[test]
    fn whether_the_viewer_is_the_responder_becomes_a_responder_frame() {
        for responder in [true, false] {
            assert_eq!(
                translate(Message::Responder { responder }),
                Some(Step::Show(Outgoing::Frame(ServerFrame::Responder {
                    responder
                })))
            );
        }
    }

    #[test]
    fn a_resync_becomes_a_reset() {
        assert_eq!(
            translate(Message::Resync),
            Some(Step::Show(Outgoing::Frame(ServerFrame::Reset)))
        );
    }

    #[test]
    fn an_exit_ends_with_its_code() {
        assert_eq!(
            translate(Message::Exit { exit_code: 3 }),
            Some(Step::Exit(3))
        );
    }

    #[test]
    fn messages_meant_for_other_peers_are_not_shown() {
        for message in [
            Message::Join,
            Message::Detach,
            Message::Input(b"x".to_vec()),
            Message::Message { text: "hi".into() },
            Message::TakeSize(Size { cols: 80, rows: 24 }),
            Message::ViewerSize(Size { cols: 80, rows: 24 }),
            Message::Detached { desktop_viewers: 1 },
        ] {
            assert_eq!(translate(message), None);
        }
    }

    #[test]
    fn binary_frames_are_input_unchanged() {
        let bytes = b"\x1b[A\r\x03 \xff".to_vec();

        assert_eq!(
            page_request(ws::Message::Binary(bytes.clone().into())),
            Some(PageRequest::Input(bytes))
        );
    }

    #[test]
    fn a_message_frame_is_a_message_with_its_text_unchanged() {
        assert_eq!(
            page_request(ws::Message::Text(
                r#"{"type":"message","text":" two\nlines \n"}"#.into()
            )),
            Some(PageRequest::Message(" two\nlines \n".into()))
        );
    }

    #[test]
    fn a_fit_frame_asks_for_the_size() {
        assert_eq!(
            page_request(ws::Message::Text(
                r#"{"type":"fit","cols":100,"rows":30}"#.into()
            )),
            Some(PageRequest::Fit(Size {
                cols: 100,
                rows: 30
            }))
        );
    }

    #[test]
    fn other_frames_ask_for_nothing() {
        for frame in [
            ws::Message::Text(r#"{"type":"fit","cols":0,"rows":30}"#.into()),
            ws::Message::Text(r#"{"type":"unknown"}"#.into()),
            ws::Message::Text("not json".into()),
            ws::Message::Ping(Bytes::from_static(b"p")),
            ws::Message::Pong(Bytes::new()),
            ws::Message::Close(None),
        ] {
            assert_eq!(page_request(frame), None);
        }
    }

    #[test]
    fn queued_items_become_binary_or_text_frames() {
        assert_eq!(
            page_message(Outgoing::Bytes(b"abc".to_vec())),
            ws::Message::Binary(Bytes::from_static(b"abc"))
        );
        assert_eq!(
            page_message(Outgoing::Frame(ServerFrame::Alive)),
            ws::Message::Text(r#"{"type":"alive"}"#.into())
        );
    }

    #[test]
    fn the_first_key_input_is_recorded() {
        let mut throttle = KeyInputThrottle::new(Duration::from_secs(60));

        assert!(throttle.admit(Instant::now()));
    }

    #[test]
    fn key_input_is_recorded_once_per_interval() {
        let start = Instant::now();
        let mut throttle = KeyInputThrottle::new(Duration::from_secs(60));

        assert!(throttle.admit(start));
        assert!(!throttle.admit(start + Duration::from_secs(1)));
        assert!(!throttle.admit(start + Duration::from_millis(59_999)));
        assert!(throttle.admit(start + Duration::from_secs(60)));
        assert!(!throttle.admit(start + Duration::from_secs(119)));
        assert!(throttle.admit(start + Duration::from_secs(120)));
    }

    const SOON: Duration = Duration::from_secs(5);
    const SIZE: Size = Size { cols: 80, rows: 24 };

    /// A connection whose handshake is done, and the session host's end of it.
    fn connection() -> (Connection, UnixStream) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let connection = Connection {
            stream: ours,
            version: 1,
        };
        (connection, theirs)
    }

    fn session_info() -> Message {
        Message::SessionInfo(SessionInfo {
            name: "work".to_owned(),
            location: SessionLocation::Host,
            directory: "/home/user/code".to_owned(),
            program_pid: 4242,
            session_host_pids: vec![4240, 1],
            size: SIZE,
            viewers: Vec::new(),
            size_owner: None,
        })
    }

    async fn send(host: &mut UnixStream, message: Message) {
        protocol::write_message(host, &message).await.unwrap();
    }

    async fn received(host: &mut UnixStream) -> Option<Message> {
        timeout(SOON, protocol::read_message(host))
            .await
            .unwrap()
            .unwrap()
    }

    async fn queued(queue: &PageQueue) -> Outgoing {
        timeout(SOON, queue.next()).await.unwrap().unwrap()
    }

    async fn joined(queue: &PageQueue) -> (Joined, UnixStream) {
        let (connection, mut host) = connection();
        send(&mut host, session_info()).await;
        let joined = timeout(SOON, join(connection, queue.clone()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(received(&mut host).await, Some(Message::Join));
        (joined, host)
    }

    #[tokio::test]
    async fn joining_resets_the_page_and_then_shows_what_the_session_host_sends_in_order() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (_joined, mut host) = joined(&queue).await;
        send(&mut host, Message::Size(SIZE)).await;
        send(&mut host, Message::Snapshot(b"screen ".to_vec())).await;
        send(&mut host, Message::Snapshot(b"continued".to_vec())).await;
        send(&mut host, Message::Responder { responder: true }).await;
        send(&mut host, Message::Output(b"live".to_vec())).await;

        assert_eq!(queued(&queue).await, Outgoing::Frame(ServerFrame::Reset));
        assert_eq!(
            queued(&queue).await,
            Outgoing::Frame(ServerFrame::Size { cols: 80, rows: 24 })
        );
        assert_eq!(queued(&queue).await, Outgoing::Bytes(b"screen ".to_vec()));
        assert_eq!(queued(&queue).await, Outgoing::Bytes(b"continued".to_vec()));
        assert_eq!(
            queued(&queue).await,
            Outgoing::Frame(ServerFrame::Responder { responder: true })
        );
        assert_eq!(queued(&queue).await, Outgoing::Bytes(b"live".to_vec()));
    }

    #[tokio::test]
    async fn a_session_host_that_does_not_describe_the_session_first_is_not_joined() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (connection, mut host) = connection();
        send(&mut host, Message::Output(b"x".to_vec())).await;

        let joined = timeout(SOON, join(connection, queue.clone()))
            .await
            .unwrap();

        assert!(joined.is_none());
    }

    #[tokio::test]
    async fn the_reader_stops_at_the_exit_with_its_code() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;
        send(&mut host, Message::Output(b"bye".to_vec())).await;
        send(&mut host, Message::Exit { exit_code: 2 }).await;

        let departure = timeout(SOON, joined.reader).await.unwrap().unwrap();

        assert_eq!(departure, Departure::Exited(2));
        assert_eq!(queued(&queue).await, Outgoing::Frame(ServerFrame::Reset));
        assert_eq!(queued(&queue).await, Outgoing::Bytes(b"bye".to_vec()));
    }

    #[tokio::test]
    async fn a_connection_that_ends_without_an_exit_is_lost() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, host) = joined(&queue).await;
        drop(host);

        let departure = timeout(SOON, joined.reader).await.unwrap().unwrap();

        assert_eq!(departure, Departure::Lost);
    }

    #[tokio::test]
    async fn a_page_that_falls_behind_empties_its_queue_and_the_reader_stops() {
        let queue = PageQueue::new(1000);
        let (joined, mut host) = joined(&queue).await;
        send(&mut host, Message::Output(vec![b'x'; 900])).await;
        send(&mut host, Message::Output(vec![b'y'; 100])).await;

        let departure = timeout(SOON, joined.reader).await.unwrap().unwrap();

        assert_eq!(departure, Departure::Overflowed);
        queue.close();
        assert_eq!(timeout(SOON, queue.next()).await.unwrap(), None);
    }

    #[tokio::test]
    async fn closing_the_connection_closes_it_for_the_session_host() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;

        joined.close().await;

        assert_eq!(received(&mut host).await, None);
    }

    #[tokio::test]
    async fn input_messages_and_sizes_reach_the_session_host_unchanged() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (mut joined, mut host) = joined(&queue).await;

        joined.send(&Message::Input(b"\x1b[A".to_vec())).await;
        joined
            .send(&Message::Message {
                text: " two\nlines ".into(),
            })
            .await;
        joined.send(&Message::TakeSize(SIZE)).await;

        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"\x1b[A".to_vec()))
        );
        assert_eq!(
            received(&mut host).await,
            Some(Message::Message {
                text: " two\nlines ".into()
            })
        );
        assert_eq!(received(&mut host).await, Some(Message::TakeSize(SIZE)));
    }

    #[tokio::test]
    async fn a_session_host_that_is_gone_is_not_looked_for_again() {
        let runtime_dir = tempfile::tempdir().unwrap();
        let target = Target {
            directory: SocketDirectory::new(runtime_dir.path().to_owned()),
            ..target()
        };
        let settings = Settings {
            lookup_interval: Duration::from_secs(3600),
            ..Settings::default()
        };

        let joined = timeout(
            SOON,
            look_again(Arc::new(target), PageQueue::new(PAGE_QUEUE_BYTES), settings),
        )
        .await
        .unwrap();

        assert!(joined.is_none());
    }

    fn target() -> Target {
        Target {
            session: "a1b2".into(),
            name: "work".parse().unwrap(),
            directory: SocketDirectory::new("/nonexistent".into()),
        }
    }

    #[test]
    fn entries_name_the_session_the_session_host_and_the_address() {
        let fields = identity_fields(&target(), Some(IpAddr::V6(Ipv6Addr::LOCALHOST)));

        assert_eq!(
            fields,
            [
                ("session", Value::from("a1b2")),
                ("name", Value::from("work")),
                ("remote", Value::from("::1")),
            ]
        );
    }

    #[test]
    fn entries_leave_out_an_unknown_address() {
        let fields = identity_fields(&target(), None);

        assert_eq!(
            fields,
            [
                ("session", Value::from("a1b2")),
                ("name", Value::from("work"))
            ]
        );
    }

    #[test]
    fn a_remote_address_is_written_in_canonical_form() {
        assert_eq!(
            remote_text(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))),
            "192.168.1.20"
        );
        assert_eq!(remote_text(IpAddr::V6(Ipv6Addr::LOCALHOST)), "::1");
        assert_eq!(
            remote_text(IpAddr::V6(Ipv4Addr::new(192, 168, 1, 20).to_ipv6_mapped())),
            "192.168.1.20"
        );
        assert_eq!(remote_text("2001:db8::1".parse().unwrap()), "2001:db8::1");
    }
}
