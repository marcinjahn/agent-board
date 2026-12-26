//! Relays one page's terminal WebSocket to one session host, as a browser viewer.
//!
//! Four parts run side by side: a task that reads from the session host and queues what the page
//! is to be shown, a task that writes that queue (and the keepalives) to the page, a task that
//! writes what the page sends to the session host, and the relay itself, which reads what the page
//! sends, hands it to that task and decides when to join the session again or end.

use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{self, CloseFrame, WebSocket, close_code};
use board_session_host::Size;
use board_session_host::client::{self, ClientError, Connection};
use board_session_host::host::takes_size;
use board_session_host::protocol::{self, Message, ProtocolError, Role};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use futures_util::stream::SplitSink;
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use jiff::Timestamp;
use serde_json::Value;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::Notify;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use super::frames::{PageFrame, ServerFrame};
use super::outbox::{HostStep, Outbox, SizeRequest, TurnRequest};
use super::queue::{Outgoing, PAGE_QUEUE_BYTES, PageQueue, Pushed};
use super::release::PendingRelease;
use crate::pipeline::remote_text;
use crate::prompt_turns::PagePrompt;
use crate::starting::HostIdentity;
use crate::state::AppState;

/// How often the page is sent a WebSocket Ping and an `alive` frame. At most a third of how long
/// the page waits for a silent server, so that losing one or two keepalives does not make the page
/// give the connection up.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(2);
/// How long the page may send nothing at all, while it is read, before its connection counts as
/// dead.
const PAGE_SILENCE_LIMIT: Duration = Duration::from_secs(6);
/// How many times a session host whose connection was lost is looked for again.
const LOOKUP_ATTEMPTS: u32 = 3;
/// How long to wait between two looks for a lost session host.
const LOOKUP_INTERVAL: Duration = Duration::from_secs(1);
/// How long after a `key_input` event the next one is recorded at the earliest.
const KEY_INPUT_EVENT_INTERVAL: Duration = Duration::from_secs(60);
/// How long the closing frame may take to reach a page.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// How long what still waits for the session host may take to be written once the relay ends.
const HOST_CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

/// The session a page's terminal shows.
#[derive(Debug, Clone)]
pub(crate) struct Target {
    /// The session's id, as the event log names it; `None` when the page opened the terminal by
    /// the session host's name.
    pub session: Option<String>,
    /// The session host's name.
    pub name: SessionName,
    /// Where the session host is looked for again.
    pub directory: SocketDirectory,
    /// The only session host to join, when it matters which one has the name: another one under
    /// the same name is treated as if there were none.
    pub identity: Option<HostIdentity>,
}

/// Relays `socket` to the session host `host` was opened to, whose handshake is done, until
/// either ends or `closing` is cancelled, which the server's shutdown does too. Every connection and
/// task it opens is closed and ended by the time it returns.
pub(crate) async fn relay(
    app: Arc<AppState>,
    socket: WebSocket,
    target: Target,
    host: Connection,
    remote: Option<IpAddr>,
    closing: CancellationToken,
) {
    let connection = app.next_page_connection();
    let settings = Settings::default();
    Relay::new(app, target, remote, connection, settings, closing)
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
    host_close_timeout: Duration,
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
            host_close_timeout: HOST_CLOSE_TIMEOUT,
        }
    }
}

struct Relay {
    closing: CancellationToken,
    target: Arc<Target>,
    queue: PageQueue,
    /// Outlives the connections to the session host, so that a page that holds the prompt still
    /// does after the session is joined again.
    prompt: Arc<PagePrompt>,
    events: TerminalEvents,
    settings: Settings,
}

impl Relay {
    fn new(
        app: Arc<AppState>,
        target: Target,
        remote: Option<IpAddr>,
        connection: u64,
        settings: Settings,
        closing: CancellationToken,
    ) -> Self {
        let target = Arc::new(target);
        Self {
            closing,
            prompt: Arc::new(app.prompt_turns.page(&target.name)),
            events: TerminalEvents::new(
                app,
                &target,
                remote,
                connection,
                settings.key_input_event_interval,
            ),
            target,
            queue: PageQueue::new(PAGE_QUEUE_BYTES),
            settings,
        }
    }

    async fn run<P>(mut self, socket: P, host: Connection)
    where
        P: Stream<Item = Result<ws::Message, axum::Error>>
            + Sink<ws::Message, Error = axum::Error>
            + Send
            + Unpin
            + 'static,
    {
        let (sink, mut page) = socket.split();
        let mut writer = tokio::spawn(write_page(
            sink,
            self.queue.clone(),
            self.closing.clone(),
            self.settings,
        ));
        let mut host = Host::joining(join_or_look_again(
            host,
            Arc::clone(&self.target),
            self.queue.clone(),
            Arc::clone(&self.prompt),
            self.settings,
        ));
        let silence = tokio::time::sleep(self.settings.page_silence_limit);
        tokio::pin!(silence);
        let mut writer_ended = false;
        let mut was_reading = true;

        loop {
            // The page's silence counts only while it is read: frames it sent while it was not,
            // its Pongs among them, wait unread.
            let reading = host.takes_page_frames();
            if reading && !was_reading {
                silence
                    .as_mut()
                    .reset(Instant::now() + self.settings.page_silence_limit);
            }
            was_reading = reading;
            tokio::select! {
                biased;
                () = self.closing.cancelled() => break,
                _ = &mut writer => {
                    writer_ended = true;
                    break;
                }
                () = &mut silence, if reading => break,
                frame = page.next(), if reading => {
                    let Some(Ok(frame)) = frame else { break };
                    silence
                        .as_mut()
                        .reset(Instant::now() + self.settings.page_silence_limit);
                    if matches!(frame, ws::Message::Close(_)) {
                        break;
                    }
                    if let Some(request) = page_request(frame) {
                        self.forward(request, &mut host);
                    }
                }
                // Before `host.changed()`, which borrows `host` for as long as the select runs.
                () = host.room(), if !reading => {}
                change = host.changed() => match change {
                    Change::Joined => {}
                    Change::Departed(Departure::Exited(exit_code)) => {
                        self.end(Some(exit_code));
                        host = Host::Ended;
                    }
                    Change::Departed(Departure::Lost) => host.join_again(self.look_again()),
                    Change::Departed(Departure::Overflowed(left)) => {
                        let look_again = self.look_again();
                        let timeout = self.settings.host_close_timeout;
                        host.join_again(async move {
                            until_handled(left, timeout).await;
                            look_again.await
                        });
                    }
                    Change::NotFound => {
                        self.end(None);
                        host = Host::Ended;
                    }
                },
            }
        }

        host.close(self.settings.host_close_timeout).await;
        if !writer_ended {
            // When it has to close, the writer closes the WebSocket as going away by itself, within
            // its close timeout; otherwise the page is gone or does not answer.
            if !self.closing.is_cancelled() {
                writer.abort();
            }
            let _ = writer.await;
        }
        self.events.finish().await;
    }

    fn look_again(&self) -> impl Future<Output = Option<Joined>> + Send + use<> {
        look_again(
            Arc::clone(&self.target),
            self.queue.clone(),
            Arc::clone(&self.prompt),
            self.settings,
        )
    }

    /// Passes what the page sent on to the session host, recording the input and messages that
    /// are passed on.
    fn forward(&mut self, request: PageRequest, host: &mut Host) {
        if matches!(host, Host::Joined(_)) {
            match &request {
                PageRequest::Input(bytes) if takes_size(bytes) => {
                    self.events.key_input(Instant::now());
                }
                PageRequest::Message(text) => self.events.message(text),
                PageRequest::Input(_) | PageRequest::Size(_) | PageRequest::Turn(_) => {}
            }
        }
        host.pass_on(request);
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
    Joining {
        joining: Pin<Box<dyn Future<Output = Option<Joined>> + Send>>,
        held: Held,
    },
    Joined(Joined),
    /// The session ended, or its session host could not be found again.
    Ended,
}

/// The latest requests of the page that no session host connection took yet, passed on right after
/// the join.
#[derive(Debug, Default)]
struct Held {
    size: Option<SizeRequest>,
    turn: Option<TurnRequest>,
}

/// What became of the connection to the session host.
enum Change {
    Joined,
    Departed(Departure),
    /// The session host could not be joined again.
    NotFound,
}

impl Host {
    fn joining(joining: impl Future<Output = Option<Joined>> + Send + 'static) -> Self {
        Self::Joining {
            joining: Box::pin(joining),
            held: Held::default(),
        }
    }

