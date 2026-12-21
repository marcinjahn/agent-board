//! The session's event loop: the one task that owns the session's state, and the orderly
//! shutdown that ends it.

use std::future;
use std::io;
use std::os::fd::BorrowedFd;
use std::os::raw::c_int;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Duration;

use tokio::process::Child;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::mpsc;
use tokio::time::{Instant, Sleep, timeout};

use super::connection::{Opening, Request, Served};
use super::exit;
use super::master::Master;
use super::message_box;
use super::queries::{Filtered, QueryFilter};
use super::sizing::{self, Change, GoneOwnerReview, Handover, OwnerReason, Review};
use super::viewers::{self, Connection, Delivery, LAUNCHING, Screen, ViewerId, Viewers};
use crate::Size;
use crate::error_file::{ErrorReport, OutputTail};
use crate::protocol::{Message, SessionInfo, SessionLocation, ViewerInfo, ViewerKind};
use crate::recording::{Recorder, RecordingError};
use crate::snapshot::Snapshotter;
use crate::socket_dir::SessionName;
use crate::terminal::{self, OutputPermit, RawMode, TerminalEvent, TerminalGone, TerminalLink};

const READ_CHUNK: usize = 64 * 1024;
/// How long output must pause after the program exits before the session ends, since a
/// descendant may still hold the terminal open.
const QUIET_AFTER_EXIT: Duration = Duration::from_millis(200);
/// How long the launching terminal and the connections are given to take their last messages.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(1);

/// Why the session ended.
#[derive(Debug)]
pub(super) enum Ending {
    /// The program exited with this code.
    Exited(u8),
    /// The session host was told to stop by a signal; the code is `128 + signal`.
    Signalled(u8),
    Failed(io::Error),
}

impl Ending {
    fn exit_code(&self) -> u8 {
        match self {
            Self::Exited(code) | Self::Signalled(code) => *code,
            Self::Failed(_) => 1,
        }
    }
}

/// How a session went, once it has ended.
pub(super) struct Finished {
    pub(super) ending: Ending,
    /// The end of the program's raw output.
    output_tail: OutputTail,
    /// Whether a board server completed the handshake with the session.
    server_connected: bool,
}

impl Finished {
    /// What the launcher of session `name` leaves for the board server that asked for it, when the
    /// program ended before any board server connected.
    pub(super) fn report(&self, name: &SessionName) -> Option<ErrorReport> {
        match self.ending {
            Ending::Exited(code) if !self.server_connected => {
                Some(ErrorReport::ended(name, code, self.output_tail.as_bytes()))
            }
            _ => None,
        }
    }
}

/// The signals the session host handles. Each has a handler, never an ignored disposition, so the
/// program starts with every signal at its default.
#[derive(Debug)]
pub(super) struct Signals {
    window_change: Signal,
    hang_up: Signal,
    terminate: Signal,
    interrupt: Signal,
    quit: Signal,
}

impl Signals {
    pub(super) fn install() -> io::Result<Self> {
        Ok(Self {
            window_change: signal(SignalKind::window_change())?,
            hang_up: signal(SignalKind::hangup())?,
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
            quit: signal(SignalKind::quit())?,
        })
    }
}

/// What a session tells about itself besides its size and viewers, fixed when it started.
#[derive(Debug, Clone)]
pub(super) struct Identity {
    pub(super) name: SessionName,
    pub(super) location: SessionLocation,
    pub(super) directory: PathBuf,
    pub(super) program_pid: u32,
    /// The session host's own process id followed by its ancestors, nearest first.
    pub(super) session_host_pids: Vec<u32>,
}

impl Identity {
    fn info(
        &self,
        size: Size,
        viewers: Vec<ViewerInfo>,
        size_owner: Option<ViewerId>,
    ) -> SessionInfo {
        SessionInfo {
            name: self.name.to_string(),
            location: self.location,
            directory: self.directory.to_string_lossy().into_owned(),
            program_pid: self.program_pid,
            session_host_pids: self.session_host_pids.clone(),
            size,
            viewers,
            size_owner: size_owner.map(|id| id.0),
        }
    }
}

