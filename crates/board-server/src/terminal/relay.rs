//! Relays one page's terminal WebSocket to one session host, as a browser viewer.
//!
//! Four parts run side by side: a task that reads from the session host and queues what the page
//! is to be shown, a task that writes that queue (and the keepalives) to the page, a task that
//! writes what the page sends to the session host, and the relay itself, which reads what the page
//! sends, hands it to that task and decides when to join the session again or end.
//!
//! When the page goes, what the relay accepted from it still goes to the session host. A session
//! host drops the input of a connection it cannot write to, but handles all of it when only the
//! writing half is closed, and then closes the connection. So the relay closes that half, reads on
//! and waits for the close.
//!
//! A page whose connection broke may have sent input just before that. The relay may learn of the
//! break first, by a write to the page that fails, so it then still reads what the page had sent,
//! within a bound in time and one in amount, before the page counts as gone.
//!
//! When the page falls so far behind that the session is joined again to show it afresh, the old
//! connection is left in the same way. What was not written to it yet, and what the page sends
//! meanwhile, goes to the new connection, and only once the session host has closed the old one.

use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{self, CloseFrame, WebSocket, close_code};
use board_session_host::Size;
use board_session_host::client::{self, ClientError, Connection};
use board_session_host::host::takes_size;
use board_session_host::protocol::{self, Message, ProtocolError, Role, SessionKind};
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
use super::outbox::{
    HostStep, OUTBOX_LIMIT_BYTES, OUTBOX_LIMIT_COUNT, Outbox, SizeAsk, SizeRequest, TurnRequest,
};
use super::queue::{Outgoing, PAGE_QUEUE_BYTES, PageQueue, Pushed};
use super::release::{Confirmations, Reply};
use super::size_arbiter::{HostFrame, SizeWish};
use super::sizes::{HostSize, PageSize, SizeAsks};
use crate::finishing::ConnectionInOrder;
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
/// How long a page that can no longer be written to is still read for what it had sent.
const UNREAD_LIMIT: Duration = Duration::from_secs(1);
/// How long the session host may still take for the page's input once the relay has to close.
const HOST_CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// How long the session host may take for the input of a page that went or fell behind, whatever its
/// progress. A page that comes back waits for the old connection for as long at most.
const FINISH_LIMIT: Duration = Duration::from_secs(60);
/// How long the session host may show no progress with the input of a page that went or fell behind.
const STALL_LIMIT: Duration = Duration::from_secs(10);
/// After how many inputs and messages the session host is asked to confirm them, which shows its
/// progress.
const MARK_INTERVAL: u32 = 32;
/// How long a request of the page about the size may stay without an answer. When nothing shows by
/// then what it came to, the page is told that, and the outcome later.
const SIZE_ANSWER_LIMIT: Duration = Duration::from_secs(3);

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
/// either ends or `closing` is cancelled, which the server's shutdown does too. After a page that
/// went, it returns only once the session host has handled the page's input, within limits. Every
/// connection and task it opens is closed and ended by the time it returns.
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

/// The timings and limits of a relay.
#[derive(Debug, Clone, Copy)]
struct Settings {
    keepalive_interval: Duration,
    page_silence_limit: Duration,
    lookup_attempts: u32,
    lookup_interval: Duration,
    key_input_event_interval: Duration,
    close_timeout: Duration,
    unread_limit: Duration,
    host_close_timeout: Duration,
    finish_limit: Duration,
    stall_limit: Duration,
    mark_interval: u32,
    size_answer_limit: Duration,
    page_queue_bytes: usize,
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
            unread_limit: UNREAD_LIMIT,
            host_close_timeout: HOST_CLOSE_TIMEOUT,
            finish_limit: FINISH_LIMIT,
            stall_limit: STALL_LIMIT,
            mark_interval: MARK_INTERVAL,
            size_answer_limit: SIZE_ANSWER_LIMIT,
            page_queue_bytes: PAGE_QUEUE_BYTES,
        }
    }
}

struct Relay {
    shared: Shared,
    events: TerminalEvents,
    size_requests: SizeRequests,
}

/// How the page asks about the size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SizeRequests {
    /// By requests of its own, as far as is known.
    Own,
    /// By saying what it wants. The arbiter makes the requests, and one of the page's own would
    /// replace what it waits for.
    Wanted {
        /// Whether it was logged that a request of the page's own was ignored.
        ignored: bool,
    },
}

/// What a relay shares with its connections to the session host, one after the other.
#[derive(Clone)]
struct Shared {
    target: Arc<Target>,
    queue: PageQueue,
    /// Outlives the connections to the session host, so that a page that holds the prompt still
    /// does after the session is joined again.
    prompt: Arc<PagePrompt>,
    /// The relay's place among those of its session host.
    order: Arc<ConnectionInOrder>,
    /// The relay's part in who has the size.
    size: Arc<PageSize>,
    closing: CancellationToken,
    /// When `closing` was first seen to be cancelled.
    closing_since: Arc<OnceLock<Instant>>,
    settings: Settings,
}

impl Shared {
    /// Completes once the session host has had its time after the relay had to close, counted from
    /// the first such wait that saw it.
    async fn stopped(&self) {
        self.closing.cancelled().await;
        let since = *self.closing_since.get_or_init(Instant::now);
        tokio::time::sleep_until(since + self.settings.host_close_timeout).await;
    }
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
        let order =
            app.finishing_connections
                .connection(&target.name, connection, settings.finish_limit);
        let queue = PageQueue::new(settings.page_queue_bytes);
        let size = app.size_arbiters.page(
            &target.name,
            connection,
            queue.clone(),
            settings.size_answer_limit,
        );
        Self {
            shared: Shared {
                prompt: Arc::new(app.prompt_turns.page(&target.name)),
                target: Arc::clone(&target),
                queue,
                order: Arc::new(order),
                size: Arc::new(size),
                closing,
                closing_since: Arc::default(),
                settings,
            },
            events: TerminalEvents::new(
                app,
                &target,
                remote,
                connection,
                settings.key_input_event_interval,
            ),
            size_requests: SizeRequests::Own,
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
        let settings = self.shared.settings;
        let (sink, mut page) = socket.split();
        let mut writer = tokio::spawn(write_page(
            sink,
            self.shared.queue.clone(),
            self.shared.closing.clone(),
            settings,
        ));
        let mut host = Host::joining(join_or_look_again(host, self.shared.clone()));
        let silence = tokio::time::sleep(settings.page_silence_limit);
        tokio::pin!(silence);
        let mut writer_end = None;
        let mut was_reading = true;

        loop {
            // The page's silence counts only while it is read: frames it sent while it was not,
            // its Pongs among them, wait unread.
            let reading = host.takes_page_frames();
            if reading && !was_reading {
                silence
                    .as_mut()
                    .reset(Instant::now() + settings.page_silence_limit);
            }
            was_reading = reading;
            tokio::select! {
                biased;
                () = self.shared.closing.cancelled() => break,
                end = &mut writer => {
                    writer_end = Some(end.unwrap_or(WriterEnd::Closed));
                    break;
                }
                () = &mut silence, if reading => break,
                () = self.shared.size.answer_at_the_limit() => {}
                frame = page.next(), if reading => {
                    let Some(Ok(frame)) = frame else { break };
                    silence
                        .as_mut()
                        .reset(Instant::now() + settings.page_silence_limit);
                    if matches!(frame, ws::Message::Close(_)) {
                        break;
                    }
                    if let Some(request) = page_request(frame) {
                        self.forward(request, &mut host);
                    }
                }
                // Before `host.changed()`, which borrows `host` for as long as the select runs.
                () = host.room(), if !reading => {}
                change = host.changed() => self.host_changed(change, &mut host),
            }
        }

        // Before anything is waited for, so that a page that comes back right now finds it.
        let _finishing = self.shared.order.finish();
        self.shared.queue.abandon();
        if writer_end == Some(WriterEnd::Failed) {
            self.read_what_was_sent(&mut page, &mut host).await;
        }
        self.shared.size.page_gone();
        drop(page);
        let close_page = async {
            if writer_end.is_none() {
                // When it has to close, the writer closes the WebSocket as going away by itself,
                // within its close timeout; otherwise the page is gone or does not answer.
                if !self.shared.closing.is_cancelled() {
                    writer.abort();
                }
                let _ = writer.await;
            }
        };
        tokio::join!(close_page, host.finish(&self.shared));
        self.shared.size.close();
        self.shared.prompt.release();
        self.events.finish().await;
    }

    /// Passes on what a page that can no longer be written to had sent, until its stream ends or a
    /// limit is reached. Nothing is read for a session that ended, or once the relay has to close.
    async fn read_what_was_sent<P>(&mut self, page: &mut P, host: &mut Host)
    where
        P: Stream<Item = Result<ws::Message, axum::Error>> + Send + Unpin,
    {
        let limit = tokio::time::sleep(self.shared.settings.unread_limit);
        tokio::pin!(limit);
        let mut read = LateFrames::default();
        while !matches!(host, Host::Ended) {
            let reading = host.takes_page_frames();
            tokio::select! {
                biased;
                () = self.shared.closing.cancelled() => return,
                () = &mut limit => break,
                frame = page.next(), if reading => {
                    let Some(Ok(frame)) = frame else { return };
                    if matches!(frame, ws::Message::Close(_)) {
                        return;
                    }
                    if !read.admit(&frame) {
                        break;
                    }
                    if let Some(request) = page_request(frame) {
                        self.forward(request, host);
                    }
                }
                () = host.room(), if !reading => {}
                change = host.changed() => self.host_changed(change, host),
            }
        }
        if !matches!(host, Host::Ended) {
            tracing::warn!(
                "stopped reading a page of session {} that cannot be written to, after {} frames \
                 of {} bytes",
                self.shared.target.name,
                read.count,
                read.bytes
            );
        }
    }

    fn host_changed(&self, change: Change, host: &mut Host) {
        match change {
            Change::Joined | Change::Left => {}
            Change::Departed(Departure::Exited(exit_code)) => {
                self.end(Some(exit_code));
                *host = Host::Ended;
            }
            Change::Departed(Departure::Lost) => {
                host.join_again(look_again(self.shared.clone()));
            }
            Change::Departed(Departure::Overflowed(reader)) => {
                host.leave(reader, look_again(self.shared.clone()));
            }
            Change::NotFound => {
                self.end(None);
                *host = Host::Ended;
            }
        }
    }

    /// Passes what the page sent on to the session host, recording the input and messages that
    /// are passed on.
    fn forward(&mut self, request: PageRequest, host: &mut Host) {
        if host.takes_typed() {
            match &request {
                PageRequest::Input(bytes) if takes_size(bytes) => {
                    self.events.key_input(Instant::now());
                }
                PageRequest::Message(text) => self.events.message(text),
                PageRequest::Input(_)
                | PageRequest::Size(_)
                | PageRequest::WantSize(_)
                | PageRequest::Turn(_) => {}
            }
        }
        match request {
            PageRequest::WantSize(wish) => {
                if self.size_requests == SizeRequests::Own {
                    self.size_requests = SizeRequests::Wanted { ignored: false };
                }
                self.shared.size.asked(wish);
            }
            PageRequest::Size(request)
                if let SizeRequests::Wanted { ignored } = &mut self.size_requests =>
            {
                if !std::mem::replace(ignored, true) {
                    tracing::debug!(
                        "ignoring {request:?} of a page of session {} that says what it wants",
                        self.shared.target.name
                    );
                }
            }
            request => host.pass_on(request),
        }
    }

    /// Tells the page the session ended, after everything already queued; the writer then closes
    /// the WebSocket normally.
    fn end(&self, exit_code: Option<u8>) {
        let ended = Outgoing::Frame(ServerFrame::Ended { exit_code });
        if self.shared.queue.push(ended.clone()) == Pushed::Overflowed {
            // The overflow emptied the queue, so the frame fits now.
            self.shared.queue.push(ended);
        }
        self.shared.queue.close();
    }
}