    /// Replaces the connection that departed with `joining`. The latest requests about the size
    /// and the prompt that still waited for it are held for the new one; input and messages that
    /// waited are dropped.
    fn join_again(&mut self, joining: impl Future<Output = Option<Joined>> + Send + 'static) {
        let held = match std::mem::replace(self, Self::Ended) {
            Self::Joining { held, .. } => held,
            Self::Joined(joined) => joined.writer.take_held(),
            Self::Ended => Held::default(),
        };
        *self = Self::Joining {
            joining: Box::pin(joining),
            held,
        };
    }

    /// Hands what the page asks for to the session host's writer.
    fn pass_on(&mut self, request: PageRequest) {
        match self {
            Self::Joined(joined) => joined.writer.pass_on(request),
            // Input and messages the page sends while the relay joins again are dropped: they
            // were sent without the session's current screen in sight. The latest size request
            // is held: it still says what size the page's terminal fits. So is the latest about
            // the prompt, for the input that follows the join.
            Self::Joining { held, .. } => match request {
                PageRequest::Size(request) => held.size = Some(request),
                PageRequest::Turn(request) => held.turn = Some(request),
                PageRequest::Input(_) | PageRequest::Message(_) => {}
            },
            Self::Ended => {}
        }
    }

    /// Whether the page is read: not while too much waits for a session host that reads slowly.
    fn takes_page_frames(&self) -> bool {
        match self {
            Self::Joined(joined) => !joined.writer.is_full(),
            Self::Joining { .. } | Self::Ended => true,
        }
    }

    /// Completes once the writer has taken something out, so the page may be read again.
    fn room(&self) -> impl Future<Output = ()> + Send + 'static {
        let pending = match self {
            Self::Joined(joined) => Some(Arc::clone(&joined.writer.pending)),
            Self::Joining { .. } | Self::Ended => None,
        };
        async move {
            match pending {
                Some(pending) => pending.room.notified().await,
                None => std::future::pending().await,
            }
        }
    }