/// What the event loop is given when the program has started.
pub(super) struct Parts<'fd> {
    pub(super) identity: Identity,
    /// The launching terminal's standard input.
    pub(super) terminal: BorrowedFd<'fd>,
    pub(super) raw_mode: RawMode,
    pub(super) link: TerminalLink,
    pub(super) master: Arc<Master>,
    pub(super) input: mpsc::UnboundedSender<Vec<u8>>,
    pub(super) requests: mpsc::Receiver<Request>,
    pub(super) child: Child,
    pub(super) signals: Signals,
    pub(super) recorder: Option<Recorder>,
    pub(super) size: Size,
}

/// The program's next output, read once the launching terminal had room for it.
enum MasterOutput {
    Read {
        read: io::Result<usize>,
        /// Room for the output in the launching terminal's queue, while it is attached.
        room: Option<OutputPermit>,
    },
    /// The launching terminal stopped taking output.
    LaunchingTerminalGone,
}

pub(super) struct Session<'fd> {
    identity: Identity,
    terminal: BorrowedFd<'fd>,
    raw_mode: RawMode,
    viewers: Viewers,
    master: Arc<Master>,
    master_open: bool,
    buffer: Vec<u8>,
    input: mpsc::UnboundedSender<Vec<u8>>,
    requests: mpsc::Receiver<Request>,
    child: Child,
    exited: Option<u8>,
    quiet: Option<Pin<Box<Sleep>>>,
    /// Wakes the loop when the size of a browser owner that left is due to be handed over.
    gone_owner_wait: Option<Pin<Box<Sleep>>>,
    signals: Signals,
    snapshotter: Snapshotter,
    filter: QueryFilter,
    recorder: Option<Recorder>,
    output_tail: OutputTail,
    server_connected: bool,
    /// The size every viewer is told about.
    size: Size,
}

impl<'fd> Session<'fd> {
    pub(super) fn new(parts: Parts<'fd>) -> Self {
        Self {
            identity: parts.identity,
            terminal: parts.terminal,
            raw_mode: parts.raw_mode,
            viewers: Viewers::new(parts.link, parts.size),
            master: parts.master,
            master_open: true,
            buffer: vec![0; READ_CHUNK],
            input: parts.input,
            requests: parts.requests,
            child: parts.child,
            exited: None,
            quiet: None,
            gone_owner_wait: None,
            signals: parts.signals,
            snapshotter: Snapshotter::new(parts.size),
            filter: QueryFilter::new(),
            recorder: parts.recorder,
            output_tail: OutputTail::new(),
            server_connected: false,
            size: parts.size,
        }
    }

    /// Runs the session until it ends, then shuts it down in order: the connections and the
    /// launching terminal, the terminal settings and the recording.
    pub(super) async fn run(mut self) -> Finished {
        let ending = loop {
            if let Some(ending) = self.step().await {
                break ending;
            }
            self.record_owners_left();
            if let Err(error) = self.review_gone_owner() {
                break Ending::Failed(error);
            }
        };
        self.shut_down(&ending).await;
        Finished {
            ending,
            output_tail: self.output_tail,
            server_connected: self.server_connected,
        }
    }

    async fn step(&mut self) -> Option<Ending> {
        let room = self.viewers.output_room();
        let waiting_room = self.viewers.waiting_room();
        tokio::select! {
            output = next_output(&self.master, &mut self.buffer, room), if self.master_open => {
                self.on_master_output(output).await
            }
            room = reserved(waiting_room) => {
                match room {
                    Ok(room) => self.viewers.write_launching(room, &[]),
                    Err(TerminalGone) => self.hang_up().await,
                }
                None
            }
            event = terminal_event(&mut self.viewers) => match event {
                Some(event) => self.on_terminal_event(event).await.err().map(Ending::Failed),
                None => None,
            },
            Some(request) = self.requests.recv() => self.on_request(request).await,
            status = self.child.wait(), if self.exited.is_none() => self.on_exit(status),
            () = elapsed(&mut self.quiet) => self.exited.map(Ending::Exited),
            () = elapsed(&mut self.gone_owner_wait) => None,
            Some(()) = self.signals.window_change.recv() => {
                self.on_window_change().err().map(Ending::Failed)
            }
            Some(()) = self.signals.hang_up.recv() => {
                self.hang_up().await;
                None
            }
            Some(()) = self.signals.terminate.recv() => Some(terminated(SignalKind::terminate())),
            Some(()) = self.signals.interrupt.recv() => Some(terminated(SignalKind::interrupt())),
            Some(()) = self.signals.quit.recv() => Some(terminated(SignalKind::quit())),
        }
    }