/// The frames read of a page that can no longer be written to.
#[derive(Debug, Default)]
struct LateFrames {
    count: usize,
    bytes: usize,
}

impl LateFrames {
    /// Counts `frame`, unless it goes beyond what may wait for a session host.
    fn admit(&mut self, frame: &ws::Message) -> bool {
        let count = self.count + 1;
        let bytes = self.bytes + payload_len(frame);
        let fits = count <= OUTBOX_LIMIT_COUNT && bytes <= OUTBOX_LIMIT_BYTES;
        if fits {
            *self = Self { count, bytes };
        }
        fits
    }
}

fn payload_len(frame: &ws::Message) -> usize {
    match frame {
        ws::Message::Text(text) => text.len(),
        ws::Message::Binary(bytes) | ws::Message::Ping(bytes) | ws::Message::Pong(bytes) => {
            bytes.len()
        }
        ws::Message::Close(_) => 0,
    }
}

/// The relay's connection to the session host.
enum Host {
    /// Leaving a connection the page fell behind on, to join again after that.
    Leaving {
        leaving: Pin<Box<dyn Future<Output = (Joined, Outcome)> + Send>>,
        joining: Joining,
        waiting: Waiting,
    },
    /// Joining, on the connection the relay started with or on a new one.
    Joining {
        joining: Joining,
        waiting: Waiting,
    },
    Joined(Joined),
    /// The session ended, or its session host could not be found again.
    Ended,
}

type Joining = Pin<Box<dyn Future<Output = Option<Joined>> + Send>>;

/// What the page asked for that no session host connection took yet, passed on right after the
/// join.
#[derive(Default)]
struct Waiting {
    outbox: Outbox,
    /// Whether the last connection ended before its session host confirmed a release.
    unconfirmed_release: bool,
    typed: Typed,
}

/// What becomes of input and messages while no connection is joined.
#[derive(Default)]
enum Typed {
    /// They are dropped: the session is joined for the first time, or the last connection was lost
    /// and nothing says what the session host had handled.
    #[default]
    Dropped,
    /// They wait for the next connection: the last one is left on purpose, once its session host
    /// has handled what was written to it.
    Carried(Box<Shared>),
}

impl Waiting {
    /// What waited for a connection that was lost.
    fn after_loss(pending: &Pending) -> Self {
        let mut state = pending.state();
        let mut outbox = std::mem::take(&mut state.outbox);
        outbox.keep_latest_requests();
        Self {
            outbox,
            unconfirmed_release: state.confirmations.release_awaited(),
            typed: Typed::Dropped,
        }
    }

    fn carries_typed(&self) -> bool {
        matches!(self.typed, Typed::Carried(_))
    }

    /// Adds `request`. The latest size request is kept in any case: it still says what size the
    /// page's terminal fits. So is the latest about the prompt, for the input that follows the
    /// join.
    fn pass_on(&mut self, request: PageRequest) {
        queue_request(&mut self.outbox, request);
        if !self.carries_typed() {
            self.outbox.keep_latest_requests();
        }
    }

    /// Drops the input and messages that wait, and logs how many when they were to be carried
    /// over. `left` is the connection they waited for, if its session host did not finish.
    fn drop_typed(&mut self, left: Option<&Pending>) {
        let dropped = self.outbox.keep_latest_requests();
        let Typed::Carried(shared) = &self.typed else {
            return;
        };
        let unfinished = match left {
            Some(pending) => pending.unfinished(dropped),
            None if dropped == 0 => return,
            None => not_written(dropped),
        };
        if !shared.closing.is_cancelled() {
            tracing::warn!(
                "session {} did not take all input of a page that fell behind: {unfinished}",
                shared.target.name
            );
        }
    }

    /// All of it in order, for the connection that was joined.
    fn into_outbox(mut self) -> Outbox {
        if self.unconfirmed_release && !self.outbox.holds() {
            self.outbox.push_release_first();
        }
        self.outbox
    }
}

/// Appends what the page asks for to `outbox`.
fn queue_request(outbox: &mut Outbox, request: PageRequest) {
    match request {
        PageRequest::Input(bytes) => {
            if bytes.len() <= protocol::MAX_PAYLOAD {
                outbox.push_input(bytes);
            } else {
                for chunk in bytes.chunks(protocol::MAX_PAYLOAD) {
                    outbox.push_input(chunk.to_vec());
                }
            }
        }
        PageRequest::Message(text) => outbox.push_message(text),
        PageRequest::Size(request) => outbox.push_size(request),
        PageRequest::WantSize(wish) => unreachable!("the arbiter of the size takes {wish:?}"),
        PageRequest::Turn(request) => outbox.push_turn(request),
    }
}

/// What became of the connection to the session host.
enum Change {
    Joined,
    /// The connection the page fell behind on is closed, and the session is being joined again.
    Left,
    Departed(Departure),
    /// The session host could not be joined again.
    NotFound,
}

impl Host {
    fn joining(joining: impl Future<Output = Option<Joined>> + Send + 'static) -> Self {
        Self::Joining {
            joining: Box::pin(joining),
            waiting: Waiting::default(),
        }
    }

    /// Replaces the connection that was lost with `joining`. The latest requests about the size
    /// and the prompt that still waited for it are held for the new one; input and messages that
    /// waited are dropped.
    fn join_again(&mut self, joining: impl Future<Output = Option<Joined>> + Send + 'static) {
        let waiting = match self {
            Self::Joined(joined) => Waiting::after_loss(&joined.writer.pending),
            Self::Leaving { waiting, .. } | Self::Joining { waiting, .. } => {
                std::mem::take(waiting)
            }
            Self::Ended => Waiting::default(),
        };
        *self = Self::Joining {
            joining: Box::pin(joining),
            waiting,
        };
    }

    /// Leaves the connection the page fell behind on, which `reader` reads: lets the
    /// session host handle what was written to it, and only then begins with `joining`. What still
    /// waited, and what the page sends until the join, is carried over to the new connection.
    fn leave(
        &mut self,
        reader: HostReader,
        joining: impl Future<Output = Option<Joined>> + Send + 'static,
    ) {
        let Self::Joined(mut joined) = std::mem::replace(self, Self::Ended) else {
            unreachable!("only a joined connection has a reader");
        };
        let until = Instant::now() + joined.shared.settings.finish_limit;
        let waiting = Waiting {
            outbox: joined.writer.pending.leave(),
            unconfirmed_release: false,
            typed: Typed::Carried(Box::new(joined.shared.clone())),
        };
        joined.read_on(reader);
        *self = Self::Leaving {
            leaving: Box::pin(async move {
                let outcome = joined.handled(until).await;
                (joined, outcome)
            }),
            joining: Box::pin(joining),
            waiting,
        };
    }

    /// Hands what the page asks for to the session host's writer, or keeps it for the next one.
    fn pass_on(&mut self, request: PageRequest) {
        match self {
            Self::Joined(joined) => joined.writer.pass_on(request),
            Self::Leaving { waiting, .. } | Self::Joining { waiting, .. } => {
                waiting.pass_on(request);
            }
            Self::Ended => {}
        }
    }

    /// Whether input and messages are passed on, now or after the join.
    fn takes_typed(&self) -> bool {
        match self {
            Self::Joined(_) => true,
            Self::Leaving { waiting, .. } | Self::Joining { waiting, .. } => {
                waiting.carries_typed()
            }
            Self::Ended => false,
        }
    }

    /// Whether the page is read: not while too much waits for a session host that reads slowly or
    /// is being joined again.
    fn takes_page_frames(&self) -> bool {
        match self {
            Self::Joined(joined) => !joined.writer.is_full(),
            Self::Leaving { waiting, .. } | Self::Joining { waiting, .. } => {
                !waiting.outbox.is_full()
            }
            Self::Ended => true,
        }
    }