    /// Waits until the connection changes. Cancelling the wait loses nothing.
    async fn changed(&mut self) -> Change {
        match self {
            Self::Joining { joining, held } => {
                if let Some(joined) = joining.await {
                    joined.writer.push_held(std::mem::take(held));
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

    async fn close(self, timeout: Duration) {
        if let Self::Joined(joined) = self {
            joined.close(timeout).await;
        }
    }
}

/// A connection to the session host on which the relay joined as a browser viewer.
struct Joined {
    writer: HostWriter,
    /// Reads from the session host into the page's queue until the connection must be replaced
    /// or the session ended.
    reader: JoinHandle<Departure>,
}

impl Joined {
    /// Closes both halves of the connection, which makes the session host remove the viewer,
    /// once what still waits is written or `timeout` passed.
    async fn close(self, timeout: Duration) {
        self.writer.finish(timeout).await;
        self.reader.abort();
        let _ = self.reader.await;
    }
}

/// Writes what the page sends to the session host from a task of its own, so that a session host
/// that reads slowly never holds the relay up. Dropping it ends the task and the connection's
/// writing half.
struct HostWriter {
    pending: Arc<Pending>,
    task: JoinHandle<()>,
}

/// What waits for the writer task, shared with it.
#[derive(Debug, Default)]
struct Pending {
    state: Mutex<PendingState>,
    /// Holds a permit while there may be something for the writer task to do.
    wake: Notify,
    /// Holds a permit once the writer task took something out of the outbox.
    room: Notify,
}

#[derive(Debug, Default)]
struct PendingState {
    outbox: Outbox,
    release: PendingRelease,
    /// The writer task ends once the outbox is empty.
    closing: bool,
}

impl HostWriter {
    /// `confirms` says whether the session host answers `ConfirmHandled`.
    fn spawn(writer: OwnedWriteHalf, prompt: Arc<PagePrompt>, confirms: bool) -> Self {
        let pending = Arc::new(Pending::default());
        Self {
            task: tokio::spawn(write_host(writer, Arc::clone(&pending), prompt, confirms)),
            pending,
        }
    }

    fn pass_on(&self, request: PageRequest) {
        let mut state = self.pending.state();
        match request {
            PageRequest::Input(bytes) => {
                if bytes.len() <= protocol::MAX_PAYLOAD {
                    state.outbox.push_input(bytes);
                } else {
                    for chunk in bytes.chunks(protocol::MAX_PAYLOAD) {
                        state.outbox.push_input(chunk.to_vec());
                    }
                }
            }
            PageRequest::Message(text) => state.outbox.push_message(text),
            PageRequest::Size(request) => state.outbox.push_size(request),
            PageRequest::Turn(request) => state.outbox.push_turn(request),
        }
        drop(state);
        self.pending.wake.notify_one();
    }

    fn push_held(&self, Held { size, turn }: Held) {
        let mut state = self.pending.state();
        if let Some(request) = size {
            state.outbox.push_size(request);
        }
        if let Some(request) = turn {
            state.outbox.push_turn(request);
        }
        drop(state);
        self.pending.wake.notify_one();
    }

    /// Takes out what the next connection is to be asked: the requests that still wait, and a
    /// release this session host has not confirmed.
    fn take_held(&self) -> Held {
        let mut state = self.pending.state();
        let unconfirmed = state.release.is_awaited().then_some(TurnRequest::Release);
        Held {
            size: state.outbox.take_size(),
            turn: state.outbox.last_turn().or(unconfirmed),
        }
    }

    fn is_full(&self) -> bool {
        self.pending.state().outbox.is_full()
    }

    /// Lets the writer task write what still waits, for at most `timeout`.
    async fn finish(mut self, timeout: Duration) {
        self.pending.state().closing = true;
        self.pending.wake.notify_one();
        let _ = tokio::time::timeout(timeout, &mut self.task).await;
    }
}

impl Drop for HostWriter {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Pending {
    fn state(&self) -> MutexGuard<'_, PendingState> {
        // The state is consistent between its updates, so a panicking holder leaves nothing to
        // repair.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session host confirmed what it was asked to: ends the page's hold on `prompt`, unless
    /// the page has asked for it again since.
    fn confirmed(&self, prompt: &PagePrompt) {
        let mut state = self.state();
        if state.release.answered() {
            // Under the lock, so that the writer cannot renew the hold in between.
            prompt.release();
        }
    }
}

/// Writes what waits in the outbox to the session host, one message at a time, until it is
/// closing and empty or the connection fails, which the reader notices. Where the page asks to
/// hold the prompt, what it sent after that waits until it does. Where it gives the prompt back, a
/// session host that `confirms` is asked to, and the reader ends the hold with the reply; nothing
/// waits for that here.
async fn write_host(
    mut writer: OwnedWriteHalf,
    pending: Arc<Pending>,
    prompt: Arc<PagePrompt>,
    confirms: bool,
) {
    loop {
        // The request stays in the outbox while the turn is waited for, so that it is not lost
        // with the connection.
        let holds_next = {
            let mut state = pending.state();
            let holds_next = state.outbox.holds_next();
            if holds_next {
                state.release.withdraw();
            }
            holds_next
        };
        if holds_next {
            prompt.hold().await;
        }
        let next = {
            let mut state = pending.state();
            match state.outbox.pop() {
                Some(HostStep::Turn(TurnRequest::Release)) if confirms => {
                    state.release.ask();
                    Some(HostStep::Write(Message::ConfirmHandled))
                }
                Some(step) => Some(step),
                None if state.closing => return,
                None => None,
            }
        };
        let message = match next {
            Some(HostStep::Write(message)) => message,
            Some(HostStep::Turn(TurnRequest::Hold)) => continue,
            Some(HostStep::Turn(TurnRequest::Release)) => {
                prompt.release();
                continue;
            }
            None => {
                pending.wake.notified().await;
                continue;
            }
        };
        pending.room.notify_one();
        match protocol::write_message(&mut writer, &message).await {
            Ok(()) => {}
            Err(error @ ProtocolError::FrameTooLarge(_)) => {
                tracing::debug!("cannot pass the page's message on to the session host: {error}");
            }
            Err(error) => {
                tracing::debug!("cannot pass the page's input on to the session host: {error}");
                return;
            }
        }
    }
}

/// Why the reader stopped.
#[derive(Debug)]
enum Departure {
    /// The program ended with this exit code.
    Exited(u8),
    /// The connection ended without telling why.
    Lost,
    /// The page fell too far behind, and its queue was emptied. The connection still stands, and
    /// this is its reading half.
    Overflowed(OwnedReadHalf),
}

/// Waits, for at most `timeout`, until the session host has handled everything that was written to
/// a connection whose writing half is closed: it closes the connection only then. So nothing sent
/// on a later connection overtakes it.
async fn until_handled(mut reader: OwnedReadHalf, timeout: Duration) {
    let discarding = async { tokio::io::copy(&mut reader, &mut tokio::io::sink()).await };
    let _ = tokio::time::timeout(timeout, discarding).await;
}

/// Joins on the connection the relay started with, or, when that fails, looks for the session
/// host again.
async fn join_or_look_again(
    connection: Connection,
    target: Arc<Target>,
    queue: PageQueue,
    prompt: Arc<PagePrompt>,
    settings: Settings,
) -> Option<Joined> {
    match join(
        connection,
        target.identity,
        queue.clone(),
        Arc::clone(&prompt),
    )
    .await
    {
        Ok(joined) => Some(joined),
        Err(NotJoined::AnotherSessionHost) => None,
        Err(NotJoined::Failed) => look_again(target, queue, prompt, settings).await,
    }
}

/// Opens new connections to the session host and joins on the first that works, giving up once
/// the session host is gone, another one has its name, or after the attempts the settings allow.
async fn look_again(
    target: Arc<Target>,
    queue: PageQueue,
    prompt: Arc<PagePrompt>,
    settings: Settings,
) -> Option<Joined> {
    for attempt in 0..settings.lookup_attempts {
        if attempt > 0 {
            tokio::time::sleep(settings.lookup_interval).await;
        }
        match client::connect(&target.directory, &target.name, Role::Server).await {
            Ok(connection) => match join(
                connection,
                target.identity,
                queue.clone(),
                Arc::clone(&prompt),
            )
            .await
            {
                Ok(joined) => return Some(joined),
                Err(NotJoined::AnotherSessionHost) => return None,
                Err(NotJoined::Failed) => {}
            },
            Err(ClientError::NoSuchSession(_)) => return None,
            Err(error) => tracing::debug!("cannot reach session {}: {error}", target.name),
        }
    }
    None
}

/// Why a connection to a session host was not joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotJoined {
    /// The session host is not the expected one, so the expected one is gone.
    AnotherSessionHost,
    /// The session host did not describe the session or could not be written to, or the page
    /// takes nothing more.
    Failed,
}

/// Joins as a browser viewer on `connection`: the session host's first message describes the
/// session, and once joined it sends the size, the snapshot and whether this viewer is the
/// responder, so the page is told to reset before that. With an `expected` identity, a session
/// host that announces another one is left before the page is told or sends it anything.
async fn join(
    connection: Connection,
    expected: Option<HostIdentity>,
    queue: PageQueue,
    prompt: Arc<PagePrompt>,
) -> Result<Joined, NotJoined> {
    let (mut reader, mut writer) = connection.stream.into_split();
    let Ok(Some(Message::SessionInfo(info))) = protocol::read_message(&mut reader).await else {
        return Err(NotJoined::Failed);
    };
    if expected.is_some() && HostIdentity::of(&info) != expected {
        return Err(NotJoined::AnotherSessionHost);
    }
    if queue.push(Outgoing::Frame(ServerFrame::Reset)) != Pushed::Queued {
        return Err(NotJoined::Failed);
    }
    protocol::write_message(&mut writer, &Message::Join)
        .await
        .map_err(|_| NotJoined::Failed)?;
    let writer = HostWriter::spawn(writer, Arc::clone(&prompt), info.takes_deliveries);
    let reader = read_host(reader, queue, Arc::clone(&writer.pending), prompt);
    Ok(Joined {
        writer,
        reader: tokio::spawn(reader),
    })
}

/// Queues what the session host sends for the page, without ever waiting for the page, and ends the
/// page's hold on the prompt where the session host confirms a release.
async fn read_host(
    mut reader: OwnedReadHalf,
    queue: PageQueue,
    pending: Arc<Pending>,
    prompt: Arc<PagePrompt>,
) -> Departure {
    loop {
        let Ok(Some(message)) = protocol::read_message(&mut reader).await else {
            return Departure::Lost;
        };
        match translate(message) {
            Some(Step::Show(item)) => match queue.push(item) {
                Pushed::Queued => {}
                Pushed::Overflowed => return Departure::Overflowed(reader),
                // The page is told the session ended already; nothing more is shown.
                Pushed::Closed => return Departure::Lost,
            },
            Some(Step::Exit(exit_code)) => return Departure::Exited(exit_code),
            Some(Step::Confirmed) => pending.confirmed(&prompt),
            None => {}
        }
    }
}

/// What a message from the session host means for the page.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Show(Outgoing),
    Exit(u8),
    /// What the page sent before it gave the prompt back is handled.
    Confirmed,
}

fn translate(message: Message) -> Option<Step> {
    let item = match message {
        Message::Output(bytes) | Message::Snapshot(bytes) => Outgoing::Bytes(bytes),
        Message::Size(Size { cols, rows }) => Outgoing::Frame(ServerFrame::Size { cols, rows }),
        Message::Responder { responder } => Outgoing::Frame(ServerFrame::Responder { responder }),
        Message::Resync => Outgoing::Frame(ServerFrame::Reset),
        Message::Exit { exit_code } => return Some(Step::Exit(exit_code)),
        Message::Handled => return Some(Step::Confirmed),
        _ => return None,
    };
    Some(Step::Show(item))
}

/// What a page asks of the session host.
#[derive(Debug, PartialEq, Eq)]
enum PageRequest {
    Input(Vec<u8>),
    Message(String),
    Size(SizeRequest),
    Turn(TurnRequest),
}

/// What the page's `frame` asks for, if anything. Pings are answered by the WebSocket itself.
fn page_request(frame: ws::Message) -> Option<PageRequest> {
    match frame {
        ws::Message::Binary(bytes) => Some(PageRequest::Input(bytes.into())),
        ws::Message::Text(text) => match PageFrame::parse(text.as_str())? {
            PageFrame::Message { text } => Some(PageRequest::Message(text)),
            PageFrame::Fit { cols, rows } => {
                Some(PageRequest::Size(SizeRequest::Take(Size { cols, rows })))
            }
            PageFrame::Release => Some(PageRequest::Size(SizeRequest::Release)),
            PageFrame::HoldPrompt => Some(PageRequest::Turn(TurnRequest::Hold)),
            PageFrame::ReleasePrompt => Some(PageRequest::Turn(TurnRequest::Release)),
        },
        ws::Message::Ping(_) | ws::Message::Pong(_) | ws::Message::Close(_) => None,
    }
}

/// Writes the page's queue and the keepalives to the WebSocket until the queue is closed and
/// drained, `closing` is cancelled or the page cannot be written to, then closes the WebSocket
/// with the code that says which.
async fn write_page<P>(
    mut sink: SplitSink<P, ws::Message>,
    queue: PageQueue,
    closing: CancellationToken,
    settings: Settings,
) where
    P: Sink<ws::Message, Error = axum::Error> + Send + Unpin,
{
    let mut keepalive = tokio::time::interval_at(
        Instant::now() + settings.keepalive_interval,
        settings.keepalive_interval,
    );
    keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let code = 'writing: loop {
        let messages = tokio::select! {
            biased;
            () = closing.cancelled() => break close_code::AWAY,
            // Before the queue, which output that keeps arriving faster than the page takes it
            // never leaves empty.
            _ = keepalive.tick() => [
                Some(ws::Message::Ping(Bytes::new())),
                Some(page_message(Outgoing::Frame(ServerFrame::Alive))),
            ],
            item = queue.next() => match item {
                Some(item) => [Some(page_message(item)), None],
                None => break close_code::NORMAL,
            },
        };
        for message in messages.into_iter().flatten() {
            tokio::select! {
                biased;
                () = closing.cancelled() => break 'writing close_code::AWAY,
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
        connection: u64,
        key_input_interval: Duration,
    ) -> Self {
        Self {
            app,
            identity: identity_fields(target, remote, connection),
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

/// The session's id, unless the page opened the terminal by name, the session host's name, the
/// page's address, when it is known, and the number of the page connection.
fn identity_fields(
    target: &Target,
    remote: Option<IpAddr>,
    connection: u64,
) -> Vec<(&'static str, Value)> {
    let mut fields = Vec::new();
    if let Some(session) = &target.session {
        fields.push(("session", session.as_str().into()));
    }
    fields.push(("name", target.name.as_str().into()));
    if let Some(remote) = remote {
        fields.push(("remote", remote_text(remote).into()));
    }
    fields.push(("connection", connection.into()));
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::net::Ipv6Addr;
    use std::task::{Context, Poll};

    use board_core::config::{Config, PushSettings, StartSettings, UsageSettings};
    use board_core::listen::ListenAddresses;
    use board_session_host::protocol::{Hello, SessionInfo, SessionLocation};
    use futures_util::FutureExt;
    use tokio::net::{UnixListener, UnixStream};
    use tokio::sync::mpsc;
    use tokio::time::timeout;
    use tokio_util::sync::PollSender;

    use super::*;
    use crate::name_check::NameCheckSettings;
    use crate::prompt_turns::PromptTurns;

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
            Message::ConfirmHandled,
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
            Some(PageRequest::Size(SizeRequest::Take(Size {
                cols: 100,
                rows: 30
            })))
        );
    }

    #[test]
    fn a_release_frame_gives_the_size_up() {
        assert_eq!(
            page_request(ws::Message::Text(r#"{"type":"release"}"#.into())),
            Some(PageRequest::Size(SizeRequest::Release))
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

    /// The prompt as a page without other company has it.
    fn prompt() -> Arc<PagePrompt> {
        Arc::new(PromptTurns::default().page(&target().name))
    }

    /// The identity `session_info` announces.
    const IDENTITY: HostIdentity = HostIdentity {
        session_host_pid: 4240,
        program_pid: 4242,
    };

    /// The identity of a later session host under the same name.
    const ANOTHER_IDENTITY: HostIdentity = HostIdentity {
        session_host_pid: 5240,
        program_pid: 5242,
    };

    /// The session information of a session host that takes no deliveries and confirms nothing.
    fn session_info() -> Message {
        described(false)
    }

    /// The session information of a session host that confirms what it handled.
    fn confirming_session_info() -> Message {
        described(true)
    }

    fn described(takes_deliveries: bool) -> Message {
        Message::SessionInfo(SessionInfo {
            name: "work".to_owned(),
            location: SessionLocation::Host,
            directory: "/home/user/code".to_owned(),
            program_pid: 4242,
            session_host_pids: vec![4240, 1],
            size: SIZE,
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries,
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
        let joined = timeout(SOON, join(connection, None, queue.clone(), prompt()))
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

        let joined = timeout(SOON, join(connection, None, queue.clone(), prompt()))
            .await
            .unwrap();

        assert_eq!(joined.err(), Some(NotJoined::Failed));
    }

    #[tokio::test]
    async fn the_expected_session_host_is_joined() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (connection, mut host) = connection();
        send(&mut host, session_info()).await;

        let joined = timeout(
            SOON,
            join(connection, Some(IDENTITY), queue.clone(), prompt()),
        )
        .await
        .unwrap();

        assert!(joined.is_ok());
        assert_eq!(received(&mut host).await, Some(Message::Join));
        assert_eq!(queued(&queue).await, Outgoing::Frame(ServerFrame::Reset));
    }

    #[tokio::test]
    async fn another_session_host_than_the_expected_one_is_left_without_joining() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (connection, mut host) = connection();
        send(&mut host, session_info()).await;

        let joined = timeout(
            SOON,
            join(connection, Some(ANOTHER_IDENTITY), queue.clone(), prompt()),
        )
        .await
        .unwrap();

        assert_eq!(joined.err(), Some(NotJoined::AnotherSessionHost));
        assert_eq!(received(&mut host).await, None);
        queue.close();
        assert_eq!(timeout(SOON, queue.next()).await.unwrap(), None);
    }

    #[tokio::test]
    async fn the_reader_stops_at_the_exit_with_its_code() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;
        send(&mut host, Message::Output(b"bye".to_vec())).await;
        send(&mut host, Message::Exit { exit_code: 2 }).await;

        let departure = timeout(SOON, joined.reader).await.unwrap().unwrap();

        assert!(matches!(departure, Departure::Exited(2)));
        assert_eq!(queued(&queue).await, Outgoing::Frame(ServerFrame::Reset));
        assert_eq!(queued(&queue).await, Outgoing::Bytes(b"bye".to_vec()));
    }

    #[tokio::test]
    async fn a_connection_that_ends_without_an_exit_is_lost() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, host) = joined(&queue).await;
        drop(host);

        let departure = timeout(SOON, joined.reader).await.unwrap().unwrap();

        assert!(matches!(departure, Departure::Lost));
    }

    #[tokio::test]
    async fn a_page_that_falls_behind_empties_its_queue_and_the_reader_stops() {
        let queue = PageQueue::new(1000);
        let (joined, mut host) = joined(&queue).await;
        send(&mut host, Message::Output(vec![b'x'; 900])).await;
        send(&mut host, Message::Output(vec![b'y'; 100])).await;

        let departure = timeout(SOON, joined.reader).await.unwrap().unwrap();

        assert!(matches!(departure, Departure::Overflowed(_)));
        queue.close();
        assert_eq!(timeout(SOON, queue.next()).await.unwrap(), None);
    }

    #[tokio::test]
    async fn closing_the_connection_closes_it_for_the_session_host() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;

        joined.close(HOST_CLOSE_TIMEOUT).await;

        assert_eq!(received(&mut host).await, None);
    }

    #[tokio::test]
    async fn input_messages_and_sizes_reach_the_session_host_unchanged() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;

        joined
            .writer
            .pass_on(PageRequest::Input(b"\x1b[A".to_vec()));
        joined
            .writer
            .pass_on(PageRequest::Message(" two\nlines ".into()));
        joined
            .writer
            .pass_on(PageRequest::Size(SizeRequest::Take(SIZE)));
        tokio::task::yield_now().await;
        joined
            .writer
            .pass_on(PageRequest::Size(SizeRequest::Release));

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
        assert_eq!(received(&mut host).await, Some(Message::ReleaseSize));
    }

    #[tokio::test]
    async fn input_longer_than_one_frame_is_passed_on_in_frames() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;
        let input: Vec<u8> = (0..=u8::MAX)
            .cycle()
            .take(protocol::MAX_PAYLOAD + 10)
            .collect();

        joined.writer.pass_on(PageRequest::Input(input.clone()));

        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(input[..protocol::MAX_PAYLOAD].to_vec()))
        );
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(input[protocol::MAX_PAYLOAD..].to_vec()))
        );
    }

    /// Input that fills the connection while the session host end does not read: more than the
    /// socket holds, less than the outbox limit.
    fn filler() -> Vec<Vec<u8>> {
        (0..12u8).map(|n| vec![n; 64 * 1024]).collect()
    }

    /// Reads `filler` from the session host end, in order.
    async fn read_filler(host: &mut UnixStream, filler: Vec<Vec<u8>>) {
        for chunk in filler {
            assert_eq!(received(host).await, Some(Message::Input(chunk)));
        }
    }

    /// Passes `filler` on and waits until the writer can write no more of it.
    async fn fill(joined: &Joined, filler: &[Vec<u8>]) {
        for chunk in filler {
            joined.writer.pass_on(PageRequest::Input(chunk.clone()));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!joined.writer.pending.state().outbox.is_empty());
    }

    #[tokio::test]
    async fn size_requests_held_behind_a_session_host_that_does_not_read_pass_on_only_the_latest() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;
        let filler = filler();
        fill(&joined, &filler).await;

        for request in [
            PageRequest::Size(SizeRequest::Take(SIZE)),
            PageRequest::Input(b"x".to_vec()),
            PageRequest::Size(SizeRequest::Take(Size {
                cols: 200,
                rows: 60,
            })),
            PageRequest::Size(SizeRequest::Release),
            PageRequest::Input(b"y".to_vec()),
        ] {
            joined.writer.pass_on(request);
            tokio::task::yield_now().await;
        }

        read_filler(&mut host, filler).await;
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"x".to_vec()))
        );
        assert_eq!(received(&mut host).await, Some(Message::ReleaseSize));
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"y".to_vec()))
        );
        joined.close(HOST_CLOSE_TIMEOUT).await;
        assert_eq!(received(&mut host).await, None);
    }

    #[tokio::test]
    async fn a_release_the_page_sends_before_closing_reaches_the_session_host() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;
        let filler = filler();
        fill(&joined, &filler).await;

        joined
            .writer
            .pass_on(PageRequest::Size(SizeRequest::Release));
        let closing = tokio::spawn(joined.close(SOON));

        read_filler(&mut host, filler).await;
        assert_eq!(received(&mut host).await, Some(Message::ReleaseSize));
        assert_eq!(received(&mut host).await, None);
        timeout(SOON, closing).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn closing_with_nothing_waiting_does_not_wait_for_the_session_host() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;

        timeout(Duration::from_millis(100), joined.close(SOON))
            .await
            .unwrap();

        assert_eq!(received(&mut host).await, None);
    }

    #[tokio::test]
    async fn a_session_host_that_ignores_release_keeps_working() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;

        joined
            .writer
            .pass_on(PageRequest::Size(SizeRequest::Release));
        joined.writer.pass_on(PageRequest::Input(b"a".to_vec()));
        assert_eq!(received(&mut host).await, Some(Message::ReleaseSize));
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"a".to_vec()))
        );
        joined.writer.pass_on(PageRequest::Input(b"b".to_vec()));
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"b".to_vec()))
        );

        let more = timeout(
            Duration::from_millis(200),
            protocol::read_message(&mut host),
        )
        .await;
        assert!(more.is_err(), "the relay sent more: {more:?}");
        assert!(!joined.reader.is_finished());
    }

    #[tokio::test]
    async fn a_size_request_sent_while_joining_is_passed_on_after_the_join() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (connection, mut session_host) = connection();
        let mut host =
            Host::joining(join(connection, None, queue.clone(), prompt()).map(Result::ok));

        host.pass_on(PageRequest::Size(SizeRequest::Take(SIZE)));
        host.pass_on(PageRequest::Input(b"dropped".to_vec()));
        host.pass_on(PageRequest::Message("dropped".into()));
        host.pass_on(PageRequest::Size(SizeRequest::Release));
        send(&mut session_host, session_info()).await;

        assert!(matches!(
            timeout(SOON, host.changed()).await.unwrap(),
            Change::Joined
        ));
        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        assert_eq!(
            received(&mut session_host).await,
            Some(Message::ReleaseSize)
        );
        host.close(HOST_CLOSE_TIMEOUT).await;
        assert_eq!(received(&mut session_host).await, None);
    }

    #[tokio::test]
    async fn a_size_request_still_waiting_when_the_connection_is_lost_is_passed_on_after_joining_again()
     {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, lost) = joined(&queue).await;
        fill(&joined, &filler()).await;
        joined
            .writer
            .pass_on(PageRequest::Size(SizeRequest::Take(SIZE)));
        joined
            .writer
            .pass_on(PageRequest::Input(b"dropped".to_vec()));
        let mut host = Host::Joined(joined);
        drop(lost);

        assert!(matches!(
            timeout(SOON, host.changed()).await.unwrap(),
            Change::Departed(Departure::Lost)
        ));
        let (connection, mut session_host) = connection();
        host.join_again(join(connection, None, queue.clone(), prompt()).map(Result::ok));
        send(&mut session_host, session_info()).await;

        assert!(matches!(
            timeout(SOON, host.changed()).await.unwrap(),
            Change::Joined
        ));
        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        assert_eq!(
            received(&mut session_host).await,
            Some(Message::TakeSize(SIZE))
        );
        host.close(HOST_CLOSE_TIMEOUT).await;
        assert_eq!(received(&mut session_host).await, None);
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
            look_again(
                Arc::new(target),
                PageQueue::new(PAGE_QUEUE_BYTES),
                prompt(),
                settings,
            ),
        )
        .await
        .unwrap();

        assert!(joined.is_none());
    }

    /// The relay's end of a stand-in page: what the test sends arrives as the page's frames, and
    /// what the relay sends waits in a channel of limited capacity until the test takes it.
    struct StandInPage {
        frames: mpsc::Receiver<Result<ws::Message, axum::Error>>,
        sent: PollSender<ws::Message>,
    }

    /// The test's end of a stand-in page.
    struct PageHandle {
        frames: mpsc::Sender<Result<ws::Message, axum::Error>>,
        sent: mpsc::Receiver<ws::Message>,
        answers_pings: bool,
    }

    impl StandInPage {
        fn new(capacity: usize) -> (Self, PageHandle) {
            let (frames_in, frames) = mpsc::channel(capacity);
            let (sent_in, sent) = mpsc::channel(capacity);
            let page = Self {
                frames,
                sent: PollSender::new(sent_in),
            };
            let handle = PageHandle {
                frames: frames_in,
                sent,
                answers_pings: false,
            };
            (page, handle)
        }
    }

    impl Stream for StandInPage {
        type Item = Result<ws::Message, axum::Error>;

        fn poll_next(
            mut self: Pin<&mut Self>,
            context: &mut Context<'_>,
        ) -> Poll<Option<Self::Item>> {
            self.frames.poll_recv(context)
        }
    }

    impl Sink<ws::Message> for StandInPage {
        type Error = axum::Error;

        fn poll_ready(
            mut self: Pin<&mut Self>,
            context: &mut Context<'_>,
        ) -> Poll<Result<(), Self::Error>> {
            self.sent.poll_reserve(context).map_err(axum::Error::new)
        }

        fn start_send(mut self: Pin<&mut Self>, message: ws::Message) -> Result<(), Self::Error> {
            self.sent.send_item(message).map_err(axum::Error::new)
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
            Poll::Ready(Ok(()))
        }

        fn poll_close(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Result<(), Self::Error>> {
            self.sent.close();
            Poll::Ready(Ok(()))
        }
    }

    impl PageHandle {
        /// Makes the page answer every Ping it takes with a Pong, as a browser does.
        fn answering_pings(mut self) -> Self {
            self.answers_pings = true;
            self
        }

        async fn send(&self, frame: ws::Message) {
            timeout(SOON, self.frames.send(Ok(frame)))
                .await
                .unwrap()
                .unwrap();
        }

        /// Takes the next frame the relay sent, or `None` once the relay closed the page.
        async fn take(&mut self) -> Option<ws::Message> {
            let frame = timeout(SOON, self.sent.recv()).await.unwrap()?;
            if self.answers_pings && matches!(frame, ws::Message::Ping(_)) {
                self.send(ws::Message::Pong(Bytes::new())).await;
            }
            Some(frame)
        }

        /// How many frames the page sent that the relay has not read yet.
        fn unread(&self) -> usize {
            self.frames.max_capacity() - self.frames.capacity()
        }

        /// Takes frames until `wanted` comes, which it returns.
        async fn take_until(&mut self, wanted: &ws::Message) {
            while let Some(frame) = self.take().await {
                if frame == *wanted {
                    return;
                }
            }
            panic!("the page was closed before it was sent {wanted:?}");
        }
    }

    /// An `AppState` writing under a temporary state directory, which lives as long as the guard.
    fn app() -> (tempfile::TempDir, Arc<AppState>) {
        let state = tempfile::tempdir().unwrap();
        let config = Config {
            state_dir: state.path().to_owned(),
            port: 7433,
            projects_dir: state.path().join("projects"),
            deploy_owners: BTreeSet::new(),
            listen: ListenAddresses::default(),
            control_sockets: None,
            search_path: None,
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(Some(state.path().join("private"))),
            usage: UsageSettings::defaults(),
        };
        let app = Arc::new(AppState::new(
            config,
            CancellationToken::new(),
            NameCheckSettings::default(),
        ));
        (state, app)
    }

    /// Runs a relay between `page` and `host` on its own task, which ends with the relay.
    fn spawn_relay(
        app: Arc<AppState>,
        target: Target,
        settings: Settings,
        page: StandInPage,
        host: Connection,
    ) -> JoinHandle<()> {
        let closing = app.shutdown.clone();
        tokio::spawn(Relay::new(app, target, None, 1, settings, closing).run(page, host))
    }

    #[tokio::test]
    async fn the_loop_relays_input_and_output_until_the_page_closes() {
        let (_state, app) = app();
        let settings = Settings {
            keepalive_interval: Duration::from_millis(100),
            page_silence_limit: Duration::from_secs(2),
            ..Settings::default()
        };
        let (page, page_handle) = StandInPage::new(4);
        let mut page_handle = page_handle.answering_pings();
        let (connection, mut host) = connection();
        send(&mut host, session_info()).await;

        let relay = spawn_relay(app, target(), settings, page, connection);

        assert_eq!(received(&mut host).await, Some(Message::Join));
        page_handle
            .send(ws::Message::Binary(Bytes::from_static(b"ls\r")))
            .await;
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"ls\r".to_vec()))
        );
        send(&mut host, Message::Output(b"output".to_vec())).await;
        page_handle
            .take_until(&ws::Message::Binary(Bytes::from_static(b"output")))
            .await;
        // The keepalive's Ping is answered, so the page is not silent for longer than the limit.
        page_handle
            .take_until(&ws::Message::Ping(Bytes::new()))
            .await;
        assert!(!relay.is_finished());

        page_handle.send(ws::Message::Close(None)).await;

        timeout(SOON, relay).await.unwrap().unwrap();
        assert_eq!(received(&mut host).await, None);
    }

    /// Settings under which a second look for a session host never comes within a test.
    fn without_second_look() -> Settings {
        Settings {
            lookup_interval: Duration::from_secs(3600),
            ..Settings::default()
        }
    }

    /// Checks that the page is told the session ended, without an exit code, and is then closed
    /// normally.
    async fn assert_ended_without_exit_code(page: &mut PageHandle) {
        page.take_until(&ws::Message::Text(r#"{"type":"ended"}"#.into()))
            .await;
        assert!(matches!(
            page.take().await,
            Some(ws::Message::Close(Some(CloseFrame {
                code: close_code::NORMAL,
                ..
            })))
        ));
    }

    #[tokio::test]
    async fn a_page_by_name_that_meets_another_session_host_is_told_the_session_ended() {
        let (_state, app) = app();
        let (page, mut page_handle) = StandInPage::new(4);
        let (connection, mut host) = connection();
        send(&mut host, session_info()).await;
        let target = Target {
            identity: Some(ANOTHER_IDENTITY),
            ..target_by_name()
        };

        let relay = spawn_relay(app, target, without_second_look(), page, connection);

        assert_ended_without_exit_code(&mut page_handle).await;
        assert_eq!(received(&mut host).await, None);
        timeout(SOON, relay).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_page_by_name_does_not_move_to_a_later_session_host_of_the_same_name() {
        let runtime_dir = tempfile::tempdir().unwrap();
        let directory = SocketDirectory::new(runtime_dir.path().to_owned());
        let (_state, app) = app();
        let (page, mut page_handle) = StandInPage::new(4);
        let (connection, mut host) = connection();
        let target = Target {
            directory: directory.clone(),
            ..target_by_name()
        };
        let later = UnixListener::bind(directory.socket_path(&target.name)).unwrap();
        send(&mut host, session_info()).await;
        let relay = spawn_relay(app, target, without_second_look(), page, connection);
        assert_eq!(received(&mut host).await, Some(Message::Join));

        drop(host);
        let (mut later_host, _) = timeout(SOON, later.accept()).await.unwrap().unwrap();
        protocol::accept(&mut later_host, &Hello::new(Role::SessionHost))
            .await
            .unwrap();
        let Message::SessionInfo(info) = session_info() else {
            unreachable!("the session information is one");
        };
        let info = SessionInfo {
            program_pid: ANOTHER_IDENTITY.program_pid,
            session_host_pids: vec![ANOTHER_IDENTITY.session_host_pid, 1],
            ..info
        };
        send(&mut later_host, Message::SessionInfo(info)).await;

        assert_ended_without_exit_code(&mut page_handle).await;
        assert_eq!(received(&mut later_host).await, None);
        timeout(SOON, relay).await.unwrap().unwrap();
    }

    const KEEPALIVE: Duration = Duration::from_millis(100);
    const LIMIT: Duration = Duration::from_millis(500);
    /// How much later than due the loop may notice a timer on a loaded machine.
    const MARGIN: Duration = Duration::from_secs(1);

    fn short_timings() -> Settings {
        Settings {
            keepalive_interval: KEEPALIVE,
            page_silence_limit: LIMIT,
            ..Settings::default()
        }
    }

    /// A relay running between a stand-in page and a session host it joined.
    struct Running {
        _state: tempfile::TempDir,
        app: Arc<AppState>,
        relay: JoinHandle<()>,
        page: PageHandle,
        host: UnixStream,
    }

    async fn start(settings: Settings, page_capacity: usize) -> Running {
        start_with(session_info(), settings, page_capacity).await
    }

    /// Like [`start`], with a session host that confirms what it handled.
    async fn start_confirming() -> Running {
        start_with(confirming_session_info(), Settings::default(), 4).await
    }

    async fn start_with(info: Message, settings: Settings, page_capacity: usize) -> Running {
        let (state, app) = app();
        let (page, page_handle) = StandInPage::new(page_capacity);
        let (connection, mut host) = connection();
        send(&mut host, info).await;
        let relay = spawn_relay(Arc::clone(&app), target(), settings, page, connection);
        assert_eq!(received(&mut host).await, Some(Message::Join));
        Running {
            _state: state,
            app,
            relay,
            page: page_handle,
            host,
        }
    }

    const HOLD: &str = r#"{"type":"holdPrompt"}"#;
    const RELEASE: &str = r#"{"type":"releasePrompt"}"#;
    /// How long a test waits to see that something does not happen.
    const QUIET: Duration = Duration::from_millis(200);

    fn input(bytes: &'static [u8]) -> ws::Message {
        ws::Message::Binary(Bytes::from_static(bytes))
    }

    async fn assert_nothing_received(host: &mut UnixStream) {
        let received = timeout(QUIET, protocol::read_message(host)).await;
        assert!(received.is_err(), "the relay wrote {received:?}");
    }

    /// Whether a delivery to the relay's session gets its turn, which it gives back, in `within`.
    async fn may_deliver(app: &AppState, within: Duration) -> bool {
        timeout(within, app.prompt_turns.deliver(&target().name))
            .await
            .is_ok()
    }

    #[tokio::test]
    async fn a_page_that_asks_to_hold_the_prompt_during_a_delivery_is_kept_in_order_until_its_turn()
    {
        let mut running = start(Settings::default(), 4).await;
        let delivery = running.app.prompt_turns.deliver(&target().name).await;
        running.page.send(input(b"before")).await;
        running.page.send(ws::Message::Text(HOLD.into())).await;
        running.page.send(input(b"path")).await;
        running
            .page
            .send(ws::Message::Text(
                r#"{"type":"message","text":"look"}"#.into(),
            ))
            .await;

        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"before".to_vec()))
        );
        assert_nothing_received(&mut running.host).await;
        send(&mut running.host, Message::Output(b"output".to_vec())).await;
        running.page.take_until(&input(b"output")).await;
        drop(delivery);

        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"path".to_vec()))
        );
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Message {
                text: "look".into()
            })
        );
        assert!(!may_deliver(&running.app, QUIET).await);
    }

    #[tokio::test]
    async fn a_session_host_that_confirms_nothing_is_not_asked_and_the_prompt_is_given_back_at_once()
     {
        let mut running = start(Settings::default(), 4).await;
        running.page.send(ws::Message::Text(HOLD.into())).await;
        running.page.send(input(b"path")).await;
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"path".to_vec()))
        );
        assert!(!may_deliver(&running.app, QUIET).await);

        running.page.send(ws::Message::Text(RELEASE.into())).await;

        assert!(may_deliver(&running.app, SOON).await);
        running.page.send(input(b"later")).await;
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"later".to_vec()))
        );
    }

    /// Lets the page hold the prompt, send input and give the prompt back, and takes all of it
    /// from the session host's end, up to the request to confirm.
    async fn hold_and_release(running: &mut Running) {
        running.page.send(ws::Message::Text(HOLD.into())).await;
        running.page.send(input(b"path")).await;
        running.page.send(ws::Message::Text(RELEASE.into())).await;
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"path".to_vec()))
        );
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::ConfirmHandled)
        );
    }

    #[tokio::test]
    async fn a_page_holds_the_prompt_until_what_it_sent_before_the_release_is_handled() {
        let mut running = start_confirming().await;
        hold_and_release(&mut running).await;
        assert!(!may_deliver(&running.app, QUIET).await);

        // What the page sends meanwhile goes on.
        running.page.send(input(b"later")).await;
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"later".to_vec()))
        );
        assert!(!may_deliver(&running.app, QUIET).await);
        send(&mut running.host, Message::Handled).await;

        assert!(may_deliver(&running.app, SOON).await);
    }

    #[tokio::test]
    async fn a_reply_ends_no_hold_that_is_newer_than_its_release() {
        let mut running = start_confirming().await;
        hold_and_release(&mut running).await;
        hold_and_release(&mut running).await;

        send(&mut running.host, Message::Handled).await;
        assert!(!may_deliver(&running.app, QUIET).await);

        send(&mut running.host, Message::Handled).await;
        assert!(may_deliver(&running.app, SOON).await);
    }

    #[tokio::test]
    async fn a_reply_after_the_page_holds_the_prompt_again_leaves_the_hold() {
        let mut running = start_confirming().await;
        hold_and_release(&mut running).await;
        running.page.send(ws::Message::Text(HOLD.into())).await;
        running.page.send(input(b"again")).await;
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"again".to_vec()))
        );

        send(&mut running.host, Message::Handled).await;

        assert!(!may_deliver(&running.app, QUIET).await);
    }

    #[tokio::test]
    async fn a_page_that_closes_before_the_reply_gives_the_prompt_back() {
        let mut running = start_confirming().await;
        hold_and_release(&mut running).await;
        assert!(!may_deliver(&running.app, QUIET).await);

        drop(running.page);

        assert!(may_deliver(&running.app, SOON).await);
        timeout(SOON, running.relay).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_release_without_a_reply_takes_effect_when_the_hold_reaches_its_limit() {
        let turns = PromptTurns::default();
        let name = target().name;
        let page = Arc::new(turns.page(&name));
        let (connection, mut session_host) = connection();
        send(&mut session_host, confirming_session_info()).await;
        let joined = join(connection, None, PageQueue::new(PAGE_QUEUE_BYTES), page)
            .await
            .unwrap();
        joined.writer.pass_on(PageRequest::Turn(TurnRequest::Hold));
        joined
            .writer
            .pass_on(PageRequest::Turn(TurnRequest::Release));
        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        assert_eq!(
            received(&mut session_host).await,
            Some(Message::ConfirmHandled)
        );
        tokio::time::pause();
        let asked = Instant::now();

        let _turn = turns.deliver(&name).await;

        let waited = asked.elapsed();
        assert!(waited > Duration::from_secs(110), "{waited:?}");
        assert!(waited <= Duration::from_secs(121), "{waited:?}");
    }

    /// Loses a connection whose session host has not confirmed the page's release, and gives the
    /// prompts, the page's place at them and the relay's end.
    async fn lost_before_the_reply(queue: &PageQueue) -> (PromptTurns, Arc<PagePrompt>, Host) {
        let turns = PromptTurns::default();
        let page = Arc::new(turns.page(&target().name));
        let (connection, mut session_host) = connection();
        send(&mut session_host, confirming_session_info()).await;
        let joined = join(connection, None, queue.clone(), Arc::clone(&page))
            .await
            .unwrap();
        joined.writer.pass_on(PageRequest::Turn(TurnRequest::Hold));
        joined
            .writer
            .pass_on(PageRequest::Turn(TurnRequest::Release));
        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        assert_eq!(
            received(&mut session_host).await,
            Some(Message::ConfirmHandled)
        );
        drop(session_host);
        let mut host = Host::Joined(joined);
        assert!(matches!(
            timeout(SOON, host.changed()).await.unwrap(),
            Change::Departed(Departure::Lost)
        ));
        (turns, page, host)
    }

    #[tokio::test]
    async fn a_release_that_lost_its_connection_is_confirmed_on_the_next_one() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (turns, page, mut host) = lost_before_the_reply(&queue).await;
        let name = target().name;
        let (connection, mut session_host) = connection();
        host.join_again(join(connection, None, queue, page).map(Result::ok));
        assert!(timeout(QUIET, turns.deliver(&name)).await.is_err());

        send(&mut session_host, confirming_session_info()).await;
        timeout(SOON, host.changed()).await.unwrap();

        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        assert_eq!(
            received(&mut session_host).await,
            Some(Message::ConfirmHandled)
        );
        assert!(timeout(QUIET, turns.deliver(&name)).await.is_err());
        send(&mut session_host, Message::Handled).await;
        assert!(timeout(SOON, turns.deliver(&name)).await.is_ok());
    }

    #[tokio::test]
    async fn a_hold_asked_for_while_joining_again_outlives_the_release_that_lost_its_connection() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (turns, page, mut host) = lost_before_the_reply(&queue).await;
        let (connection, mut session_host) = connection();
        host.join_again(join(connection, None, queue, page).map(Result::ok));

        host.pass_on(PageRequest::Turn(TurnRequest::Hold));
        send(&mut session_host, confirming_session_info()).await;
        timeout(SOON, host.changed()).await.unwrap();

        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        assert_nothing_received(&mut session_host).await;
        let delivery = timeout(QUIET, turns.deliver(&target().name)).await;
        assert!(delivery.is_err());
    }

    #[tokio::test]
    async fn a_connection_the_page_fell_behind_on_is_left_once_the_session_host_closes_it() {
        let (ours, mut session_host) = UnixStream::pair().unwrap();
        let (reader, writer) = ours.into_split();
        drop(writer);
        let mut leaving = tokio::spawn(until_handled(reader, SOON));
        send(&mut session_host, Message::Output(vec![b'x'; 900])).await;
        assert!(timeout(QUIET, &mut leaving).await.is_err());

        drop(session_host);

        timeout(QUIET, leaving).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_session_host_that_does_not_close_the_connection_is_joined_again_all_the_same() {
        let (ours, _session_host) = UnixStream::pair().unwrap();
        let (reader, _writer) = ours.into_split();

        timeout(SOON, until_handled(reader, QUIET)).await.unwrap();
    }

    #[tokio::test]
    async fn a_page_that_closes_gives_the_prompt_back() {
        let mut running = start(Settings::default(), 4).await;
        running.page.send(ws::Message::Text(HOLD.into())).await;
        running.page.send(input(b"path")).await;
        received(&mut running.host).await;
        assert!(!may_deliver(&running.app, QUIET).await);

        drop(running.page);

        assert!(may_deliver(&running.app, SOON).await);
        timeout(SOON, running.relay).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_page_keeps_its_place_at_the_prompt_when_the_session_is_joined_again() {
        let turns = PromptTurns::default();
        let name = target().name;
        let delivery = turns.deliver(&name).await;
        let page = Arc::new(turns.page(&name));
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let mut host = Host::Ended;
        for asks in [true, false] {
            // The hold is asked for while joining, and still waits for the delivery both times
            // the connection is lost.
            let (connection, mut session_host) = connection();
            host.join_again(
                join(connection, None, queue.clone(), Arc::clone(&page)).map(Result::ok),
            );
            if asks {
                host.pass_on(PageRequest::Turn(TurnRequest::Hold));
            }
            send(&mut session_host, session_info()).await;
            assert!(matches!(
                timeout(SOON, host.changed()).await.unwrap(),
                Change::Joined
            ));
            tokio::task::yield_now().await;
            drop(session_host);
            assert!(matches!(
                timeout(SOON, host.changed()).await.unwrap(),
                Change::Departed(Departure::Lost)
            ));
        }
        let (connection, mut session_host) = connection();
        host.join_again(join(connection, None, queue, page).map(Result::ok));
        send(&mut session_host, session_info()).await;
        timeout(SOON, host.changed()).await.unwrap();
        host.pass_on(PageRequest::Input(b"path".to_vec()));
        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        assert_nothing_received(&mut session_host).await;

        drop(delivery);

        assert_eq!(
            received(&mut session_host).await,
            Some(Message::Input(b"path".to_vec()))
        );
        assert!(timeout(QUIET, turns.deliver(&name)).await.is_err());
    }

    /// Makes the session host send output every millisecond, faster than a page that takes a
    /// frame every few milliseconds, until the task is aborted.
    fn keep_sending_output(mut host: UnixStream) -> JoinHandle<()> {
        tokio::spawn(async move {
            loop {
                send(&mut host, Message::Output(vec![b'x'; 256])).await;
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    }

    /// Takes frames for `duration`, one every few milliseconds, and returns when each Ping came.
    async fn take_slowly(page: &mut PageHandle, duration: Duration) -> Vec<Instant> {
        let until = Instant::now() + duration;
        let mut pings = Vec::new();
        while Instant::now() < until {
            let frame = page.take().await.expect("the relay closed the page");
            if matches!(frame, ws::Message::Ping(_)) {
                pings.push(Instant::now());
            }
            tokio::time::sleep(Duration::from_millis(4)).await;
        }
        pings
    }

    /// Input from the page that the outbox cannot hold while the session host does not read, with
    /// some left over in the page's frames.
    fn more_input_than_the_outbox_holds() -> Vec<Vec<u8>> {
        (0..40u8).map(|n| vec![n; 64 * 1024]).collect()
    }

    async fn send_input(page: &PageHandle, input: &[Vec<u8>]) {
        for chunk in input {
            page.send(ws::Message::Binary(chunk.clone().into())).await;
        }
    }

    #[tokio::test]
    async fn a_page_that_sends_nothing_is_dropped_once_the_limit_passed() {
        let started = Instant::now();
        let Running {
            _state,
            relay,
            mut host,
            page: _page,
            ..
        } = start(short_timings(), 1).await;

        timeout(LIMIT + MARGIN, relay).await.unwrap().unwrap();

        assert!(
            started.elapsed() >= LIMIT,
            "dropped after {:?}",
            started.elapsed()
        );
        assert_eq!(received(&mut host).await, None);
    }

    #[tokio::test]
    async fn a_slow_page_that_answers_pings_is_kept_while_output_keeps_coming() {
        let Running {
            _state,
            relay,
            page,
            host,
            ..
        } = start(short_timings(), 2).await;
        let mut page = page.answering_pings();
        let output = keep_sending_output(host);

        let started = Instant::now();
        let pings = take_slowly(&mut page, LIMIT * 5).await;
        let ended = Instant::now();
        output.abort();

        assert!(!relay.is_finished());
        let gaps: Vec<Duration> = std::iter::once(started)
            .chain(pings.iter().copied())
            .chain(std::iter::once(ended))
            .collect::<Vec<_>>()
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        assert!(
            gaps.iter().all(|gap| *gap < LIMIT),
            "{} Pings, gaps {gaps:?}",
            pings.len()
        );
    }

    #[tokio::test]
    async fn keepalives_go_out_while_output_waits_for_the_page() {
        let settings = Settings {
            page_silence_limit: Duration::from_secs(60),
            ..short_timings()
        };
        let Running {
            _state,
            relay: _relay,
            mut page,
            host,
            ..
        } = start(settings, 2).await;
        let output = keep_sending_output(host);

        let pings = take_slowly(&mut page, KEEPALIVE * 12).await;
        output.abort();

        assert!(pings.len() >= 6, "{} Pings", pings.len());
    }

    #[tokio::test]
    async fn a_page_that_answers_pings_is_kept_while_the_session_host_does_not_read() {
        let Running {
            _state,
            relay,
            page,
            mut host,
            ..
        } = start(short_timings(), 64).await;
        let mut page = page.answering_pings();
        let input = more_input_than_the_outbox_holds();
        send_input(&page, &input).await;

        take_slowly(&mut page, LIMIT * 4).await;

        assert!(page.unread() > 0, "the relay kept reading the page");
        assert!(!relay.is_finished());
        read_filler(&mut host, input).await;
        page.send(ws::Message::Binary(Bytes::from_static(b"later")))
            .await;
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"later".to_vec()))
        );
        send(&mut host, Message::Output(b"after".to_vec())).await;
        page.take_until(&ws::Message::Binary(Bytes::from_static(b"after")))
            .await;
        assert!(!relay.is_finished());
    }

    #[tokio::test]
    async fn a_page_silent_after_a_pause_is_dropped_a_full_limit_after_reading_resumed() {
        let Running {
            _state,
            relay,
            page,
            mut host,
            ..
        } = start(short_timings(), 64).await;
        let input = more_input_than_the_outbox_holds();
        send_input(&page, &input).await;

        tokio::time::sleep(LIMIT * 3).await;
        assert!(page.unread() > 0, "the relay kept reading the page");
        assert!(!relay.is_finished());
        let resumed = Instant::now();
        read_filler(&mut host, input).await;

        timeout(LIMIT + MARGIN, relay).await.unwrap().unwrap();
        assert!(
            resumed.elapsed() >= LIMIT,
            "dropped {:?} after reading resumed",
            resumed.elapsed()
        );
    }

    /// How a page goes.
    #[derive(Debug, Clone, Copy)]
    enum Going {
        /// It stops answering.
        Silent,
        /// It sends a close frame.
        Closing,
    }

    /// What a session host that reads late met on its connection to a page that went.
    #[derive(Debug)]
    struct LateReading {
        input: Vec<Vec<u8>>,
        /// How long after the page went a write of output failed, if one did before the end of the
        /// input was read.
        output_failed_after: Option<Duration>,
    }

    /// Writes output every millisecond until that fails, and gives when it did.
    async fn write_output_until_it_fails(mut host: OwnedWriteHalf) -> Instant {
        let output = Message::Output(vec![b'x'; 256]);
        while protocol::write_message(&mut host, &output).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        Instant::now()
    }

    /// Has a page send `input` and go, and the session host read only `delay` after that, while it
    /// sends output all the time.
    async fn read_late(going: Going, input: &[Vec<u8>], delay: Duration) -> LateReading {
        let Running {
            _state,
            relay: _relay,
            page,
            host,
            ..
        } = start(short_timings(), 64).await;
        let (mut reading, writing) = host.into_split();
        let output = tokio::spawn(write_output_until_it_fails(writing));

        send_input(&page, input).await;
        match going {
            Going::Silent => tokio::time::sleep(LIMIT).await,
            Going::Closing => page.send(ws::Message::Close(None)).await,
        }
        let went = Instant::now();
        tokio::time::sleep(delay).await;

        let mut read = Vec::new();
        timeout(SOON, async {
            while let Ok(Some(message)) = protocol::read_message(&mut reading).await {
                if let Message::Input(bytes) = message {
                    read.push(bytes);
                }
            }
        })
        .await
        .expect("the input ends");
        output.abort();
        LateReading {
            input: read,
            output_failed_after: output.await.ok().map(|failed| failed - went),
        }
    }

    #[tokio::test]
    async fn input_the_relay_accepted_reaches_a_slow_session_host_after_its_page_went() {
        const DELAY: Duration = Duration::from_millis(1500);
        let sent = filler();

        let (silent, closing) = tokio::join!(
            read_late(Going::Silent, &sent, DELAY),
            read_late(Going::Closing, &sent, DELAY),
        );

        let outcomes = [(Going::Silent, silent), (Going::Closing, closing)];
        let described: Vec<String> = outcomes
            .iter()
            .map(|(going, reading)| {
                format!(
                    "{going:?}: {} of {} inputs came, output failed after {:?}",
                    reading.input.len(),
                    sent.len(),
                    reading.output_failed_after
                )
            })
            .collect();
        assert!(
            outcomes
                .iter()
                .all(|(_, reading)| reading.input == sent && reading.output_failed_after.is_none()),
            "{described:#?}"
        );
    }

    fn target() -> Target {
        Target {
            session: Some("a1b2".into()),
            name: "work".parse().unwrap(),
            directory: SocketDirectory::new("/nonexistent".into()),
            identity: None,
        }
    }

    fn target_by_name() -> Target {
        Target {
            session: None,
            identity: Some(IDENTITY),
            ..target()
        }
    }

    #[test]
    fn entries_of_a_page_by_name_hold_the_name_and_no_session() {
        let fields = identity_fields(&target_by_name(), None, 7);

        assert_eq!(
            fields,
            [
                ("name", Value::from("work")),
                ("connection", Value::from(7)),
            ]
        );
    }

    #[test]
    fn entries_name_the_session_the_session_host_the_address_and_the_page_connection() {
        let fields = identity_fields(&target(), Some(IpAddr::V6(Ipv6Addr::LOCALHOST)), 7);

        assert_eq!(
            fields,
            [
                ("session", Value::from("a1b2")),
                ("name", Value::from("work")),
                ("remote", Value::from("::1")),
                ("connection", Value::from(7)),
            ]
        );
    }

    #[test]
    fn entries_leave_out_an_unknown_address() {
        let fields = identity_fields(&target(), None, 7);

        assert_eq!(
            fields,
            [
                ("session", Value::from("a1b2")),
                ("name", Value::from("work")),
                ("connection", Value::from(7)),
            ]
        );
    }
}