    async fn on_master_output(&mut self, output: MasterOutput) -> Option<Ending> {
        let (read, room) = match output {
            MasterOutput::Read { read, room } => (read, room),
            MasterOutput::LaunchingTerminalGone => {
                self.hang_up().await;
                return None;
            }
        };
        match read {
            Ok(0) => {
                self.master_open = false;
                let held = self.filter.flush();
                self.deliver(&held, room);
                self.exited.map(Ending::Exited)
            }
            Ok(length) => {
                let chunk = self.buffer[..length].to_vec();
                self.relay_output(&chunk, room);
                if let Some(quiet) = &mut self.quiet {
                    quiet.as_mut().reset(Instant::now() + QUIET_AFTER_EXIT);
                }
                // Following the output takes time: while the program has more ready, nothing
                // else would run, and the viewers' writers would fall behind their queues.
                tokio::task::yield_now().await;
                None
            }
            Err(error) => Some(Ending::Failed(error)),
        }
    }

    /// Feeds the snapshotter, the recording and the output tail before any viewer is sent the chunk,
    /// so that the snapshot covers everything a viewer has seen. Nothing here waits for a viewer.
    fn relay_output(&mut self, chunk: &[u8], room: Option<OutputPermit>) {
        self.output_tail.push(chunk);
        self.snapshotter.feed(chunk);
        self.record(|recorder| recorder.output(chunk));
        let output = self.filter.filter(chunk);
        self.deliver(&output, room);
    }

    /// Sends a step of the program's output to every viewer that is shown it, the launching
    /// terminal through `room`: the responder gets all of it, every other viewer the output
    /// without terminal queries.
    fn deliver(&mut self, output: &Filtered, room: Option<OutputPermit>) {
        if let Some(room) = room {
            let responder = self.viewers.responder() == Some(LAUNCHING);
            self.viewers
                .write_launching(room, viewers::share(output, responder));
        }
        for id in self.viewers.broadcast_output(output) {
            self.resynchronise(id);
        }
    }

    /// Brings a viewer whose queue overflowed back to the session's current state: the size, the
    /// screen or the notice it is shown, and whether it is the responder. Whatever was dropped with
    /// its queue is covered by that.
    fn resynchronise(&mut self, id: ViewerId) {
        let notice = self.viewers.noticed(id).then(|| self.notice(id)).flatten();
        if let Some(notice) = notice {
            self.viewers
                .catch_up(id, true, self.size, Screen::Notice(&notice));
        } else {
            let snapshot = self.catch_up();
            self.viewers
                .catch_up(id, true, self.size, Screen::Snapshot(&snapshot));
        }
    }

    /// Sends `message`, which tells viewer `id` of the session's current state, unless the viewer's
    /// queue overflowed: the resynchronisation that follows tells it all already.
    fn send_or_resynchronise(&mut self, id: ViewerId, message: Message) {
        if self.viewers.send(id, message) == Delivery::Overflowed {
            self.resynchronise(id);
        }
    }

    /// What brings a terminal of default modes and the session size to the session's current
    /// modes and screen.
    fn catch_up(&self) -> Vec<u8> {
        self.snapshotter.snapshot()
    }

    async fn on_terminal_event(&mut self, event: TerminalEvent) -> io::Result<()> {
        match event {
            TerminalEvent::Input(bytes) => self.on_input(LAUNCHING, bytes),
            TerminalEvent::Gone => {
                self.hang_up().await;
                Ok(())
            }
        }
    }