    /// Completes once the writer has taken something out, so the page may be read again.
    fn room(&self) -> impl Future<Output = ()> + Send + 'static {
        let pending = match self {
            Self::Joined(joined) => Some(Arc::clone(&joined.writer.pending)),
            Self::Leaving { .. } | Self::Joining { .. } | Self::Ended => None,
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
            Self::Leaving {
                leaving,
                joining,
                waiting,
            } => {
                let (left, outcome) = leaving.await;
                let pending = &left.writer.pending;
                waiting.unconfirmed_release = pending.state().confirmations.release_awaited();
                if outcome != Outcome::Handled {
                    // Nothing may overtake what the session host may still handle, and nothing
                    // says how much of it that is.
                    waiting.drop_typed(Some(pending));
                }
                let joining = std::mem::replace(joining, Box::pin(std::future::ready(None)));
                let waiting = std::mem::take(waiting);
                *self = Self::Joining { joining, waiting };
                Change::Left
            }
            Self::Joining { joining, waiting } => {
                if let Some(joined) = joining.await {
                    joined.writer.hand_over(std::mem::take(waiting));
                    *self = Self::Joined(joined);
                    Change::Joined
                } else {
                    waiting.drop_typed(None);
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

    /// Lets the session host handle what was accepted from the page, which went. When it is being
    /// joined again after the page fell behind, that takes the join first.
    async fn finish(mut self, shared: &Shared) {
        let until = Instant::now() + shared.settings.finish_limit;
        if let Self::Leaving { waiting, .. } | Self::Joining { waiting, .. } = &mut self {
            waiting.outbox.drop_waiting_take();
        }
        loop {
            match &mut self {
                // Within bounds of its own, which end no later.
                Self::Leaving { .. } => {
                    self.changed().await;
                }
                Self::Joining { waiting, .. }
                    if waiting.carries_typed() && !waiting.outbox.is_empty() =>
                {
                    let given_up = tokio::select! {
                        biased;
                        () = shared.stopped() => true,
                        _ = self.changed() => false,
                        () = tokio::time::sleep_until(until) => true,
                    };
                    if given_up {
                        if let Self::Joining { waiting, .. } = &mut self {
                            waiting.drop_typed(None);
                        }
                        return;
                    }
                }
                Self::Joining { .. } | Self::Ended => return,
                Self::Joined(_) => break,
            }
        }
        if let Self::Joined(joined) = self {
            joined.finish(until).await;
        }
    }
}

/// A connection to the session host on which the relay joined as a browser viewer.
struct Joined {
    writer: HostWriter,
    /// Reads from the session host into the page's queue until the connection must be replaced
    /// or the session ended.
    reader: JoinHandle<Departure>,
    shared: Shared,
}

/// How the wait for a session host to handle what was written to it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// It closed the connection after everything was written.
    Handled,
    /// The connection ended before that.
    Broken,
    /// It made no progress or reached the limit, or the relay had to close.
    GivenUp,
}

impl Joined {
    /// Takes nothing more for the session host and shows nothing more of it, and lets it handle
    /// what was accepted, until `until` at the latest.
    async fn finish(mut self, until: Instant) {
        self.writer.pending.finish();
        let outcome = self.handled(until).await;
        if outcome == Outcome::GivenUp && !self.shared.closing.is_cancelled() {
            tracing::warn!(
                "session {} did not take all input of a page that went: {}",
                self.shared.target.name,
                self.writer.pending.unfinished(0)
            );
        }
    }

    /// Waits until the session host has handled what the writer task still writes: it closes the
    /// connection only then. Gives up when it makes no progress, at `until`, or soon after the
    /// relay has to close. The connection is closed and its tasks have ended after that.
    async fn handled(&mut self, until: Instant) -> Outcome {
        let pending = Arc::clone(&self.writer.pending);
        let shared = self.shared.clone();
        let closed = tokio::select! {
            biased;
            () = self.closed_by_the_session_host() => true,
            () = shared.stopped() => false,
            () = tokio::time::sleep_until(until) => false,
            () = pending.stalled(shared.settings.stall_limit) => false,
        };
        self.writer.task.abort();
        let written = (&mut self.writer.task).await.unwrap_or(false);
        // One that has finished may have given its result already.
        if !self.reader.is_finished() {
            self.reader.abort();
            let _ = (&mut self.reader).await;
        }
        match (closed, written) {
            (true, true) => Outcome::Handled,
            (true, false) => Outcome::Broken,
            (false, _) => Outcome::GivenUp,
        }
    }

    /// Reads on until the session host closes the connection or the program ended. Cancelling it
    /// loses nothing.
    async fn closed_by_the_session_host(&mut self) {
        // The page may have fallen behind just before it went, which stopped the reader.
        while let Ok(Departure::Overflowed(reader)) = (&mut self.reader).await {
            self.read_on(reader);
        }
    }

    /// Replaces the reader that stopped and left `reader`.
    fn read_on(&mut self, reader: HostReader) {
        self.reader = tokio::spawn(read_host(
            reader,
            Arc::clone(&self.writer.pending),
            self.shared.clone(),
        ));
    }
}

/// Writes what the page sends to the session host from a task of its own, so that a session host
/// that reads slowly never holds the relay up. Dropping it ends the task and the connection's
/// writing half.
struct HostWriter {
    pending: Arc<Pending>,
    /// Gives whether everything it took out of the outbox was written.
    task: JoinHandle<bool>,
}

/// What waits for the writer task, shared with it.
#[derive(Debug)]
struct Pending {
    /// Whether the session host answers `ConfirmHandled`.
    confirms: bool,
    state: Mutex<PendingState>,
    /// Holds a permit while there may be something for the writer task to do.
    wake: Notify,
    /// Holds a permit once the writer task took something out of the outbox.
    room: Notify,
    /// Cancelled once the outbox was taken away, so that the writer task waits for nothing more.
    left: CancellationToken,
}

#[derive(Debug)]
struct PendingState {
    outbox: Outbox,
    confirmations: Confirmations,
    /// The writer task ends once the outbox is empty, and the reader queues nothing for the page.
    finishing: bool,
    /// Whether an input or message was taken out of the outbox and is not written in full.
    writing_typed: bool,
    /// Whether the writer task waits for an older connection.
    held_back: bool,
    /// When the session host was last seen to get on, or could last not be expected to.
    progressed: Instant,
}

impl HostWriter {
    /// `confirms` says whether the session host answers `ConfirmHandled`.
    fn spawn(writer: OwnedWriteHalf, shared: Shared, confirms: bool) -> Self {
        let pending = Arc::new(Pending::new(confirms));
        Self {
            task: tokio::spawn(write_host(writer, Arc::clone(&pending), shared)),
            pending,
        }
    }

    fn pass_on(&self, request: PageRequest) {
        queue_request(&mut self.pending.state().outbox, request);
        self.pending.wake.notify_one();
    }

    /// Makes `waiting` what this connection, which was just joined, writes first. The arbiter of
    /// the size may have asked for something on it already.
    fn hand_over(&self, waiting: Waiting) {
        let mut state = self.pending.state();
        let asked = state.outbox.take_size();
        state.outbox = waiting.into_outbox();
        if let Some(asked) = asked {
            state.outbox.push_size(asked);
        }
        drop(state);
        self.pending.wake.notify_one();
    }

    fn is_full(&self) -> bool {
        self.pending.state().outbox.is_full()
    }
}

impl Drop for HostWriter {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Pending {
    fn new(confirms: bool) -> Self {
        Self {
            confirms,
            state: Mutex::new(PendingState {
                outbox: Outbox::default(),
                confirmations: Confirmations::default(),
                finishing: false,
                writing_typed: false,
                held_back: false,
                progressed: Instant::now(),
            }),
            wake: Notify::new(),
            room: Notify::new(),
            left: CancellationToken::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, PendingState> {
        // The state is consistent between its updates, so a panicking holder leaves nothing to
        // repair.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session host confirmed what it was asked to. For a release of `prompt` this ends the
    /// page's hold, unless the page has asked for it again since; for a request about the size it
    /// returns the number of the confirmation.
    fn confirmed(&self, prompt: &PagePrompt) -> Option<u64> {
        let mut state = self.state();
        state.progressed = Instant::now();
        match state.confirmations.answered() {
            Reply::ReleasesPrompt => {
                // Under the lock, so that the writer cannot renew the hold in between.
                prompt.release();
                None
            }
            Reply::ConfirmsSize(number) => Some(number),
            Reply::Nothing => None,
        }
    }

    /// Lets the writer task write what still waits and end, and the reader queue nothing more for
    /// the page. The size is no longer taken for a page that is not there.
    fn finish(&self) {
        let mut state = self.state();
        state.finishing = true;
        state.progressed = Instant::now();
        state.outbox.drop_waiting_take();
        drop(state);
        self.wake.notify_one();
    }

    /// Lets the writer task end after what it is writing, and the reader queue nothing more for the
    /// page. Returns what the page sent and was not taken out yet: the arbiter of the size asks
    /// again on the next connection.
    fn leave(&self) -> Outbox {
        let mut state = self.state();
        state.finishing = true;
        state.progressed = Instant::now();
        state.outbox.drop_waiting_ask();
        let outbox = std::mem::take(&mut state.outbox);
        drop(state);
        self.left.cancel();
        self.wake.notify_one();
        outbox
    }

    /// Queues `item` for the page, or returns `None` when nothing more is shown to it.
    fn show(&self, item: Outgoing, queue: &PageQueue) -> Option<Pushed> {
        // Queued under the lock, so that nothing is once `finish` or `leave` has returned.
        let state = self.state();
        (!state.finishing).then(|| queue.push(item))
    }

    /// Waits until no older connection to the session host is finishing, within the bounds of
    /// `shared`, or this one is left.
    async fn older_finished(&self, shared: &Shared) {
        self.state().held_back = true;
        tokio::select! {
            biased;
            () = shared.closing.cancelled() => {}
            () = self.left.cancelled() => {}
            () = shared.order.older_finished() => {}
        }
        let mut state = self.state();
        state.held_back = false;
        state.progressed = Instant::now();
    }

    /// Completes once the session host has shown no progress for `limit`.
    async fn stalled(&self, limit: Duration) {
        loop {
            let now = Instant::now();
            let due = {
                let state = self.state();
                // A session host that confirms nothing shows no progress after the last write.
                let shows_progress =
                    self.confirms || state.writing_typed || !state.outbox.is_empty();
                if shows_progress && !state.held_back {
                    state.progressed + limit
                } else {
                    now + limit
                }
            };
            if due <= now {
                return;
            }
            tokio::time::sleep_until(due).await;
        }
    }

    /// How much the session host did not take, without any of the typed text. `carried` inputs and
    /// messages waited elsewhere.
    fn unfinished(&self, carried: usize) -> String {
        let state = self.state();
        let unwritten =
            not_written(carried + state.outbox.typed() + usize::from(state.writing_typed));
        if self.confirms {
            let marks = state.confirmations.unanswered_marks();
            format!("{unwritten}, {marks} progress marks not answered")
        } else {
            unwritten
        }
    }
}

impl SizeAsks for Pending {
    fn ask(&self, ask: SizeAsk) {
        // Nothing more is written once the connection is left.
        if !self.left.is_cancelled() {
            self.state().outbox.push_size(ask);
            self.wake.notify_one();
        }
    }

    fn withdraw(&self) {
        self.state().outbox.drop_waiting_ask();
    }
}

fn not_written(count: usize) -> String {
    format!("{count} inputs and messages not written")
}

/// Writes what waits in the outbox to the session host, one message at a time, until it is
/// finishing and empty or the connection fails, which the reader notices. Nothing is taken out
/// while an older connection is finishing. Where the page asks to hold the prompt, what it sent
/// after that waits until it does. Where it gives the prompt back, a session host that confirms is
/// asked to, and the reader ends the hold with the reply; nothing waits for that here. Returns
/// whether everything that was taken out is written.
async fn write_host(mut writer: OwnedWriteHalf, pending: Arc<Pending>, shared: Shared) -> bool {
    let prompt = &shared.prompt;
    let mut typed_written: u32 = 0;
    loop {
        let (empty, finishing) = {
            let state = pending.state();
            (state.outbox.is_empty(), state.finishing)
        };
        if empty {
            if finishing {
                return true;
            }
            pending.wake.notified().await;
            continue;
        }
        // Before the prompt is held, which the older connection may still need.
        pending.older_finished(&shared).await;
        // The request stays in the outbox while the turn is waited for, so that it is not lost
        // with the connection.
        let holds_next = {
            let mut state = pending.state();
            let holds_next = state.outbox.holds_next();
            if holds_next {
                state.confirmations.withdraw_release();
            }
            holds_next
        };
        if holds_next {
            tokio::select! {
                biased;
                () = pending.left.cancelled() => {}
                () = prompt.hold() => {}
            }
        }
        let next = {
            let mut state = pending.state();
            state.progressed = Instant::now();
            match state.outbox.pop() {
                Some(HostStep::Turn(TurnRequest::Release)) if pending.confirms => {
                    state.confirmations.ask_for_release();
                    Some(HostStep::Write(Message::ConfirmHandled))
                }
                next => {
                    state.writing_typed = matches!(
                        next,
                        Some(HostStep::Write(Message::Input(_) | Message::Message { .. }))
                    );
                    next
                }
            }
        };
        let message = match next {
            Some(HostStep::Write(message)) => message,
            Some(HostStep::Size(ask)) => {
                pending.room.notify_one();
                if !write_size(&mut writer, ask, &pending).await {
                    return false;
                }
                if let Some(number) = ask.confirmation {
                    shared.size.written(number);
                }
                continue;
            }
            Some(HostStep::Turn(TurnRequest::Release)) => {
                prompt.release();
                continue;
            }
            Some(HostStep::Turn(TurnRequest::Hold)) | None => continue,
        };
        pending.room.notify_one();
        if !write(&mut writer, &message).await {
            return false;
        }
        let marks = {
            let mut state = pending.state();
            let typed = std::mem::take(&mut state.writing_typed);
            typed_written = typed_written.wrapping_add(typed.into());
            let marks = typed
                && pending.confirms
                && typed_written.is_multiple_of(shared.settings.mark_interval);
            if marks {
                state.confirmations.mark();
            }
            marks
        };
        if marks && !write(&mut writer, &Message::ConfirmHandled).await {
            return false;
        }
    }
}

/// Writes a size request with the requests to confirm around it, whether or not the session host
/// says that it answers those. Returns whether the connection can be written to.
async fn write_size(writer: &mut OwnedWriteHalf, ask: SizeAsk, pending: &Pending) -> bool {
    let SizeAsk {
        request,
        probe,
        confirmation,
    } = ask;
    if let Some(number) = probe
        && !write_confirmation(writer, number, pending).await
    {
        return false;
    }
    if !write(writer, &request.into()).await {
        return false;
    }
    match confirmation {
        Some(number) => write_confirmation(writer, number, pending).await,
        None => true,
    }
}

async fn write_confirmation(writer: &mut OwnedWriteHalf, number: u64, pending: &Pending) -> bool {
    pending.state().confirmations.ask_for_size(number);
    write(writer, &Message::ConfirmHandled).await
}

/// Writes `message` to the session host, or leaves it out when it is too large. Returns whether the
/// connection can be written to.
async fn write(writer: &mut OwnedWriteHalf, message: &Message) -> bool {
    match protocol::write_message(writer, message).await {
        Ok(()) => true,
        Err(error @ ProtocolError::FrameTooLarge(_)) => {
            tracing::debug!("cannot pass the page's message on to the session host: {error}");
            true
        }
        Err(error) => {
            tracing::debug!("cannot pass the page's input on to the session host: {error}");
            false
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
    /// this reads on from it.
    Overflowed(HostReader),
}

/// Joins on the connection the relay started with, or, when that fails, looks for the session
/// host again.
async fn join_or_look_again(connection: Connection, shared: Shared) -> Option<Joined> {
    match join(connection, shared.clone()).await {
        Ok(joined) => Some(joined),
        Err(NotJoined::AnotherSessionHost) => None,
        Err(NotJoined::Failed) => look_again(shared).await,
    }
}

/// Opens new connections to the session host and joins on the first that works, giving up once
/// the session host is gone, another one has its name, or after the attempts the settings allow.
async fn look_again(shared: Shared) -> Option<Joined> {
    let target = &shared.target;
    for attempt in 0..shared.settings.lookup_attempts {
        if attempt > 0 {
            tokio::time::sleep(shared.settings.lookup_interval).await;
        }
        match client::connect(&target.directory, &target.name, Role::Server).await {
            Ok(connection) => match join(connection, shared.clone()).await {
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
/// responder, so the page is told to reset before that. Where the target has an identity, a session
/// host that announces another one is left before the page is told or sends it anything.
async fn join(connection: Connection, shared: Shared) -> Result<Joined, NotJoined> {
    let (mut reader, mut writer) = connection.stream.into_split();
    let Ok(Some(Message::SessionInfo(info))) = protocol::read_message(&mut reader).await else {
        return Err(NotJoined::Failed);
    };
    let expected = shared.target.identity;
    if expected.is_some() && HostIdentity::of(&info) != expected {
        return Err(NotJoined::AnotherSessionHost);
    }
    if shared.queue.push(Outgoing::Frame(ServerFrame::Reset)) != Pushed::Queued {
        return Err(NotJoined::Failed);
    }
    protocol::write_message(&mut writer, &Message::Join)
        .await
        .map_err(|_| NotJoined::Failed)?;
    let writer = HostWriter::spawn(writer, shared.clone(), info.takes_deliveries);
    let is_shell = info.kind == SessionKind::Shell;
    let reader = HostReader {
        stream: reader,
        size: shared.size.joined(is_shell, writer.pending.clone()),
    };
    let reader = read_host(reader, Arc::clone(&writer.pending), shared.clone());
    Ok(Joined {
        writer,
        reader: tokio::spawn(reader),
        shared,
    })
}

/// The reading half of a connection to the session host.
#[derive(Debug)]
struct HostReader {
    stream: OwnedReadHalf,
    /// Tells the arbiter of the size what is read, and that the connection ended when it is
    /// dropped.
    size: HostSize,
}

/// Queues what the session host sends for the page, without ever waiting for the page, and ends the
/// page's hold on the prompt where the session host confirms a release. The arbiter of the size is
/// told what concerns it. Once the connection is finishing, what would be shown is thrown away.
async fn read_host(mut reader: HostReader, pending: Arc<Pending>, shared: Shared) -> Departure {
    loop {
        let Ok(Some(message)) = protocol::read_message(&mut reader.stream).await else {
            return Departure::Lost;
        };
        let about_size = about_size(&message);
        match translate(message) {
            Some(Step::Show(item)) => match show(item, about_size, &reader.size, &pending, &shared)
            {
                Some(Pushed::Queued) | None => {}
                Some(Pushed::Overflowed) => return Departure::Overflowed(reader),
                // The page is told the session ended already; nothing more is shown.
                Some(Pushed::Closed) => return Departure::Lost,
            },
            Some(Step::Exit(exit_code)) => return Departure::Exited(exit_code),
            Some(Step::Confirmed) => {
                if let Some(number) = pending.confirmed(&shared.prompt) {
                    reader.size.confirmed(number);
                }
            }
            None => {}
        }
    }
}

/// Queues `item` for the page, like [`Pending::show`], in its place among the facts that follow
/// from it when it is `about_size`.
fn show(
    item: Outgoing,
    about_size: Option<HostFrame>,
    size: &HostSize,
    pending: &Pending,
    shared: &Shared,
) -> Option<Pushed> {
    let show = || pending.show(item, &shared.queue);
    match about_size {
        Some(frame) => size.received(frame, show),
        None => show(),
    }
}

/// What `message` says about who has the size, if anything.
fn about_size(message: &Message) -> Option<HostFrame> {
    match message {
        Message::Size(size) => Some(HostFrame::Size(*size)),
        Message::Responder { responder } => Some(HostFrame::Responder(*responder)),
        Message::Resync => Some(HostFrame::Resync),
        _ => None,
    }
}

/// What a message from the session host means for the page.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Show(Outgoing),
    Exit(u8),
    /// What was written before a request to confirm is handled.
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
    /// A page's own request, passed on as it is.
    Size(SizeRequest),
    /// What the page wants, for the arbiter of the size.
    WantSize(SizeWish),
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
            PageFrame::WantSize {
                want,
                seq,
                cols,
                rows,
            } => Some(PageRequest::WantSize(SizeWish {
                want,
                seq,
                room: Size { cols, rows },
            })),
            PageFrame::HoldPrompt => Some(PageRequest::Turn(TurnRequest::Hold)),
            PageFrame::ReleasePrompt => Some(PageRequest::Turn(TurnRequest::Release)),
        },
        ws::Message::Ping(_) | ws::Message::Pong(_) | ws::Message::Close(_) => None,
    }
}

/// How the task that writes to the page ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriterEnd {
    /// Nothing more was to be written.
    Closed,
    /// The page could not be written to.
    Failed,
}

/// Writes the page's queue and the keepalives to the WebSocket until the queue is closed and
/// drained, `closing` is cancelled or the page cannot be written to, then closes the WebSocket
/// with the code that says which.
async fn write_page<P>(
    mut sink: SplitSink<P, ws::Message>,
    queue: PageQueue,
    closing: CancellationToken,
    settings: Settings,
) -> WriterEnd
where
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
                    return WriterEnd::Failed;
                },
            }
        }
    };
    let close = ws::Message::Close(Some(CloseFrame {
        code,
        reason: ws::Utf8Bytes::default(),
    }));
    let _ = tokio::time::timeout(settings.close_timeout, sink.send(close)).await;
    WriterEnd::Closed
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
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::{Context, Poll, Waker};

    use board_core::config::{
        Config, PushSettings, StartSettings, TaskActivitySetting, UsageSettings,
    };
    use board_core::listen::ListenAddresses;
    use board_session_host::protocol::{Hello, SessionInfo, SessionKind, SessionLocation};
    use futures_util::FutureExt;
    use tokio::io::AsyncWriteExt;
    use tokio::net::{UnixListener, UnixStream};
    use tokio::sync::mpsc;
    use tokio::time::timeout;
    use tokio_util::sync::PollSender;

    use super::*;
    use crate::finishing::FinishingConnections;
    use crate::name_check::NameCheckSettings;
    use crate::prompt_turns::PromptTurns;
    use crate::terminal::SizeArbiters;
    use crate::terminal::frames::{SizeFact, SizeOutcome, SizeOwner};

    mod sizes;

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

    /// What a relay without other company shares with its connections to [`target`].
    fn shared(queue: &PageQueue, prompt: Arc<PagePrompt>) -> Shared {
        let target = target();
        let settings = Settings::default();
        let order =
            FinishingConnections::default().connection(&target.name, 1, settings.finish_limit);
        let size = SizeArbiters::default().page(
            &target.name,
            1,
            queue.clone(),
            settings.size_answer_limit,
        );
        Shared {
            target: Arc::new(target),
            queue: queue.clone(),
            prompt,
            order: Arc::new(order),
            size: Arc::new(size),
            closing: CancellationToken::new(),
            closing_since: Arc::default(),
            settings,
        }
    }

    /// Like [`shared`], where only the session host with `identity` is to be joined.
    fn shared_expecting(identity: HostIdentity, queue: &PageQueue) -> Shared {
        Shared {
            target: Arc::new(Target {
                identity: Some(identity),
                ..target()
            }),
            ..shared(queue, prompt())
        }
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
            kind: SessionKind::Claude,
            location: SessionLocation::Host,
            directory: "/home/user/code".to_owned(),
            program_pid: 4242,
            session_host_pids: vec![4240, 1],
            size: SIZE,
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries,
            resumed_start: None,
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
        let joined = timeout(SOON, join(connection, shared(queue, prompt())))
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
        // A page asks for the size at the end of the catch-up, so it is told before that.
        assert_eq!(
            queued(&queue).await,
            Outgoing::Frame(ServerFrame::SizeFact(SizeFact {
                generation: 2,
                owner: SizeOwner::You,
                cols: 80,
                rows: 24,
                answered: 0,
                outcome: SizeOutcome::Refused,
            }))
        );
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

        let joined = timeout(SOON, join(connection, shared(&queue, prompt())))
            .await
            .unwrap();

        assert_eq!(joined.err(), Some(NotJoined::Failed));
    }

    #[tokio::test]
    async fn the_expected_session_host_is_joined() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (connection, mut host) = connection();
        send(&mut host, session_info()).await;

        let joined = timeout(SOON, join(connection, shared_expecting(IDENTITY, &queue)))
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
            join(connection, shared_expecting(ANOTHER_IDENTITY, &queue)),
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

        let finishing = tokio::spawn(finish(joined));

        assert_eq!(received(&mut host).await, None);
        ends_once_closed(finishing, host).await;
    }

    /// Finishes `joined` as when its page went just now.
    async fn finish(joined: Joined) {
        let until = Instant::now() + joined.shared.settings.finish_limit;
        joined.finish(until).await;
    }

    /// Closes the session host's end, and expects the relay's to end with it.
    async fn ends_once_closed(ending: JoinHandle<()>, host: UnixStream) {
        drop(host);
        timeout(SOON, ending).await.unwrap().unwrap();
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
        let finishing = tokio::spawn(finish(joined));
        assert_eq!(received(&mut host).await, None);
        ends_once_closed(finishing, host).await;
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
        let finishing = tokio::spawn(finish(joined));

        read_filler(&mut host, filler).await;
        assert_eq!(received(&mut host).await, Some(Message::ReleaseSize));
        assert_eq!(received(&mut host).await, None);
        ends_once_closed(finishing, host).await;
    }

    #[tokio::test]
    async fn closing_waits_for_the_session_host_although_nothing_waits_to_be_written() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;

        let mut finishing = tokio::spawn(finish(joined));

        assert_eq!(received(&mut host).await, None);
        assert!(timeout(QUIET, &mut finishing).await.is_err());
        ends_once_closed(finishing, host).await;
    }

    #[tokio::test]
    async fn a_waiting_size_request_of_a_gone_page_is_discarded_and_its_release_is_written() {
        for (request, written) in [
            (SizeRequest::Take(SIZE), None),
            (SizeRequest::Release, Some(Message::ReleaseSize)),
        ] {
            let queue = PageQueue::new(PAGE_QUEUE_BYTES);
            let (joined, mut host) = joined(&queue).await;
            let filler = filler();
            fill(&joined, &filler).await;
            joined.writer.pass_on(PageRequest::Size(request));
            joined.writer.pass_on(PageRequest::Input(b"last".to_vec()));

            let finishing = tokio::spawn(finish(joined));

            read_filler(&mut host, filler).await;
            if written.is_some() {
                assert_eq!(received(&mut host).await, written);
            }
            assert_eq!(
                received(&mut host).await,
                Some(Message::Input(b"last".to_vec()))
            );
            assert_eq!(received(&mut host).await, None);
            ends_once_closed(finishing, host).await;
        }
    }

    /// Sends more output than the connection and the page's queue hold together.
    async fn send_much_output(host: &mut UnixStream) {
        let sending = async {
            for _ in 0..40 {
                send(host, Message::Output(vec![b'x'; 64 * 1024])).await;
            }
        };
        timeout(SOON, sending).await.expect("the output is read");
    }

    /// Takes what is left in `queue`, which must be only the reset that comes with joining.
    async fn assert_only_reset(queue: &PageQueue) {
        queue.close();
        assert_eq!(queued(queue).await, Outgoing::Frame(ServerFrame::Reset));
        assert_eq!(timeout(SOON, queue.next()).await.unwrap(), None);
    }

    #[tokio::test]
    async fn what_the_session_host_sends_after_its_page_went_is_never_queued_for_the_page() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let (joined, mut host) = joined(&queue).await;
        let filler = filler();
        fill(&joined, &filler).await;
        let pending = Arc::clone(&joined.writer.pending);

        let finishing = tokio::spawn(finish(joined));
        while !pending.state().finishing {
            tokio::task::yield_now().await;
        }
        send_much_output(&mut host).await;

        read_filler(&mut host, filler).await;
        assert_eq!(received(&mut host).await, None);
        ends_once_closed(finishing, host).await;
        assert_only_reset(&queue).await;
    }