    /// Delivers viewer `id`'s input to the program. Typing at a desktop viewer takes the size, and
    /// so does its report of gaining the focus; the typed input that takes it is not delivered
    /// while the viewer is shown the notice, as it was typed without the program's screen in
    /// sight. A focus report is always delivered, as the program asked for it.
    fn on_input(&mut self, id: ViewerId, bytes: Vec<u8>) -> io::Result<()> {
        match self.viewers.kind(id) {
            Some(ViewerKind::Desktop) if sizing::takes_size(&bytes) => {
                let noticed = self.viewers.noticed(id);
                self.take_size_at_desktop_viewer(id, OwnerReason::Typed)?;
                if noticed {
                    return Ok(());
                }
            }
            Some(ViewerKind::Desktop) if sizing::reports_focus_in(&bytes) => {
                self.take_size_at_desktop_viewer(id, OwnerReason::FocusReport)?;
            }
            Some(ViewerKind::Desktop) => {}
            Some(ViewerKind::Browser) => self.on_browser_input(id)?,
            None => return Ok(()),
        }
        let _ = self.input.send(bytes);
        Ok(())
    }

    /// Makes desktop viewer `id` the size owner, at its terminal's size.
    fn take_size_at_desktop_viewer(&mut self, id: ViewerId, reason: OwnerReason) -> io::Result<()> {
        let size = self.viewers.size(id);
        let change = self
            .viewers
            .owner_mut()
            .take(id, ViewerKind::Desktop, size, reason);
        self.apply(change).map(drop)
    }

    fn on_browser_input(&mut self, id: ViewerId) -> io::Result<()> {
        let desktop_attached = self.viewers.has_desktop_viewer();
        let change = self.viewers.owner_mut().browser_input(id, desktop_attached);
        self.apply(change).map(drop)
    }

    fn on_take_size(&mut self, id: ViewerId, size: Size) -> io::Result<()> {
        if self.viewers.kind(id) != Some(ViewerKind::Browser) {
            return Ok(());
        }
        let change = self.viewers.owner_mut().take(
            id,
            ViewerKind::Browser,
            Some(size),
            OwnerReason::PageAsked,
        );
        self.apply(change).map(drop)
    }

    fn on_release_size(&mut self, id: ViewerId) -> io::Result<()> {
        if self.viewers.kind(id) != Some(ViewerKind::Browser) {
            return Ok(());
        }
        let change = self.viewers.owner_mut().browser_gave_up(id);
        self.apply(change).map(drop)
    }

    /// Hands the size of a browser owner that gave it up or left to a desktop viewer once that is
    /// due, at the desktop viewer's terminal size, or arms the wake-up for when it will be.
    fn review_gone_owner(&mut self) -> io::Result<()> {
        let desktop_viewers = self.viewers.desktop_viewers();
        let outcome = self
            .viewers
            .owner_mut()
            .review_gone_owner(Instant::now(), &desktop_viewers);
        match outcome {
            GoneOwnerReview::Nothing => {
                self.gone_owner_wait = None;
                Ok(())
            }
            GoneOwnerReview::WakeAt(due) => {
                match &mut self.gone_owner_wait {
                    Some(wait) if wait.deadline() == due && !wait.is_elapsed() => {}
                    Some(wait) => wait.as_mut().reset(due),
                    None => self.gone_owner_wait = Some(Box::pin(tokio::time::sleep_until(due))),
                }
                Ok(())
            }
            GoneOwnerReview::HandTo(id) => {
                self.gone_owner_wait = None;
                self.take_size_at_desktop_viewer(id, OwnerReason::HandedOver)
            }
        }
    }

    /// Records a change of the size owner, tells the previous and the new responder, and applies
    /// the size the session takes. Returns whether the session size changed.
    fn apply(&mut self, change: Change) -> io::Result<bool> {
        if let Some(handover) = change.handover {
            self.record_owner(handover);
            for (id, responder) in [(handover.from, false), (handover.to, true)] {
                // The launching terminal answers queries without being told.
                if let Some(id) = id.filter(|&id| id != LAUNCHING) {
                    self.send_or_resynchronise(id, Message::Responder { responder });
                }
            }
        }
        match change.size {
            Some(size) => self.set_size(size),
            None => Ok(false),
        }
    }

    /// Drops the launching terminal and carries on without it, leaving the terminal clean where it
    /// is still there.
    async fn hang_up(&mut self) {
        let Some((link, waiting)) = self.viewers.take_launching() else {
            return;
        };
        release_terminal(link, [waiting, self.snapshotter.ledger().reset()].concat()).await;
        let _ = self.raw_mode.restore();
    }

    fn on_window_change(&mut self) -> io::Result<()> {
        if self.viewers.launching().is_none() {
            return Ok(());
        }
        // A terminal that cannot report its size is going away, which its link reports.
        match terminal::window_size(self.terminal) {
            Ok(size) => {
                self.viewers.set_launching_size(size);
                self.on_viewer_size(LAUNCHING, ViewerKind::Desktop, size)
            }
            Err(_) => Ok(()),
        }
    }

    /// Viewer `id`'s terminal is now `size`: the session follows the owner's desktop terminal, and
    /// any other desktop viewer is shown the notice or caught up as it now fits.
    fn on_viewer_size(&mut self, id: ViewerId, kind: ViewerKind, size: Size) -> io::Result<()> {
        let change = self.viewers.owner().resized(id, kind, size);
        let resized = self.apply(change)?;
        if !resized && kind == ViewerKind::Desktop {
            self.review_notice(id);
        }
        Ok(())
    }

    /// Shows desktop viewer `id` the notice, or catches it up, as its size against the session
    /// size calls for.
    fn review_notice(&mut self, id: ViewerId) {
        let noticed = self.viewers.noticed(id);
        match sizing::review(noticed, self.viewers.size(id), self.size) {
            Review::Unchanged => {}
            Review::Notice => {
                if !noticed {
                    self.viewers
                        .start_notice(id, self.snapshotter.ledger().reset());
                }
                self.show_notice(id);
            }
            Review::CatchUp => {
                let snapshot = self.catch_up();
                self.viewers.end_notice(id, &snapshot);
            }
        }
    }

    /// Shows desktop viewer `id` the notice for its size and the session size.
    fn show_notice(&mut self, id: ViewerId) {
        if let Some(notice) = self.notice(id)
            && self.viewers.show_notice(id, notice) == Delivery::Overflowed
        {
            self.resynchronise(id);
        }
    }

    /// The notice for viewer `id`'s size and the session size, once the viewer has reported its
    /// size.
    fn notice(&self, id: ViewerId) -> Option<Vec<u8>> {
        let size = self.viewers.size(id)?;
        Some(sizing::notice(size, self.size, &self.identity.name))
    }

    async fn on_request(&mut self, request: Request) -> Option<Ending> {
        let handled = match request {
            Request::Open(opening) => {
                self.open(opening);
                Ok(())
            }
            Request::Input { id, bytes } => self.on_input(id, bytes),
            Request::TakeSize { id, size } => self.on_take_size(id, size),
            Request::ReleaseSize { id } => self.on_release_size(id),
            Request::Join { id } => {
                self.join(id, ViewerKind::Browser);
                Ok(())
            }
            Request::ViewerSize { id, size } => match self.viewers.set_size(id, size) {
                Some(kind) => self.on_viewer_size(id, kind, size),
                None => Ok(()),
            },
            Request::Message { id, text } => self.on_message(id, &text),
            Request::Detach { id } => {
                self.detach(id).await;
                Ok(())
            }
            Request::Closed { id } => {
                self.viewers.remove(id);
                Ok(())
            }
        };
        handled.err().map(Ending::Failed)
    }