    #[tokio::test]
    async fn input_of_a_page_that_fell_behind_just_before_it_went_arrives_in_full() {
        let queue = PageQueue::new(1000);
        let (joined, mut host) = joined(&queue).await;
        let filler = filler();
        fill(&joined, &filler).await;
        for _ in 0..2 {
            send(&mut host, Message::Output(vec![b'x'; 900])).await;
        }
        while !joined.reader.is_finished() {
            tokio::task::yield_now().await;
        }

        let finishing = tokio::spawn(finish(joined));
        send_much_output(&mut host).await;

        read_filler(&mut host, filler).await;
        assert_eq!(received(&mut host).await, None);
        ends_once_closed(finishing, host).await;
        queue.close();
        assert_eq!(timeout(SOON, queue.next()).await.unwrap(), None);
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
        let mut host = Host::joining(join(connection, shared(&queue, prompt())).map(Result::ok));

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
        let finishing = tokio::spawn(async move { host.finish(&shared(&queue, prompt())).await });
        assert_eq!(received(&mut session_host).await, None);
        ends_once_closed(finishing, session_host).await;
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
        host.join_again(join(connection, shared(&queue, prompt())).map(Result::ok));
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
        let finishing = tokio::spawn(async move { host.finish(&shared(&queue, prompt())).await });
        assert_eq!(received(&mut session_host).await, None);
        ends_once_closed(finishing, session_host).await;
    }