    /// Registers a connection and tells it about the session before anything else; a desktop
    /// viewer joins in the same step.
    fn open(&mut self, opening: Opening) {
        let Opening {
            role,
            queue,
            writer,
            reply,
        } = opening;
        let info = self
            .identity
            .info(self.size, self.viewers.info(), self.viewers.responder());
        let id = self.viewers.connect(queue, writer);
        if reply.send(id).is_err() {
            self.viewers.remove(id);
            return;
        }
        self.viewers.send(id, Message::SessionInfo(info));
        match role {
            Served::DesktopViewer => self.join(id, ViewerKind::Desktop),
            Served::Listing => self.viewers.let_go(id, None),
            Served::Server => self.server_connected = true,
            Served::Detach => {}
        }
    }

    /// Delivers a browser viewer's message to the program as one paste, followed by Enter.
    fn on_message(&mut self, id: ViewerId, text: &str) -> io::Result<()> {
        if self.viewers.kind(id) != Some(ViewerKind::Browser) {
            return Ok(());
        }
        self.on_browser_input(id)?;
        let input = message_box::encode(
            text,
            self.snapshotter.ledger().bracketed_paste(),
            self.snapshotter.ledger().kitty_flags(),
        );
        let _ = self.input.send(input);
        Ok(())
    }

    /// Lets go of every desktop viewer, the launching terminal included, and tells the connection
    /// that asked how many there were. The session carries on.
    async fn detach(&mut self, id: ViewerId) {
        let connections = self.viewers.take_desktop_connections();
        let launching = self.viewers.launching().is_some();
        let count = connections.len() + usize::from(launching);
        let detached = Message::Detached {
            desktop_viewers: u32::try_from(count).unwrap_or(u32::MAX),
        };
        for connection in connections {
            // The writer ends by itself once it has written the message.
            drop(connection.close_after(Some(detached.clone())));
        }
        if launching {
            self.let_go_launching_terminal().await;
        }
        self.viewers.send(id, detached);
    }

    /// Stops the session serving the launching terminal and tells it so. It stays the session
    /// host's terminal in raw mode, so that no key typed there can signal or suspend the session
    /// host; what is typed is read and thrown away.
    async fn let_go_launching_terminal(&mut self) {
        let farewell = farewell(&self.snapshotter.ledger().reset(), &self.identity.name);
        if let Some((link, waiting)) = self.viewers.let_go_launching() {
            let _ = timeout(RELEASE_TIMEOUT, link.write([waiting, farewell].concat())).await;
        }
    }

    /// Registers the viewer and queues its catch-up and whether it is the responder in one step, so
    /// that it is sent every output chunk the catch-up does not cover, and no other.
    fn join(&mut self, id: ViewerId, kind: ViewerKind) {
        if !self.viewers.join(id, kind) {
            return;
        }
        if kind == ViewerKind::Desktop
            && let Some(handover) = self.viewers.owner_mut().desktop_joined(id)
        {
            self.record_owner(handover);
        }
        let snapshot = self.catch_up();
        self.viewers
            .catch_up(id, false, self.size, Screen::Snapshot(&snapshot));
    }

    /// Makes `size` the session size, tells every viewer and shows every desktop viewer the notice
    /// or its screen as it now fits. Returns whether the size changed.
    fn set_size(&mut self, size: Size) -> io::Result<bool> {
        if size == self.size {
            return Ok(false);
        }
        self.master.set_size(size)?;
        self.record(|recorder| recorder.size_change(size));
        self.size = size;
        self.snapshotter.resize(size);
        for id in self.viewers.broadcast(&Message::Size(size)) {
            self.resynchronise(id);
        }
        for id in self.viewers.desktop_viewers() {
            self.review_notice(id);
        }
        Ok(true)
    }

    fn on_exit(&mut self, status: io::Result<ExitStatus>) -> Option<Ending> {
        let code = match status {
            Ok(status) => exit::exit_code(status),
            Err(error) => return Some(Ending::Failed(error)),
        };
        self.exited = Some(code);
        if !self.master_open {
            return Some(Ending::Exited(code));
        }
        self.quiet = Some(Box::pin(tokio::time::sleep(QUIET_AFTER_EXIT)));
        None
    }

    /// Records the size owner `handover` made, naming the new owner while it is still attached.
    fn record_owner(&mut self, handover: Handover) {
        let owner = handover
            .to
            .and_then(|id| Some((id.0, self.viewers.kind(id)?)));
        self.record(|recorder| recorder.owner_change(owner, handover.reason));
    }

    /// Records the changes of the size owner made by viewers leaving, which happen wherever a
    /// viewer is removed, so that they come before every event recorded after them.
    fn record_owners_left(&mut self) {
        for handover in self.viewers.take_owners_left() {
            self.write_recording(|recorder| recorder.owner_change(None, handover.reason));
        }
    }

    fn record(&mut self, write: impl FnOnce(&mut Recorder) -> Result<(), RecordingError>) {
        self.record_owners_left();
        self.write_recording(write);
    }

    /// A recording that fails to write is stopped, and the session carries on without it.
    fn write_recording(&mut self, write: impl FnOnce(&mut Recorder) -> Result<(), RecordingError>) {
        if let Some(recorder) = &mut self.recorder
            && write(recorder).is_err()
        {
            self.recorder = None;
        }
    }

    async fn shut_down(&mut self, ending: &Ending) {
        let exit = match ending {
            Ending::Exited(code) => Some(Message::Exit { exit_code: *code }),
            Ending::Signalled(_) | Ending::Failed(_) => None,
        };
        let held = self.filter.flush();
        let _ = self.viewers.broadcast_output(&held);
        self.viewers.queue_output_for_launching(&held);
        let connections = release_connections(self.viewers.take_connections(), exit);
        let launching = async {
            if let Some((link, waiting)) = self.viewers.take_launching() {
                release_terminal(link, [waiting, self.snapshotter.ledger().reset()].concat()).await;
            } else if let Some(link) = self.viewers.take_let_go() {
                release_terminal(link, Vec::new()).await;
            }
        };
        tokio::join!(connections, launching);
        let _ = self.raw_mode.restore();
        self.record_owners_left();
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.end(ending.exit_code());
        }
    }
}

/// What the launching terminal is written when it lets go: the reset of the modes the program
/// switched on, and how to rejoin.
fn farewell(reset: &[u8], name: &SessionName) -> Vec<u8> {
    let mut farewell = reset.to_vec();
    farewell.extend_from_slice(
        format!(
            "\r\nsession-board: this terminal has let go of session {name}, which carries on. \
             Rejoin it with: session-board attach {name}. You can close this terminal.\r\n"
        )
        .as_bytes(),
    );
    farewell
}

fn terminated(kind: SignalKind) -> Ending {
    let signal: c_int = kind.as_raw_value();
    Ending::Signalled(exit::signal_exit_code(signal))
}

/// Writes `reset` to the launching terminal and closes its link, giving up on a terminal that does
/// not take it in time.
async fn release_terminal(link: TerminalLink, reset: Vec<u8>) {
    let deadline = Instant::now() + RELEASE_TIMEOUT;
    if !reset.is_empty() {
        let _ = tokio::time::timeout_at(deadline, link.write(reset)).await;
    }
    link.close(deadline.saturating_duration_since(Instant::now()))
        .await;
}

/// Queues `exit` for every connection after everything else and closes them, then waits for
/// their writers, giving up on connections that do not take it all in time.
async fn release_connections(connections: Vec<Connection>, exit: Option<Message>) {
    let writers: Vec<_> = connections
        .into_iter()
        .map(|connection| connection.close_after(exit.clone()))
        .collect();
    let _ = tokio::time::timeout(RELEASE_TIMEOUT, async {
        for writer in writers {
            let _ = writer.await;
        }
    })
    .await;
}