    #[tokio::test]
    async fn a_session_host_that_is_gone_is_not_looked_for_again() {
        let runtime_dir = tempfile::tempdir().unwrap();
        let target = Target {
            directory: SocketDirectory::new(runtime_dir.path().to_owned()),
            ..target()
        };
        let shared = Shared {
            target: Arc::new(target),
            settings: without_second_look(),
            ..shared(&PageQueue::new(PAGE_QUEUE_BYTES), prompt())
        };

        let joined = timeout(SOON, look_again(shared)).await.unwrap();

        assert!(joined.is_none());
    }

    /// The relay's end of a stand-in page: what the test sends arrives as the page's frames, and
    /// what the relay sends waits in a channel of limited capacity until the test takes it.
    struct StandInPage {
        frames: mpsc::Receiver<Result<ws::Message, axum::Error>>,
        sent: PollSender<ws::Message>,
        /// Whether the relay is to find what the page sent only once a write to the page failed.
        held_back: Arc<AtomicBool>,
        reading: Option<Waker>,
    }

    /// The test's end of a stand-in page.
    struct PageHandle {
        frames: mpsc::Sender<Result<ws::Message, axum::Error>>,
        sent: mpsc::Receiver<ws::Message>,
        held_back: Arc<AtomicBool>,
        answers_pings: bool,
    }

    impl StandInPage {
        fn new(capacity: usize) -> (Self, PageHandle) {
            let (frames_in, frames) = mpsc::channel(capacity);
            let (sent_in, sent) = mpsc::channel(capacity);
            let held_back = Arc::<AtomicBool>::default();
            let page = Self {
                frames,
                sent: PollSender::new(sent_in),
                held_back: Arc::clone(&held_back),
                reading: None,
            };
            let handle = PageHandle {
                frames: frames_in,
                sent,
                held_back,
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
            if self.held_back.load(Ordering::Relaxed) {
                self.reading = Some(context.waker().clone());
                return Poll::Pending;
            }
            self.frames.poll_recv(context)
        }
    }

    impl Sink<ws::Message> for StandInPage {
        type Error = axum::Error;

        fn poll_ready(
            mut self: Pin<&mut Self>,
            context: &mut Context<'_>,
        ) -> Poll<Result<(), Self::Error>> {
            let ready = self.sent.poll_reserve(context).map_err(axum::Error::new);
            if matches!(ready, Poll::Ready(Err(_))) {
                self.held_back.store(false, Ordering::Relaxed);
                if let Some(reading) = self.reading.take() {
                    reading.wake();
                }
            }
            ready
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

        /// Makes the next write to the page fail. What the page sends from now on is there to read
        /// at the moment that does.
        fn break_off(&mut self) {
            self.held_back.store(true, Ordering::Relaxed);
            self.sent.close();
        }

        /// Waits until the relay has let go of the page: it neither reads it nor sends to it.
        async fn gone(&self) {
            timeout(SOON, self.frames.closed()).await.unwrap();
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
            task_activity: TaskActivitySetting::default(),
            changes_deny: board_core::task_changes::DenyList::default(),
            tag_edge: true,
            deploy_follow: false,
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
        let connection = app.next_page_connection();
        tokio::spawn(Relay::new(app, target, None, connection, settings, closing).run(page, host))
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

        assert_eq!(received(&mut host).await, None);
        ends_once_closed(relay, host).await;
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
        /// Where the server writes, unless another relay on the same server keeps it.
        _state: Option<tempfile::TempDir>,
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
        Running {
            _state: Some(state),
            ..start_on(app, info, settings, page_capacity).await
        }
    }

    async fn start_on(
        app: Arc<AppState>,
        info: Message,
        settings: Settings,
        page_capacity: usize,
    ) -> Running {
        start_to(target(), app, info, settings, page_capacity).await
    }

    async fn start_to(
        target: Target,
        app: Arc<AppState>,
        info: Message,
        settings: Settings,
        page_capacity: usize,
    ) -> Running {
        let (page, page_handle) = StandInPage::new(page_capacity);
        let (connection, mut host) = connection();
        send(&mut host, info).await;
        let relay = spawn_relay(Arc::clone(&app), target, settings, page, connection);
        assert_eq!(received(&mut host).await, Some(Message::Join));
        Running {
            _state: None,
            app,
            relay,
            page: page_handle,
            host,
        }
    }

    impl Running {
        /// Another page's relay to the same session on the same server, which `self` must outlive.
        async fn another(&self, settings: Settings) -> Self {
            start_on(Arc::clone(&self.app), session_info(), settings, 4).await
        }

        /// Has the page send `input` and a close frame, and waits until the relay has let go of
        /// the page.
        async fn send_and_go(&self, input: &[Vec<u8>]) {
            send_input(&self.page, input).await;
            self.page.send(ws::Message::Close(None)).await;
            self.page.gone().await;
        }

        /// Breaks the page's connection off right after the page sent `frames`: the relay learns of
        /// both at once. The page's stream stays open.
        async fn break_off_after(&mut self, frames: impl IntoIterator<Item = ws::Message>) {
            self.page.break_off();
            for frame in frames {
                self.page.send(frame).await;
            }
            send(&mut self.host, Message::Output(b"x".to_vec())).await;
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

        assert_eq!(received(&mut running.host).await, None);
        assert!(!may_deliver(&running.app, QUIET).await);
        drop(running.host);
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
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let joined = join(connection, shared(&queue, page)).await.unwrap();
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
        let joined = join(connection, shared(queue, Arc::clone(&page)))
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
        host.join_again(join(connection, shared(&queue, page)).map(Result::ok));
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
        host.join_again(join(connection, shared(&queue, page)).map(Result::ok));

        host.pass_on(PageRequest::Turn(TurnRequest::Hold));
        send(&mut session_host, confirming_session_info()).await;
        timeout(SOON, host.changed()).await.unwrap();

        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        assert_nothing_received(&mut session_host).await;
        let delivery = timeout(QUIET, turns.deliver(&target().name)).await;
        assert!(delivery.is_err());
    }

    /// Lets the page of a joined connection fall behind, and gives the relay's end, which leaves
    /// the connection and joins on the returned one after that.
    async fn left_behind(settings: Settings) -> (Host, UnixStream, UnixStream) {
        let queue = PageQueue::new(1000);
        let shared = Shared {
            settings,
            ..shared(&queue, prompt())
        };
        let (old, mut session_host) = connection();
        send(&mut session_host, session_info()).await;
        let mut host = Host::Joined(join(old, shared.clone()).await.unwrap());
        assert_eq!(received(&mut session_host).await, Some(Message::Join));
        send(&mut session_host, Message::Output(vec![b'x'; 1001])).await;
        let Change::Departed(Departure::Overflowed(reader)) =
            timeout(SOON, host.changed()).await.unwrap()
        else {
            panic!("the page did not fall behind");
        };
        let (new, mut joined_next) = connection();
        send(&mut joined_next, session_info()).await;
        host.leave(reader, join(new, shared).map(Result::ok));
        (host, session_host, joined_next)
    }

    #[tokio::test]
    async fn a_connection_the_page_fell_behind_on_is_left_once_the_session_host_closes_it() {
        let (mut host, mut session_host, mut joined_next) = left_behind(Settings::default()).await;
        send(&mut session_host, Message::Output(vec![b'x'; 900])).await;
        assert_eq!(received(&mut session_host).await, None);
        assert!(timeout(QUIET, host.changed()).await.is_err());

        drop(session_host);

        let change = timeout(QUIET, host.changed()).await.unwrap();
        assert!(matches!(change, Change::Left));
        let change = timeout(SOON, host.changed()).await.unwrap();
        assert!(matches!(change, Change::Joined));
        assert_eq!(received(&mut joined_next).await, Some(Message::Join));
    }

    #[tokio::test]
    async fn a_session_host_that_does_not_close_the_connection_is_joined_again_all_the_same() {
        let settings = Settings {
            finish_limit: QUIET,
            ..Settings::default()
        };
        let (mut host, _session_host, mut joined_next) = left_behind(settings).await;

        let change = timeout(SOON, host.changed()).await.unwrap();

        assert!(matches!(change, Change::Left));
        let change = timeout(SOON, host.changed()).await.unwrap();
        assert!(matches!(change, Change::Joined));
        assert_eq!(received(&mut joined_next).await, Some(Message::Join));
    }

    #[tokio::test]
    async fn a_page_that_closes_gives_the_prompt_back() {
        let mut running = start(Settings::default(), 4).await;
        running.page.send(ws::Message::Text(HOLD.into())).await;
        running.page.send(input(b"path")).await;
        received(&mut running.host).await;
        assert!(!may_deliver(&running.app, QUIET).await);

        drop(running.page);

        assert_eq!(received(&mut running.host).await, None);
        assert!(!may_deliver(&running.app, QUIET).await);
        drop(running.host);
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
            host.join_again(join(connection, shared(&queue, Arc::clone(&page))).map(Result::ok));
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
        host.join_again(join(connection, shared(&queue, page)).map(Result::ok));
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
            page,
            ..
        } = start(short_timings(), 1).await;

        timeout(LIMIT + MARGIN, page.gone()).await.unwrap();

        assert!(
            started.elapsed() >= LIMIT,
            "dropped after {:?}",
            started.elapsed()
        );
        assert_eq!(received(&mut host).await, None);
        assert!(!relay.is_finished());
        ends_once_closed(relay, host).await;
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

        timeout(LIMIT + MARGIN, page.gone()).await.unwrap();
        assert!(
            resumed.elapsed() >= LIMIT,
            "dropped {:?} after reading resumed",
            resumed.elapsed()
        );
        assert_eq!(received(&mut host).await, None);
        assert!(!relay.is_finished());
        ends_once_closed(relay, host).await;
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

    #[tokio::test]
    async fn the_page_is_not_read_while_too_many_inputs_wait() {
        let mut running = start(Settings::default(), 2 * OUTBOX_LIMIT_COUNT).await;
        let filler = filler();
        send_input(&running.page, &filler).await;
        let small: Vec<Vec<u8>> = (0..OUTBOX_LIMIT_COUNT + 20)
            .map(|n| n.to_string().into_bytes())
            .collect();
        send_input(&running.page, &small).await;

        tokio::time::sleep(QUIET).await;

        assert!(running.page.unread() > 0, "the relay kept reading the page");
        read_filler(&mut running.host, filler).await;
        read_filler(&mut running.host, small).await;
        assert_eq!(running.page.unread(), 0);
    }

    #[tokio::test]
    async fn a_prompt_a_gone_page_held_stays_held_until_its_input_is_handled() {
        let mut running = start_confirming().await;
        let filler = filler();
        running.page.send(ws::Message::Text(HOLD.into())).await;
        running.send_and_go(&filler).await;
        assert!(!may_deliver(&running.app, QUIET).await);

        read_filler(&mut running.host, filler).await;
        assert_eq!(received(&mut running.host).await, None);
        assert!(!may_deliver(&running.app, QUIET).await);

        drop(running.host);
        assert!(may_deliver(&running.app, SOON).await);
    }

    #[tokio::test]
    async fn a_page_that_went_is_no_longer_pinged_while_its_input_finishes() {
        let mut running = start(short_timings(), 64).await;
        running.send_and_go(&filler()).await;

        // What was sent before is still there to take; the end after it leaves no way to send more.
        while running.page.take().await.is_some() {}

        assert!(!running.relay.is_finished());
    }

    /// Settings under which a page that cannot be written to is read for longer than a test takes.
    fn reading_on() -> Settings {
        Settings {
            unread_limit: Duration::from_secs(3600),
            ..Settings::default()
        }
    }

    #[tokio::test]
    async fn what_a_page_sent_before_a_write_to_it_failed_is_typed_in_order() {
        let mut running = start(reading_on(), 4).await;
        running.page.send(input(b"before")).await;
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"before".to_vec()))
        );