/// Waits for room in the launching terminal's queue, while it is attached, and then reads the
/// program's output: a launching terminal that does not keep up holds the program up, and nothing
/// else.
async fn next_output(
    master: &Master,
    buffer: &mut [u8],
    room: Option<impl Future<Output = Result<OutputPermit, TerminalGone>>>,
) -> MasterOutput {
    let room = match room {
        Some(room) => match room.await {
            Ok(permit) => Some(permit),
            Err(TerminalGone) => return MasterOutput::LaunchingTerminalGone,
        },
        None => None,
    };
    MasterOutput::Read {
        read: master.read(buffer).await,
        room,
    }
}

/// The next event of the launching terminal, while it is a viewer. What is typed in it after it let
/// go is read and thrown away, and its hang-up is of no consequence: both give `None`.
async fn terminal_event(viewers: &mut Viewers) -> Option<TerminalEvent> {
    if let Some(link) = viewers.launching_mut() {
        return Some(link.event().await);
    }
    match viewers.let_go_mut() {
        Some(link) => {
            let _ = link.event().await;
            None
        }
        None => future::pending().await,
    }
}

/// Waits for room in the launching terminal's queue, while it is asked for.
async fn reserved(
    room: Option<impl Future<Output = Result<OutputPermit, TerminalGone>>>,
) -> Result<OutputPermit, TerminalGone> {
    match room {
        Some(room) => room.await,
        None => future::pending().await,
    }
}

async fn elapsed(timer: &mut Option<Pin<Box<Sleep>>>) {
    match timer {
        Some(timer) => timer.as_mut().await,
        None => future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_file::Outcome;

    #[test]
    fn the_farewell_resets_the_terminal_and_tells_how_to_rejoin() {
        let name: SessionName = "api".parse().unwrap();

        assert_eq!(
            String::from_utf8(farewell(b"\x1b[?2004l", &name)).unwrap(),
            "\x1b[?2004l\r\nsession-board: this terminal has let go of session api, which carries on. \
             Rejoin it with: session-board attach api. You can close this terminal.\r\n"
        );
    }

    #[test]
    fn the_session_information_holds_the_identity_the_size_and_the_viewers() {
        let identity = Identity {
            name: "api".parse().unwrap(),
            location: SessionLocation::Cage,
            directory: PathBuf::from("/home/user/code/api"),
            program_pid: 4242,
            session_host_pids: vec![4240, 4100, 1],
        };
        let size = Size {
            cols: 113,
            rows: 53,
        };
        let viewers = vec![ViewerInfo {
            id: 0,
            kind: ViewerKind::Desktop,
            launching: true,
        }];

        assert_eq!(
            identity.info(size, viewers.clone(), Some(LAUNCHING)),
            SessionInfo {
                name: "api".to_owned(),
                location: SessionLocation::Cage,
                directory: "/home/user/code/api".to_owned(),
                program_pid: 4242,
                session_host_pids: vec![4240, 4100, 1],
                size,
                viewers,
                size_owner: Some(0),
            }
        );
    }

    fn finished(ending: Ending, server_connected: bool) -> Finished {
        let mut output_tail = OutputTail::new();
        output_tail.push(b"\x1b[31mboom\x1b[0m\r\n");
        Finished {
            ending,
            output_tail,
            server_connected,
        }
    }

    #[test]
    fn a_program_that_ends_before_a_server_connected_is_reported_with_its_plain_output() {
        let name: SessionName = "api".parse().unwrap();

        let report = finished(Ending::Exited(3), false).report(&name).unwrap();

        assert_eq!(report.name, name);
        assert_eq!(
            report.outcome,
            Outcome::Ended {
                exit_code: 3,
                output: "boom\n".to_owned()
            }
        );
    }

    #[test]
    fn nothing_is_reported_once_a_server_connected_or_when_the_program_did_not_end_by_itself() {
        let name: SessionName = "api".parse().unwrap();
        let endings = [
            (Ending::Exited(0), true),
            (Ending::Exited(3), true),
            (Ending::Signalled(143), false),
            (Ending::Failed(io::Error::other("x")), false),
        ];

        for (ending, server_connected) in endings {
            let described = format!("{ending:?}, server connected: {server_connected}");

            let report = finished(ending, server_connected).report(&name);

            assert_eq!(report, None, "{described}");
        }
    }
}