        running
            .break_off_after([
                input(b"first"),
                text(r#"{"type":"message","text":"second"}"#),
                input(b"third"),
            ])
            .await;
        drop(running.page);

        for expected in [
            Message::Input(b"first".to_vec()),
            Message::Message {
                text: "second".into(),
            },
            Message::Input(b"third".to_vec()),
        ] {
            assert_eq!(received(&mut running.host).await, Some(expected));
        }
        assert_eq!(received(&mut running.host).await, None);
        ends_once_closed(running.relay, running.host).await;
    }

    #[tokio::test]
    async fn a_page_that_stays_open_after_a_failed_write_is_let_go_at_the_limit() {
        let settings = Settings {
            unread_limit: LIMIT,
            ..Settings::default()
        };
        for outbox_is_full in [false, true] {
            let mut running = start(settings, 64).await;
            if outbox_is_full {
                send_input(&running.page, &more_input_than_the_outbox_holds()).await;
                tokio::time::sleep(QUIET).await;
                assert!(running.page.unread() > 0, "the relay kept reading the page");
            }
            let broke_off = Instant::now();
            running.break_off_after([]).await;

            timeout(LIMIT + MARGIN, running.page.gone())
                .await
                .unwrap_or_else(|_| panic!("still read, with a full outbox: {outbox_is_full}"));

            assert!(
                broke_off.elapsed() >= LIMIT,
                "let go after {:?}",
                broke_off.elapsed()
            );
        }
    }

    #[tokio::test]
    async fn a_page_that_keeps_sending_after_a_failed_write_is_cut_off() {
        let small = small_inputs(2);
        let pings = vec![ws::Message::Ping(Bytes::new()); OUTBOX_LIMIT_COUNT - 1];
        let large = vec![vec![b'x'; 64 * 1024]; OUTBOX_LIMIT_BYTES / (64 * 1024)];
        let binary = |chunk: &Vec<u8>| ws::Message::Binary(chunk.clone().into());
        for (sent, typed, logged) in [
            (
                pings
                    .into_iter()
                    .chain(small.iter().map(binary))
                    .collect::<Vec<_>>(),
                small[..1].to_vec(),
                "after 512 frames of 7 bytes",
            ),
            (
                large.iter().chain(&small).map(binary).collect(),
                large.clone(),
                "after 16 frames of 1048576 bytes",
            ),
        ] {
            let log = Log::new();
            let mut running = start(reading_on(), 2 * OUTBOX_LIMIT_COUNT).await;

            running.break_off_after(sent).await;

            read_filler(&mut running.host, typed).await;
            assert_eq!(received(&mut running.host).await, None);
            ends_once_closed(running.relay, running.host).await;
            assert!(log.text().contains(logged), "{}", log.text());
            assert!(!log.text().contains("typed"), "{}", log.text());
        }
    }

    #[tokio::test]
    async fn a_page_that_cannot_be_written_to_gets_nothing_more_in_once_the_relay_has_to_close() {
        let mut running = start(reading_on(), 4).await;
        running.break_off_after([input(b"sent")]).await;
        assert_eq!(
            received(&mut running.host).await,
            Some(Message::Input(b"sent".to_vec()))
        );

        running.app.shutdown.cancel();
        running.page.send(input(b"late")).await;

        assert_eq!(received(&mut running.host).await, None);
        ends_once_closed(running.relay, running.host).await;
    }

    #[tokio::test]
    async fn a_page_that_comes_back_types_after_what_is_still_read_of_its_broken_connection() {
        let mut old = start(reading_on(), 4).await;
        old.break_off_after([input(b"old")]).await;
        assert_eq!(
            received(&mut old.host).await,
            Some(Message::Input(b"old".to_vec()))
        );

        let mut new = old.another(Settings::default()).await;
        new.page.send(input(b"new")).await;

        assert_nothing_received(&mut new.host).await;
        old.page.send(input(b"still old")).await;
        assert_eq!(
            received(&mut old.host).await,
            Some(Message::Input(b"still old".to_vec()))
        );
        drop(old.page);
        assert_eq!(received(&mut old.host).await, None);
        assert_nothing_received(&mut new.host).await;
        drop(old.host);
        assert_eq!(
            received(&mut new.host).await,
            Some(Message::Input(b"new".to_vec()))
        );
    }

    /// As many small inputs, each of which names itself in a log.
    fn small_inputs(count: usize) -> Vec<Vec<u8>> {
        (0..count)
            .map(|n| format!("typed {n}").into_bytes())
            .collect()
    }

    #[tokio::test]
    async fn a_session_host_that_makes_progress_is_waited_for_past_the_stall_limit() {
        let settings = Settings {
            stall_limit: Duration::from_secs(1),
            mark_interval: 2,
            ..Settings::default()
        };
        let mut running = start_with(confirming_session_info(), settings, 64).await;
        let input = small_inputs(11);
        running.send_and_go(&input).await;
        let went = Instant::now();
        for pair in input.chunks(2) {
            read_filler(&mut running.host, pair.to_vec()).await;
            if pair.len() == 2 {
                assert_eq!(
                    received(&mut running.host).await,
                    Some(Message::ConfirmHandled)
                );
            }
        }
        assert_eq!(received(&mut running.host).await, None);

        for _ in 0..5 {
            tokio::time::sleep(Duration::from_millis(300)).await;
            send(&mut running.host, Message::Handled).await;
        }

        assert!(went.elapsed() > settings.stall_limit);
        assert!(!running.relay.is_finished());
        ends_once_closed(running.relay, running.host).await;
    }

    /// What is logged on this thread while it lives.
    struct Log {
        file: tempfile::NamedTempFile,
        _logging: tracing::subscriber::DefaultGuard,
        /// While only one dispatcher exists, a log line first reached on the thread of another
        /// test is switched off for all threads.
        _second: tracing::Dispatch,
    }

    impl Log {
        fn new() -> Self {
            let file = tempfile::NamedTempFile::new().unwrap();
            let subscriber = tracing_subscriber::fmt()
                .with_max_level(tracing::Level::TRACE)
                .with_ansi(false)
                .with_writer(file.reopen().unwrap())
                .finish();
            Self {
                file,
                _logging: tracing::subscriber::set_default(subscriber),
                _second: tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()),
            }
        }

        /// The lines about input that was not taken.
        fn lines(&self) -> Vec<String> {
            self.text()
                .lines()
                .filter(|line| line.contains("did not take all input"))
                .map(str::to_owned)
                .collect()
        }

        fn text(&self) -> String {
            std::fs::read_to_string(self.file.path()).unwrap()
        }
    }

    fn stalling_soon() -> Settings {
        Settings {
            stall_limit: LIMIT,
            mark_interval: 1,
            ..Settings::default()
        }
    }

    #[tokio::test]
    async fn a_session_host_that_makes_no_progress_is_left_at_the_stall_limit() {
        let log = Log::new();
        let mut running = start_with(confirming_session_info(), stalling_soon(), 4).await;
        let went = Instant::now();
        running.send_and_go(&small_inputs(2)).await;

        timeout(SOON, running.relay).await.unwrap().unwrap();

        assert!(went.elapsed() >= LIMIT, "left after {:?}", went.elapsed());
        let lines = log.lines();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].ends_with("0 inputs and messages not written, 2 progress marks not answered"),
            "{lines:?}"
        );
        let output = Message::Output(b"x".to_vec());
        let sent = protocol::write_message(&mut running.host, &output).await;
        assert!(sent.is_err(), "the connection still stands");
    }

    #[tokio::test]
    async fn a_session_host_that_stops_reading_is_left_at_the_stall_limit() {
        let log = Log::new();
        let input = filler();
        let mut running = start(stalling_soon(), 4).await;
        let went = Instant::now();
        running.send_and_go(&input).await;

        timeout(SOON, running.relay).await.unwrap().unwrap();

        assert!(went.elapsed() >= LIMIT, "left after {:?}", went.elapsed());
        let mut whole = 0;
        while let Ok(Some(Message::Input(_))) = protocol::read_message(&mut running.host).await {
            whole += 1;
        }
        let lines = log.lines();
        assert_eq!(lines.len(), 1, "{lines:?}");
        let unwritten = format!(": {} inputs and messages not written", input.len() - whole);
        assert!(lines[0].ends_with(&unwritten), "{lines:?}, {whole} arrived");
    }

    #[tokio::test]
    async fn a_session_host_that_confirms_nothing_is_waited_for_until_the_cap() {
        let settings = Settings {
            finish_limit: Duration::from_secs(1),
            stall_limit: Duration::from_millis(200),
            ..stalling_soon()
        };
        let mut running = start(settings, 4).await;
        let input = small_inputs(3);
        let went = Instant::now();
        running.send_and_go(&input).await;
        read_filler(&mut running.host, input).await;
        assert_eq!(received(&mut running.host).await, None);

        timeout(SOON, running.relay).await.unwrap().unwrap();

        assert!(
            went.elapsed() >= settings.finish_limit,
            "left after {:?}",
            went.elapsed()
        );
    }

    #[tokio::test]
    async fn the_wait_ends_at_the_cap_whatever_the_progress() {
        let log = Log::new();
        let settings = Settings {
            finish_limit: Duration::from_secs(3),
            stall_limit: Duration::from_secs(2),
            mark_interval: 1,
            ..Settings::default()
        };
        let mut running = start_with(confirming_session_info(), settings, 16).await;
        // Keeps what follows the request to hold the prompt from being written.
        let _delivery = running.app.prompt_turns.deliver(&target().name).await;
        let input = small_inputs(3);
        send_input(&running.page, &input).await;
        running.page.send(ws::Message::Text(HOLD.into())).await;
        running
            .page
            .send(ws::Message::Text(
                r#"{"type":"message","text":"typed message"}"#.into(),
            ))
            .await;
        let went = Instant::now();
        running.send_and_go(&small_inputs(2)).await;
        for chunk in input {
            assert_eq!(
                received(&mut running.host).await,
                Some(Message::Input(chunk))
            );
            assert_eq!(
                received(&mut running.host).await,
                Some(Message::ConfirmHandled)
            );
        }

        for _ in 0..2 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            send(&mut running.host, Message::Handled).await;
        }
        timeout(SOON, running.relay).await.unwrap().unwrap();

        let waited = went.elapsed();
        assert!(
            waited >= settings.finish_limit && waited < settings.finish_limit + MARGIN,
            "left after {waited:?}"
        );
        let lines = log.lines();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].ends_with(
                "session work did not take all input of a page that went: \
                 3 inputs and messages not written, 1 progress marks not answered"
            ),
            "{lines:?}"
        );
        assert!(!log.text().contains("typed"), "{}", log.text());
    }

    #[tokio::test]
    async fn a_stopping_server_ends_the_wait_within_a_second() {
        let running = start(Settings::default(), 4).await;
        running.send_and_go(&filler()).await;
        assert!(!running.relay.is_finished());

        running.app.shutdown.cancel();

        timeout(HOST_CLOSE_TIMEOUT + MARGIN, running.relay)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn a_stopping_server_is_not_held_up_by_a_page_and_a_session_host_that_both_hang() {
        /// How long the server waits for its connections when it stops.
        const DRAIN: Duration = Duration::from_secs(2);
        let mut running = start(Settings::default(), 4).await;
        send_input(&running.page, &filler()).await;
        let page_takes = running.page.sent.max_capacity();
        for _ in 0..=page_takes {
            send(&mut running.host, Message::Output(b"x".to_vec())).await;
        }
        while running.page.sent.len() < page_takes {
            tokio::task::yield_now().await;
        }

        running.app.shutdown.cancel();

        timeout(DRAIN, running.relay).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_page_that_comes_back_types_after_what_the_old_connection_left() {
        let mut old = start(Settings::default(), 4).await;
        let left = filler();
        old.send_and_go(&left).await;

        let mut new = old.another(Settings::default()).await;
        new.page.send(input(b"new")).await;

        assert_nothing_received(&mut new.host).await;
        read_filler(&mut old.host, left).await;
        assert_eq!(received(&mut old.host).await, None);
        assert_nothing_received(&mut new.host).await;
        drop(old.host);
        assert_eq!(
            received(&mut new.host).await,
            Some(Message::Input(b"new".to_vec()))
        );
    }

    #[tokio::test]
    async fn late_input_of_the_old_connection_does_not_take_the_size_from_the_page_that_came_back()
    {
        let mut old = start(Settings::default(), 4).await;
        let left = filler();
        old.send_and_go(&left).await;

        let mut new = old.another(Settings::default()).await;
        new.page
            .send(ws::Message::Text(
                r#"{"type":"fit","cols":80,"rows":24}"#.into(),
            ))
            .await;

        // Input takes the size for its connection, so the request comes after all of it.
        read_filler(&mut old.host, left).await;
        assert_nothing_received(&mut new.host).await;
        drop(old.host);
        assert_eq!(received(&mut new.host).await, Some(Message::TakeSize(SIZE)));
    }

    #[tokio::test]
    async fn a_page_that_comes_back_goes_ahead_once_its_own_bound_passed() {
        let old = start(Settings::default(), 4).await;
        old.send_and_go(&filler()).await;
        let settings = Settings {
            finish_limit: Duration::from_secs(1),
            ..Settings::default()
        };
        let mut new = old.another(settings).await;

        let began = Instant::now();
        new.page.send(input(b"first")).await;
        assert_eq!(
            received(&mut new.host).await,
            Some(Message::Input(b"first".to_vec()))
        );
        assert!(
            began.elapsed() >= settings.finish_limit,
            "went ahead after {:?}",
            began.elapsed()
        );

        let again = Instant::now();
        new.page.send(input(b"second")).await;
        assert_eq!(
            received(&mut new.host).await,
            Some(Message::Input(b"second".to_vec()))
        );
        assert!(again.elapsed() < settings.finish_limit, "it waited again");
        assert!(!old.relay.is_finished());
    }

    #[tokio::test]
    async fn a_page_that_comes_back_before_the_old_one_counts_as_gone_does_not_wait() {
        let old = start(Settings::default(), 4).await;
        send_input(&old.page, &filler()).await;

        let mut new = old.another(Settings::default()).await;
        new.page.send(input(b"new")).await;

        assert_eq!(
            received(&mut new.host).await,
            Some(Message::Input(b"new".to_vec()))
        );
        assert!(!old.page.frames.is_closed());
    }

    #[tokio::test]
    async fn waiting_for_an_older_connection_is_no_stall_of_the_session_host() {
        let old = start(Settings::default(), 4).await;
        old.send_and_go(&filler()).await;
        let settings = Settings {
            stall_limit: Duration::from_millis(300),
            ..Settings::default()
        };
        let mut new = old.another(settings).await;
        new.send_and_go(&[b"new".to_vec()]).await;

        tokio::time::sleep(settings.stall_limit * 3).await;
        drop(old.host);

        assert_eq!(
            received(&mut new.host).await,
            Some(Message::Input(b"new".to_vec()))
        );
        assert_eq!(received(&mut new.host).await, None);
    }

    const FIT: &str = r#"{"type":"fit","cols":80,"rows":24}"#;

    fn text(frame: &str) -> ws::Message {
        ws::Message::Text(frame.into())
    }

    /// A relay whose session host can be joined again where the test accepts it, and whose page
    /// falls behind with the first output that is larger than its queue.
    struct Rejoinable {
        running: Running,
        listener: UnixListener,
        runtime_dir: tempfile::TempDir,
        info: Message,
    }

    const TINY_QUEUE: usize = 1000;

    fn tiny_queue() -> Settings {
        Settings {
            page_queue_bytes: TINY_QUEUE,
            ..Settings::default()
        }
    }

    impl Rejoinable {
        async fn start(info: Message, settings: Settings) -> Self {
            let runtime_dir = tempfile::tempdir().unwrap();
            let directory = SocketDirectory::new(runtime_dir.path().to_owned());
            let listener = UnixListener::bind(directory.socket_path(&target().name)).unwrap();
            let target = Target {
                directory,
                ..target()
            };
            let (state, app) = app();
            let capacity = 2 * OUTBOX_LIMIT_COUNT;
            let running = start_to(target, app, info.clone(), settings, capacity).await;
            Self {
                running: Running {
                    _state: Some(state),
                    ..running
                },
                listener,
                runtime_dir,
                info,
            }
        }

        /// Waits until the relay has read everything the page sent.
        async fn page_is_read(&self) {
            let reading = async {
                while self.running.page.unread() > 0 {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            };
            timeout(SOON, reading).await.expect("the page is read");
        }

        /// Has the page send input that the connection cannot hold, so that some of it waits.
        async fn fill(&self) -> Vec<Vec<u8>> {
            let filler = filler();
            send_input(&self.running.page, &filler).await;
            self.page_is_read().await;
            filler
        }

        /// Makes the page fall behind, and waits until the relay is leaving the connection.
        async fn fall_behind(&mut self) {
            send(
                &mut self.running.host,
                Message::Output(vec![b'x'; TINY_QUEUE + 1]),
            )
            .await;
            tokio::time::sleep(QUIET).await;
        }

        /// Takes everything the relay still writes to the connection it leaves, slowly.
        async fn read_to_the_end(&mut self) -> Vec<Message> {
            let mut messages = Vec::new();
            while let Some(message) = received(&mut self.running.host).await {
                messages.push(message);
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            messages
        }

        async fn assert_not_joined_again(&self) {
            assert!(timeout(QUIET, self.listener.accept()).await.is_err());
        }

        /// Accepts the relay's next connection, without describing the session yet.
        async fn accept(&self) -> UnixStream {
            let (mut host, _) = timeout(SOON, self.listener.accept())
                .await
                .expect("the session is joined again")
                .unwrap();
            protocol::accept(&mut host, &Hello::new(Role::SessionHost))
                .await
                .unwrap();
            host
        }

        async fn describe(&self, host: &mut UnixStream) {
            send(host, self.info.clone()).await;
            assert_eq!(received(host).await, Some(Message::Join));
        }

        /// Closes the connection the relay leaves, and goes on with the next one.
        async fn rejoin(&mut self) {
            self.running.host.shutdown().await.unwrap();
            let mut host = self.accept().await;
            self.describe(&mut host).await;
            self.running.host = host;
        }
    }

    fn inputs(chunks: &[Vec<u8>]) -> Vec<Message> {
        chunks.iter().cloned().map(Message::Input).collect()
    }

    #[tokio::test]
    async fn nothing_waiting_is_lost_or_reordered_over_an_overflow_rejoin() {
        let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
        let mut sent = inputs(&rejoinable.fill().await);
        rejoinable
            .running
            .page
            .send(text(r#"{"type":"message","text":"look"}"#))
            .await;
        rejoinable.running.page.send(text(FIT)).await;
        let small = small_inputs(100);
        send_input(&rejoinable.running.page, &small).await;
        sent.push(Message::Message {
            text: "look".into(),
        });
        sent.push(Message::TakeSize(SIZE));
        sent.extend(inputs(&small));
        rejoinable.page_is_read().await;

        let mut arrived = Vec::new();
        for meanwhile in [b"first round", b"other round"] {
            rejoinable.fall_behind().await;
            send_input(&rejoinable.running.page, &[meanwhile.to_vec()]).await;
            sent.push(Message::Input(meanwhile.to_vec()));
            arrived.extend(rejoinable.read_to_the_end().await);
            assert!(arrived.len() < filler().len(), "the filler did not wait");
            rejoinable.rejoin().await;
            // The next connection fills up before the page falls behind on it.
            tokio::time::sleep(QUIET).await;
        }
        while arrived.len() < sent.len() {
            arrived.push(received(&mut rejoinable.running.host).await.unwrap());
        }

        assert!(arrived == sent, "input was lost or reordered");
        assert_nothing_received(&mut rejoinable.running.host).await;
    }

    #[tokio::test]
    async fn holds_and_releases_keep_their_places_over_an_overflow_rejoin() {
        let mut rejoinable = Rejoinable::start(confirming_session_info(), tiny_queue()).await;
        let filler = rejoinable.fill().await;
        for frame in [
            text(HOLD),
            input(b"path"),
            text(RELEASE),
            input(b"between"),
            text(HOLD),
            input(b"again"),
        ] {
            rejoinable.running.page.send(frame).await;
        }
        rejoinable.fall_behind().await;
        let read = rejoinable.read_to_the_end().await.len();
        assert!(may_deliver(&rejoinable.running.app, QUIET).await);
        rejoinable.rejoin().await;

        let host = &mut rejoinable.running.host;
        read_filler(host, filler[read..].to_vec()).await;
        for expected in [
            Message::Input(b"path".to_vec()),
            Message::ConfirmHandled,
            Message::Input(b"between".to_vec()),
            Message::Input(b"again".to_vec()),
        ] {
            assert_eq!(received(host).await, Some(expected));
        }
        send(host, Message::Handled).await;
        assert!(!may_deliver(&rejoinable.running.app, QUIET).await);
    }

    #[tokio::test]
    async fn a_hold_that_waits_for_its_turn_stays_first_over_an_overflow_rejoin() {
        let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
        let app = Arc::clone(&rejoinable.running.app);
        let delivery = app.prompt_turns.deliver(&target().name).await;
        rejoinable.running.page.send(text(HOLD)).await;
        rejoinable.running.page.send(input(b"path")).await;
        rejoinable.fall_behind().await;
        assert_eq!(rejoinable.read_to_the_end().await, []);
        rejoinable.rejoin().await;
        assert_nothing_received(&mut rejoinable.running.host).await;

        drop(delivery);

        assert_eq!(
            received(&mut rejoinable.running.host).await,
            Some(Message::Input(b"path".to_vec()))
        );
        assert!(!may_deliver(&app, QUIET).await);
    }

    #[tokio::test]
    async fn a_release_without_a_reply_goes_ahead_of_what_is_carried_over() {
        let mut rejoinable = Rejoinable::start(confirming_session_info(), tiny_queue()).await;
        hold_and_release(&mut rejoinable.running).await;
        rejoinable.fall_behind().await;
        rejoinable.running.page.send(input(b"later")).await;
        assert_eq!(rejoinable.read_to_the_end().await, []);

        rejoinable.rejoin().await;

        let host = &mut rejoinable.running.host;
        assert_eq!(received(host).await, Some(Message::ConfirmHandled));
        assert_eq!(
            received(host).await,
            Some(Message::Input(b"later".to_vec()))
        );
        assert!(!may_deliver(&rejoinable.running.app, QUIET).await);
        send(&mut rejoinable.running.host, Message::Handled).await;
        assert!(may_deliver(&rejoinable.running.app, SOON).await);
    }

    #[tokio::test]
    async fn input_sent_during_an_overflow_rejoin_is_typed_after_the_join() {
        let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
        rejoinable.fall_behind().await;
        rejoinable.running.page.send(input(b"leaving")).await;
        assert_eq!(rejoinable.read_to_the_end().await, []);
        rejoinable.running.host.shutdown().await.unwrap();
        let mut host = rejoinable.accept().await;
        rejoinable
            .running
            .page
            .send(text(r#"{"type":"message","text":"joining"}"#))
            .await;
        rejoinable.page_is_read().await;

        rejoinable.describe(&mut host).await;

        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"leaving".to_vec()))
        );
        assert_eq!(
            received(&mut host).await,
            Some(Message::Message {
                text: "joining".into()
            })
        );
        rejoinable.running.send_and_go(&[]).await;
        ends_once_closed(rejoinable.running.relay, host).await;
        let mut recorded: Vec<String> = rejoinable
            .running
            .app
            .events()
            .recorded_events()
            .unwrap()
            .into_iter()
            .map(|event| event["event"].as_str().unwrap().to_owned())
            .collect();
        recorded.sort();
        assert_eq!(recorded, ["key_input", "message"]);
    }

    #[tokio::test]
    async fn carried_input_is_sent_only_after_the_old_connection_handled_its_own() {
        let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
        let filler = rejoinable.fill().await;
        rejoinable.fall_behind().await;
        rejoinable.assert_not_joined_again().await;
        let read = rejoinable.read_to_the_end().await.len();
        assert!(read < filler.len(), "nothing waited");
        rejoinable.assert_not_joined_again().await;

        rejoinable.rejoin().await;

        read_filler(&mut rejoinable.running.host, filler[read..].to_vec()).await;
    }

    #[tokio::test]
    async fn carried_input_is_dropped_and_counted_when_the_old_connection_does_not_finish() {
        let at_the_stall_limit = Settings {
            stall_limit: LIMIT,
            ..tiny_queue()
        };
        let at_the_cap = Settings {
            finish_limit: LIMIT,
            ..tiny_queue()
        };
        for settings in [at_the_stall_limit, at_the_cap] {
            let log = Log::new();
            let mut rejoinable = Rejoinable::start(session_info(), settings).await;
            let filler = rejoinable.fill().await;
            let fell_behind = Instant::now();
            rejoinable.fall_behind().await;
            rejoinable.running.page.send(input(b"typed late")).await;
            rejoinable.running.page.send(text(FIT)).await;

            let mut host = rejoinable.accept().await;

            assert!(fell_behind.elapsed() >= LIMIT);
            rejoinable.describe(&mut host).await;
            assert_eq!(received(&mut host).await, Some(Message::TakeSize(SIZE)));
            assert_nothing_received(&mut host).await;
            rejoinable.running.page.send(input(b"typed anew")).await;
            assert_eq!(
                received(&mut host).await,
                Some(Message::Input(b"typed anew".to_vec()))
            );
            let old = &mut rejoinable.running.host;
            assert!(
                protocol::write_message(old, &Message::Output(b"x".to_vec()))
                    .await
                    .is_err(),
                "the old connection still stands"
            );
            let mut whole = 0;
            while let Ok(Some(Message::Input(_))) = protocol::read_message(old).await {
                whole += 1;
            }
            let lines = log.lines();
            assert_eq!(lines.len(), 1, "{lines:?}");
            let unwritten = format!(
                "a page that fell behind: {} inputs and messages not written",
                filler.len() - whole + 1
            );
            assert!(lines[0].ends_with(&unwritten), "{lines:?}, {whole} arrived");
            assert!(!log.text().contains("typed"), "{}", log.text());
        }
    }

    #[tokio::test]
    async fn input_waiting_for_a_connection_that_breaks_while_it_is_left_is_dropped() {
        let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
        rejoinable.fill().await;
        rejoinable.fall_behind().await;

        rejoinable.rejoin().await;

        assert_nothing_received(&mut rejoinable.running.host).await;
        rejoinable.running.page.send(input(b"new")).await;
        assert_eq!(
            received(&mut rejoinable.running.host).await,
            Some(Message::Input(b"new".to_vec()))
        );
    }

    #[tokio::test]
    async fn carried_input_is_dropped_and_counted_when_the_session_host_is_not_found() {
        let log = Log::new();
        let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
        rejoinable.fall_behind().await;
        rejoinable.running.page.send(input(b"typed late")).await;
        rejoinable.page_is_read().await;
        rejoinable.runtime_dir.close().unwrap();

        drop(rejoinable.running.host);

        assert_ended_without_exit_code(&mut rejoinable.running.page).await;
        let lines = log.lines();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].ends_with(": 1 inputs and messages not written"),
            "{lines:?}"
        );
        assert!(!log.text().contains("typed"), "{}", log.text());
    }

    /// When a page goes while the session is joined again.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum GoesWhile {
        Leaving,
        Joining,
    }

    #[tokio::test]
    async fn a_page_that_goes_during_an_overflow_rejoin_still_has_its_input_typed() {
        for goes_while in [GoesWhile::Leaving, GoesWhile::Joining] {
            for (size, written) in [
                (FIT, None),
                (r#"{"type":"release"}"#, Some(Message::ReleaseSize)),
            ] {
                let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
                let mut waiting = rejoinable.fill().await;
                rejoinable.fall_behind().await;
                rejoinable.running.page.send(text(size)).await;
                let last = [b"last".to_vec()];
                if goes_while == GoesWhile::Leaving {
                    rejoinable.running.send_and_go(&last).await;
                }
                waiting.drain(..rejoinable.read_to_the_end().await.len());
                rejoinable.running.host.shutdown().await.unwrap();
                let mut host = rejoinable.accept().await;
                if goes_while == GoesWhile::Joining {
                    rejoinable.running.send_and_go(&last).await;
                }
                let mut newer = rejoinable.running.another(Settings::default()).await;
                newer.page.send(input(b"newer")).await;

                rejoinable.describe(&mut host).await;
                send_much_output(&mut host).await;

                read_filler(&mut host, waiting).await;
                if written.is_some() {
                    assert_eq!(received(&mut host).await, written);
                }
                assert_eq!(
                    received(&mut host).await,
                    Some(Message::Input(b"last".to_vec()))
                );
                assert_eq!(received(&mut host).await, None);
                assert_nothing_received(&mut newer.host).await;
                ends_once_closed(rejoinable.running.relay, host).await;
                assert_eq!(
                    received(&mut newer.host).await,
                    Some(Message::Input(b"newer".to_vec()))
                );
            }
        }
    }

    #[tokio::test]
    async fn one_cap_from_when_the_page_went_covers_the_join_and_the_wait_after_it() {
        for describes in [false, true] {
            let log = Log::new();
            let settings = Settings {
                finish_limit: Duration::from_secs(1),
                ..tiny_queue()
            };
            let mut rejoinable = Rejoinable::start(session_info(), settings).await;
            rejoinable.fall_behind().await;
            rejoinable.running.host.shutdown().await.unwrap();
            let mut host = rejoinable.accept().await;
            let went = Instant::now();
            rejoinable
                .running
                .send_and_go(&[b"typed late".to_vec()])
                .await;
            tokio::time::sleep(settings.finish_limit / 2).await;
            if describes {
                rejoinable.describe(&mut host).await;
            }

            timeout(SOON, rejoinable.running.relay)
                .await
                .unwrap()
                .unwrap();

            let waited = went.elapsed();
            assert!(
                waited >= settings.finish_limit && waited < settings.finish_limit * 3 / 2,
                "left after {waited:?}"
            );
            let lines = log.lines();
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(!log.text().contains("typed"), "{}", log.text());
        }
    }

    #[tokio::test]
    async fn the_page_is_not_read_past_the_outbox_limit_while_joining_again() {
        let settings = Settings {
            page_silence_limit: LIMIT,
            ..tiny_queue()
        };
        let mut rejoinable = Rejoinable::start(session_info(), settings).await;
        rejoinable.fall_behind().await;
        let input = small_inputs(OUTBOX_LIMIT_COUNT + 20);
        send_input(&rejoinable.running.page, &input).await;

        tokio::time::sleep(LIMIT * 2).await;

        // It is read until one more waits than the limit allows.
        assert_eq!(rejoinable.running.page.unread(), 19);
        assert!(!rejoinable.running.relay.is_finished());
        rejoinable.rejoin().await;
        read_filler(&mut rejoinable.running.host, input).await;
        assert_eq!(rejoinable.running.page.unread(), 0);
    }

    #[tokio::test]
    async fn input_during_the_first_join_is_dropped() {
        let (_state, app) = app();
        let (page, page_handle) = StandInPage::new(4);
        let (connection, mut host) = connection();
        let _relay = spawn_relay(app, target(), Settings::default(), page, connection);
        page_handle.send(input(b"early")).await;
        while page_handle.unread() > 0 {
            tokio::task::yield_now().await;
        }

        send(&mut host, session_info()).await;

        assert_eq!(received(&mut host).await, Some(Message::Join));
        assert_nothing_received(&mut host).await;
        page_handle.send(input(b"later")).await;
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"later".to_vec()))
        );
    }

    #[tokio::test]
    async fn input_after_a_lost_connection_is_dropped() {
        let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
        rejoinable.fill().await;
        rejoinable.running.host.shutdown().await.unwrap();
        let mut host = rejoinable.accept().await;
        rejoinable.running.page.send(input(b"meanwhile")).await;
        rejoinable.page_is_read().await;

        rejoinable.describe(&mut host).await;

        assert_nothing_received(&mut host).await;
        rejoinable.running.page.send(input(b"later")).await;
        assert_eq!(
            received(&mut host).await,
            Some(Message::Input(b"later".to_vec()))
        );
    }

    #[tokio::test]
    async fn a_stopping_server_ends_an_overflow_rejoin_within_a_second() {
        for stops_while in [GoesWhile::Leaving, GoesWhile::Joining] {
            let log = Log::new();
            let mut rejoinable = Rejoinable::start(session_info(), tiny_queue()).await;
            rejoinable.fall_behind().await;
            rejoinable.running.page.send(input(b"typed late")).await;
            rejoinable.page_is_read().await;
            let mut _joining = None;
            if stops_while == GoesWhile::Joining {
                rejoinable.running.host.shutdown().await.unwrap();
                _joining = Some(rejoinable.accept().await);
            }

            rejoinable.running.app.shutdown.cancel();

            timeout(HOST_CLOSE_TIMEOUT + MARGIN, rejoinable.running.relay)
                .await
                .unwrap_or_else(|_| panic!("the relay goes on {stops_while:?}"))
                .unwrap();
            assert_eq!(log.lines(), Vec::<String>::new());
        }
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
