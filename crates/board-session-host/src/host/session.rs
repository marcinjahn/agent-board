//! The session's event loop: the one task that owns the session's state, and the orderly
//! shutdown that ends it.

use std::future;
use std::io;
use std::os::fd::BorrowedFd;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Duration;

use board_core::session_tag::SessionTag;
use tokio::process::Child;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::mpsc;
use tokio::time::{Instant, Sleep, timeout};

use super::connection::{Opening, Request, Served};
use super::exit;
use super::master::Master;
use super::message_box;
use super::queries::{Filtered, QueryFilter};
use super::shell::{Shell, ShellLimits};
use super::sizing::{self, Change, GoneOwnerReview, Handover, OwnerReason, Review};
use super::viewers::{self, Connection, Delivery, LAUNCHING, Screen, ViewerId, Viewers};
use crate::Size;
use crate::error_file::{ErrorReport, OutputTail};
use crate::protocol::{Message, SessionInfo, SessionKind, SessionLocation, ViewerInfo, ViewerKind};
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
/// The session host's own answer to a primary device attributes query: a VT100 with advanced video,
/// which promises the program nothing that a viewer's terminal may lack.
const DEVICE_ATTRIBUTES: &[u8] = b"\x1b[?1;2c";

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
    /// The end of the program's raw output, but for a shell, whose output is kept nowhere.
    output_tail: Option<OutputTail>,
    /// Whether a board server ever joined the session. One that only connected may have come to
    /// deliver a message, and shows nobody how the program ended.
    server_joined: bool,
}

impl Finished {
    /// What the launcher of session `name` leaves for the board server that asked for it, when the
    /// program ended before any board server joined the session.
    pub(super) fn report(&self, name: &SessionName) -> Option<ErrorReport> {
        match self.ending {
            Ending::Exited(code) if !self.server_joined => {
                let output = self
                    .output_tail
                    .as_ref()
                    .map_or(&[][..], OutputTail::as_bytes);
                Some(ErrorReport::ended(name, code, output))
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
    pub(super) kind: SessionKind,
    pub(super) location: SessionLocation,
    pub(super) directory: PathBuf,
    pub(super) program_pid: u32,
    /// The session host's own process id followed by its ancestors, nearest first.
    pub(super) session_host_pids: Vec<u32>,
    pub(super) takes_deliveries: bool,
    pub(super) resumed_start: Option<String>,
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
            kind: self.kind,
            location: self.location,
            directory: self.directory.to_string_lossy().into_owned(),
            program_pid: self.program_pid,
            session_host_pids: self.session_host_pids.clone(),
            size,
            viewers,
            size_owner: size_owner.map(|id| id.0),
            takes_deliveries: self.takes_deliveries,
            resumed_start: self.resumed_start.clone(),
        }
    }
}

/// The terminal a session was launched from.
pub(super) struct LaunchingTerminal<'fd> {
    pub(super) input: BorrowedFd<'fd>,
    pub(super) raw_mode: RawMode,
    pub(super) link: TerminalLink,
}

/// What the event loop is given when the program has started.
pub(super) struct Parts<'fd> {
    pub(super) identity: Identity,
    /// Absent when the session was started without a terminal.
    pub(super) launching: Option<LaunchingTerminal<'fd>>,
    pub(super) master: Arc<Master>,
    pub(super) input: mpsc::UnboundedSender<Vec<u8>>,
    pub(super) requests: mpsc::Receiver<Request>,
    pub(super) child: Child,
    pub(super) signals: Signals,
    pub(super) recorder: Option<Recorder>,
    pub(super) size: Size,
    /// Only for a shell, as is `record_path`.
    pub(super) shell_limits: ShellLimits,
    /// Where the record of the shell goes.
    pub(super) record_path: PathBuf,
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

/// The launching terminal's settings and size, which stay the session host's concern after the
/// terminal stopped being a viewer.
struct HostTerminal<'fd> {
    input: BorrowedFd<'fd>,
    raw_mode: RawMode,
}

pub(super) struct Session<'fd> {
    identity: Identity,
    terminal: Option<HostTerminal<'fd>>,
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
    output_tail: Option<OutputTail>,
    /// Present for a shell only.
    shell: Option<Shell>,
    server_joined: bool,
    /// The size every viewer is told about.
    size: Size,
}

impl<'fd> Session<'fd> {
    pub(super) fn new(parts: Parts<'fd>) -> Self {
        let (terminal, viewers) = match parts.launching {
            Some(LaunchingTerminal {
                input,
                raw_mode,
                link,
            }) => (
                Some(HostTerminal { input, raw_mode }),
                Viewers::new(link, parts.size),
            ),
            None => (None, Viewers::without_launching()),
        };
        let (snapshotter, output_tail, shell) = match parts.identity.kind {
            SessionKind::Shell => (
                Snapshotter::for_shell(parts.size),
                None,
                Some(Shell::started(
                    parts.identity.program_pid,
                    parts.record_path,
                    parts.shell_limits,
                )),
            ),
            SessionKind::Claude | SessionKind::Unknown => {
                (Snapshotter::new(parts.size), Some(OutputTail::new()), None)
            }
        };
        Self {
            identity: parts.identity,
            terminal,
            viewers,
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
            snapshotter,
            filter: QueryFilter::new(),
            recorder: parts.recorder,
            output_tail,
            shell,
            server_joined: false,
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
            self.note_viewers_left();
            if let Err(error) = self.review_gone_owner() {
                break Ending::Failed(error);
            }
        };
        self.shut_down(&ending).await;
        Finished {
            ending,
            output_tail: self.output_tail,
            server_joined: self.server_joined,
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
            () = elapsed(&mut self.quiet) => self.ending_after_exit(),
            () = elapsed(&mut self.gone_owner_wait) => None,
            () = shell_due(&mut self.shell) => {
                if let Some(shell) = &mut self.shell {
                    shell.on_due(self.viewers.is_any_attached(), &self.master);
                }
                None
            }
            Some(()) = self.signals.window_change.recv() => {
                self.on_window_change().err().map(Ending::Failed)
            }
            Some(()) = self.signals.hang_up.recv() => {
                self.hang_up().await;
                None
            }
            Some(()) = self.signals.terminate.recv() => {
                self.on_told_to_end(SignalKind::terminate())
            }
            Some(()) = self.signals.interrupt.recv() => {
                self.on_told_to_end(SignalKind::interrupt())
            }
            Some(()) = self.signals.quit.recv() => self.on_told_to_end(SignalKind::quit()),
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
                self.ending_after_exit()
            }
            Ok(length) => {
                let chunk = self.buffer[..length].to_vec();
                self.relay_output(&chunk, room);
                // A job may outlive a shell and go on printing, so the end of a shell waits for no pause.
                if let Some(quiet) = &mut self.quiet
                    && self.shell.is_none()
                {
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
        if let Some(output_tail) = &mut self.output_tail {
            output_tail.push(chunk);
        }
        self.snapshotter.feed(chunk);
        self.record(|recorder| recorder.output(chunk));
        let output = self.filter.filter(chunk);
        self.deliver(&output, room);
    }

    /// Sends a step of the program's output to every viewer that is shown it, the launching
    /// terminal through `room`: the responder gets all of it, every other viewer the output
    /// without terminal queries.
    ///
    /// The session host answers the program's device attributes queries itself where
    /// [`Self::answers_device_attributes`] says so.
    fn deliver(&mut self, output: &Filtered, room: Option<OutputPermit>) {
        if let Some(room) = room {
            let responder = self.viewers.responder() == Some(LAUNCHING);
            self.viewers
                .write_launching(room, viewers::share(output, responder));
        }
        let overflowed = self.viewers.broadcast_output(output);
        // Asked after the broadcast, which lets go of a viewer whose connection is closed.
        let responder = self.viewers.responder();
        // The snapshot an overflowed viewer gets instead of the output holds no query.
        let answered = responder.is_some_and(|id| !overflowed.contains(&id));
        for id in overflowed {
            self.resynchronise(id);
        }
        if self.answers_device_attributes(answered) {
            for _ in 0..output.device_attributes {
                // Fails only once the program's terminal is gone, and then nothing waits for it.
                let _ = self.input.send(DEVICE_ATTRIBUTES.to_vec());
            }
        }
    }

    /// Whether the session host answers device attributes queries that a viewer was sent if
    /// `answered`.
    ///
    /// A shell may wait seconds for the answer at every prompt, so it gets one whenever no viewer
    /// answers. A Claude session started without a terminal gets one only while no viewer is
    /// attached at all; one that a terminal launched never does, also after its viewers left.
    fn answers_device_attributes(&self, answered: bool) -> bool {
        match self.identity.kind {
            SessionKind::Shell => !answered,
            SessionKind::Claude => self.terminal.is_none() && !self.viewers.is_any_attached(),
            SessionKind::Unknown => false,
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

    /// Sends `message` to viewer `id`. When the viewer's queue overflowed, the resynchronisation
    /// that follows tells it all of the session's current state, and the queue keeps the rest.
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

    /// Makes desktop viewer `id` the size owner, at the size it counts with.
    fn take_size_at_desktop_viewer(&mut self, id: ViewerId, reason: OwnerReason) -> io::Result<()> {
        let size = self.viewers.counted_size(id);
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
        self.restore_terminal();
    }

    /// Writes back the settings the launching terminal had. It may be gone, and then has none.
    fn restore_terminal(&self) {
        if let Some(terminal) = &self.terminal {
            let _ = terminal.raw_mode.restore();
        }
    }

    fn on_window_change(&mut self) -> io::Result<()> {
        let Some(terminal) = &self.terminal else {
            return Ok(());
        };
        if self.viewers.launching().is_none() {
            return Ok(());
        }
        // A terminal that cannot report its size is going away, which its link reports.
        match terminal::window_size(terminal.input) {
            Ok(size) => {
                self.viewers.set_launching_size(size);
                self.on_viewer_size(LAUNCHING, ViewerKind::Desktop, size)
            }
            Err(_) => Ok(()),
        }
    }

    /// Viewer `id`'s terminal is now `size`: the session follows the owner's desktop terminal, and
    /// any other desktop viewer is shown the notice or caught up as it now fits.
    ///
    /// A desktop viewer of a session with a tag is always drawn anew: its line belongs in another
    /// row now, and some terminals give up the scroll region when they are resized.
    fn on_viewer_size(&mut self, id: ViewerId, kind: ViewerKind, size: Size) -> io::Result<()> {
        self.viewers.fit_tag_edge(id);
        let counted = self.viewers.counted_size(id).unwrap_or(size);
        let change = self.viewers.owner().resized(id, kind, counted);
        let resized = self.apply(change)?;
        if kind == ViewerKind::Desktop {
            if self.viewers.tag().is_some() {
                self.draw_anew(id);
            } else if !resized {
                self.review_notice(id);
            }
        }
        Ok(())
    }

    /// The session has `tag` from now on. A tag edge that appears or goes changes the size every
    /// desktop viewer counts with, and each is drawn anew; one that only changes its colour is
    /// drawn over.
    fn on_tag(&mut self, tag: Option<SessionTag>) -> io::Result<()> {
        let previous = self.viewers.tag();
        if tag == previous {
            return Ok(());
        }
        self.viewers.set_tag(tag);
        if tag.is_some() && previous.is_some() {
            for id in self.viewers.recolour_tag_edges() {
                self.resynchronise(id);
            }
            return Ok(());
        }
        let desktop_viewers = self.viewers.desktop_viewers();
        for &id in &desktop_viewers {
            self.viewers.fit_tag_edge(id);
        }
        for &id in &desktop_viewers {
            if let Some(size) = self.viewers.counted_size(id) {
                let change = self.viewers.owner().resized(id, ViewerKind::Desktop, size);
                self.apply(change)?;
            }
        }
        for id in desktop_viewers {
            self.draw_anew(id);
        }
        Ok(())
    }

    /// Draws desktop viewer `id` the notice or the session's screen, whichever its size calls for,
    /// whatever it shows now. One that has not reported its size yet is drawn once it does.
    fn draw_anew(&mut self, id: ViewerId) {
        let Some(size) = self.viewers.counted_size(id) else {
            return;
        };
        let noticed = self.viewers.noticed(id);
        let notice = match sizing::review(noticed, Some(size), self.size) {
            Review::Notice => self.notice(id),
            Review::CatchUp | Review::Unchanged => None,
        };
        let reset = self.snapshotter.ledger().reset();
        if let Some(notice) = notice {
            self.viewers
                .draw_anew(id, reset, self.size, Screen::Notice(&notice));
        } else {
            let snapshot = self.catch_up();
            self.viewers
                .draw_anew(id, reset, self.size, Screen::Snapshot(&snapshot));
        }
    }

    /// Shows desktop viewer `id` the notice, or catches it up, as its size against the session
    /// size calls for.
    fn review_notice(&mut self, id: ViewerId) {
        let noticed = self.viewers.noticed(id);
        match sizing::review(noticed, self.viewers.counted_size(id), self.size) {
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
            Request::Deliver { text } => {
                self.on_deliver(&text);
                Ok(())
            }
            Request::Tag { tag } => self.on_tag(tag),
            Request::ConfirmHandled { id } => {
                self.send_or_resynchronise(id, Message::Handled);
                Ok(())
            }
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
            peer_pid,
            queue,
            writer,
            reply,
        } = opening;
        let info = self
            .identity
            .info(self.size, self.viewers.info(), self.viewers.responder());
        let id = self.viewers.connect(queue, writer, peer_pid);
        if reply.send(id).is_err() {
            self.viewers.remove(id);
            return;
        }
        self.viewers.send(id, Message::SessionInfo(info));
        match role {
            Served::DesktopViewer => self.join(id, ViewerKind::Desktop),
            Served::Listing => self.viewers.let_go(id, None),
            Served::Server | Served::Detach => {}
        }
    }

    /// Delivers a browser viewer's message to the program as one paste, followed by Enter.
    fn on_message(&mut self, id: ViewerId, text: &str) -> io::Result<()> {
        if self.viewers.kind(id) != Some(ViewerKind::Browser) {
            return Ok(());
        }
        self.on_browser_input(id)?;
        self.write_message(text);
        Ok(())
    }

    /// Delivers the board server's own message as a viewer's is, on nobody's behalf: the size and
    /// the responder stay as they are.
    fn on_deliver(&self, text: &str) {
        if self.identity.takes_deliveries {
            self.write_message(text);
        }
    }

    /// Writes `text` to the program as one paste, followed by Enter.
    fn write_message(&self, text: &str) {
        let input = message_box::encode(
            text,
            self.snapshotter.ledger().bracketed_paste(),
            self.snapshotter.ledger().kitty_flags(),
        );
        let _ = self.input.send(input);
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
        self.server_joined |= kind == ViewerKind::Browser;
        if let Some(shell) = &mut self.shell {
            shell.attached(id, self.viewers.peer_pid(id), kind);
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
        let status = match status {
            Ok(status) => status,
            Err(error) => return Some(Ending::Failed(error)),
        };
        self.exited = Some(exit::exit_code(status));
        if let Some(shell) = &mut self.shell {
            shell.exited(status);
        }
        if !self.master_open {
            return self.ending_after_exit();
        }
        self.quiet = Some(Box::pin(tokio::time::sleep(QUIET_AFTER_EXIT)));
        None
    }

    /// How the session ends, once the program has exited.
    fn ending_after_exit(&self) -> Option<Ending> {
        let code = self.exited?;
        Some(match self.shell.as_ref().and_then(Shell::told_to_end) {
            Some(code) => Ending::Signalled(code),
            None => Ending::Exited(code),
        })
    }

    /// The session host was told to end by signal `kind`. A shell is ended first, and the session
    /// then ends as it does whenever its program has exited; any other session ends at once.
    fn on_told_to_end(&mut self, kind: SignalKind) -> Option<Ending> {
        let code = exit::signal_exit_code(kind.as_raw_value());
        let shell_goes_first = self
            .shell
            .as_mut()
            .is_some_and(|shell| shell.host_told_to_end(code));
        (!shell_goes_first).then_some(Ending::Signalled(code))
    }

    /// Tells the shell of the viewers that left, which happens wherever a viewer is removed.
    fn note_viewers_left(&mut self) {
        for id in self.viewers.take_viewers_left() {
            if let Some(shell) = &mut self.shell {
                shell.left(id);
            }
        }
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
        self.restore_terminal();
        self.record_owners_left();
        self.note_viewers_left();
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
            "\r\nagent-board: this terminal has let go of session {name}, which carries on. \
             Rejoin it with: agent-board attach {name}. You can close this terminal.\r\n"
        )
        .as_bytes(),
    );
    farewell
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

async fn shell_due(shell: &mut Option<Shell>) {
    match shell {
        Some(shell) => shell.due().await,
        None => future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    mod recorded_sizes;
    mod tag_edge;

    use std::net::Shutdown;
    use std::os::fd::{AsFd, OwnedFd};
    use std::process::Stdio;

    use rustix::fs::{Mode, OFlags};
    use tokio::io::AsyncWriteExt;
    use tokio::net::UnixStream;
    use tokio::process::{ChildStdin, Command};
    use tokio::sync::oneshot;

    use super::*;
    use crate::error_file::Outcome;
    use crate::host::connection;
    use crate::host::viewer_queue::ViewerQueue;
    use crate::protocol::{self, Hello, Role};
    use crate::pty::Pty;
    use crate::secret::SessionKey;
    use crate::test_support::Fixture;

    const SIZE: Size = Size { cols: 80, rows: 24 };
    const PATIENCE: Duration = Duration::from_secs(10);

    /// A pseudo-terminal with its slave side held open.
    struct Terminal {
        pty: Pty,
        slave: OwnedFd,
    }

    impl Terminal {
        fn open() -> Self {
            let pty = Pty::open(SIZE).unwrap();
            let slave = rustix::fs::open(
                pty.slave_path(),
                OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .unwrap();
            Self { pty, slave }
        }
    }

    /// A session whose input for the program goes to the test, and what the test needs to drive it.
    struct Stage<'fd> {
        session: Session<'fd>,
        input: mpsc::UnboundedReceiver<Vec<u8>>,
        requests: mpsc::Sender<Request>,
        /// The program exits with code 3 when this closes.
        program: ChildStdin,
        _program_terminal: OwnedFd,
        _fixture: Fixture,
    }

    fn stage(launching: &Terminal, takes_deliveries: bool) -> Stage<'_> {
        stage_of(SessionKind::Claude, Some(launching), takes_deliveries)
    }

    /// A shell, which no terminal launched.
    fn shell_stage() -> Stage<'static> {
        stage_of(SessionKind::Shell, None, false)
    }

    /// A Claude session that was started without a terminal.
    fn stage_without_terminal() -> Stage<'static> {
        stage_of(SessionKind::Claude, None, true)
    }

    fn stage_of(
        kind: SessionKind,
        launching: Option<&Terminal>,
        takes_deliveries: bool,
    ) -> Stage<'_> {
        let fixture = Fixture::new();
        let program_terminal = Terminal::open();
        let mut child = Command::new("sh")
            .args(["-c", "read -r line; exit 3"])
            .stdin(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let program = child.stdin.take().unwrap();
        let (input, written) = mpsc::unbounded_channel();
        let (requests, requests_queue) = mpsc::channel(8);
        let launching = launching.map(|launching| {
            let terminal = launching.slave.as_fd();
            LaunchingTerminal {
                input: terminal,
                raw_mode: RawMode::enter(terminal).unwrap(),
                link: TerminalLink::new(terminal, terminal).unwrap(),
            }
        });
        let session = Session::new(Parts {
            identity: Identity {
                name: "api".parse().unwrap(),
                kind,
                location: SessionLocation::Cage,
                directory: PathBuf::from("/home/user/code/api"),
                program_pid: 4242,
                session_host_pids: vec![4240],
                takes_deliveries,
                resumed_start: None,
            },
            launching,
            master: Arc::new(Master::new(program_terminal.pty.into_master()).unwrap()),
            input,
            requests: requests_queue,
            child,
            signals: Signals::install().unwrap(),
            recorder: None,
            size: SIZE,
            shell_limits: ShellLimits::default(),
            record_path: fixture.dir.record_path(&"api".parse().unwrap()),
        });
        Stage {
            session,
            input: written,
            requests,
            program,
            _program_terminal: program_terminal.slave,
            _fixture: fixture,
        }
    }

    impl Stage<'_> {
        async fn request(&mut self, request: Request) {
            assert!(self.session.on_request(request).await.is_none());
        }

        async fn deliver(&mut self, text: &str) {
            self.request(Request::Deliver {
                text: text.to_owned(),
            })
            .await;
        }

        /// Opens a server connection that has not joined.
        async fn connect_server(&mut self) -> ViewerId {
            self.connect_as(Served::Server).await
        }

        async fn connect_as(&mut self, role: Served) -> ViewerId {
            let (reply, id) = oneshot::channel();
            self.request(Request::Open(Opening {
                role,
                peer_pid: None,
                queue: ViewerQueue::new(),
                writer: tokio::spawn(async {}),
                reply,
            }))
            .await;
            id.await.unwrap()
        }

        async fn join_browser(&mut self) -> ViewerId {
            let id = self.connect_server().await;
            self.request(Request::Join { id }).await;
            id
        }

        /// Handles the next request that a connection made of the session.
        async fn handle_next(&mut self) {
            let request = self.session.requests.recv().await.unwrap();
            self.request(request).await;
        }

        fn info(&self) -> SessionInfo {
            let viewers = &self.session.viewers;
            self.session
                .identity
                .info(self.session.size, viewers.info(), viewers.responder())
        }

        /// Everything written to the program since the last call.
        fn written(&mut self) -> Vec<u8> {
            let mut written = Vec::new();
            while let Ok(bytes) = self.input.try_recv() {
                written.extend(bytes);
            }
            written
        }
    }

    /// Opens a server connection to the session behind `requests`, past the session information.
    async fn connect(requests: &mpsc::Sender<Request>) -> UnixStream {
        let (mut peer, host) = UnixStream::pair().unwrap();
        let session_key = SessionKey::random().unwrap().digest();
        tokio::spawn(connection::serve(host, Some(session_key), requests.clone()));
        protocol::open(&mut peer, &Hello::new(Role::Server))
            .await
            .unwrap();
        assert!(matches!(
            protocol::read_message(&mut peer).await.unwrap(),
            Some(Message::SessionInfo(_))
        ));
        peer
    }

    async fn send_deliver(peer: &mut UnixStream, text: &str) {
        let message = Message::Deliver {
            text: text.to_owned(),
        };
        protocol::write_message(peer, &message).await.unwrap();
    }

    #[tokio::test]
    async fn a_delivery_reaches_the_program_as_a_message_from_the_message_box_does() {
        for (modes, expected) in [
            ("", "yes\r"),
            ("\x1b[?2004h", "\x1b[200~yes\x1b[201~\r"),
            ("\x1b[>8u", "yes\x1b[13u"),
            ("\x1b[?2004h\x1b[>8u", "\x1b[200~yes\x1b[201~\x1b[13u"),
        ] {
            let launching = Terminal::open();
            let mut stage = stage(&launching, true);
            stage.session.snapshotter.feed(modes.as_bytes());

            stage.deliver("yes").await;
            let delivered = stage.written();
            let id = stage.join_browser().await;
            stage
                .request(Request::Message {
                    id,
                    text: "yes".to_owned(),
                })
                .await;

            assert_eq!(
                delivered.escape_ascii().to_string(),
                expected.as_bytes().escape_ascii().to_string()
            );
            assert_eq!(stage.written(), delivered, "{}", modes.escape_debug());
        }
    }

    #[tokio::test]
    async fn a_delivery_changes_neither_the_size_nor_its_owner_nor_the_viewers() {
        for (desktop, browser) in [(false, false), (true, false), (false, true), (true, true)] {
            let launching = Terminal::open();
            let mut stage = stage(&launching, true);
            if !desktop {
                stage.session.hang_up().await;
            }
            if browser {
                stage.join_browser().await;
            }
            let before = (stage.info(), stage.session.viewers.owner());

            stage.connect_server().await;
            stage.deliver("yes").await;

            let after = (stage.info(), stage.session.viewers.owner());
            assert_eq!(after, before, "desktop {desktop}, browser {browser}");
            assert_eq!(
                after.0.viewers.len(),
                usize::from(desktop) + usize::from(browser)
            );
            assert_eq!(stage.written(), b"yes\r");
        }
    }

    #[tokio::test]
    async fn a_shell_starts_without_viewers_and_the_first_one_takes_the_size() {
        let phone = Size { cols: 46, rows: 30 };
        let mut desktop = shell_stage();
        assert_eq!(
            (desktop.info().viewers, desktop.info().size_owner),
            (vec![], None)
        );

        let id = desktop.connect_as(Served::DesktopViewer).await;
        desktop
            .request(Request::ViewerSize { id, size: phone })
            .await;
        assert_eq!(desktop.info().size_owner, Some(id.0));
        assert_eq!(desktop.info().size, phone);

        let mut browser = shell_stage();
        let id = browser.join_browser().await;
        assert_eq!(browser.info().size_owner, None);
        browser.request(Request::TakeSize { id, size: phone }).await;
        assert_eq!(browser.info().size_owner, Some(id.0));
        assert_eq!(browser.info().size, phone);
    }

    #[tokio::test]
    async fn a_hang_up_and_a_window_change_leave_a_session_without_a_terminal_alone() {
        let mut stage = shell_stage();
        let before = stage.info();

        stage.session.hang_up().await;
        stage.session.on_window_change().unwrap();

        assert_eq!(stage.info(), before);
        assert_eq!(stage.written(), b"");
    }

    #[tokio::test]
    async fn a_shell_is_answered_each_device_attributes_query_once_while_no_viewer_responds() {
        let mut stage = shell_stage();

        stage.session.relay_output(b"prompt\x1b[", None);
        assert_eq!(stage.written(), b"");
        stage.session.relay_output(b"0c", None);
        assert_eq!(stage.written(), DEVICE_ATTRIBUTES);
        stage.session.relay_output(b"\x1b[c\x1b[c", None);
        assert_eq!(stage.written(), DEVICE_ATTRIBUTES.repeat(2));

        let id = stage.join_browser().await;
        stage.session.relay_output(b"\x1b[c", None);
        assert_eq!(stage.written(), DEVICE_ATTRIBUTES, "it only looks on");

        stage.request(Request::TakeSize { id, size: SIZE }).await;
        stage.session.relay_output(b"\x1b[c", None);
        assert_eq!(stage.written(), b"", "the viewer answers");

        stage.request(Request::Closed { id }).await;
        stage.session.relay_output(b"\x1b[c", None);
        assert_eq!(stage.written(), DEVICE_ATTRIBUTES);
    }

    #[tokio::test]
    async fn a_shell_is_answered_only_its_primary_device_attributes_query() {
        let mut stage = shell_stage();

        stage
            .session
            .relay_output(b"\x1b[6n\x1b[>c\x1b[?u\x1b]11;?\x07\x05", None);

        assert_eq!(stage.written(), b"");
    }

    #[tokio::test]
    async fn a_claude_session_launched_in_a_terminal_is_never_answered_by_its_session_host() {
        let launching = Terminal::open();
        let mut stage = stage(&launching, true);

        stage.session.relay_output(b"\x1b[c", None);
        stage.session.hang_up().await;
        assert!(stage.info().viewers.is_empty());
        stage.session.relay_output(b"\x1b[c", None);
        let id = stage.join_browser().await;
        stage.request(Request::Closed { id }).await;
        stage.session.relay_output(b"\x1b[0c", None);

        assert_eq!(stage.written(), b"");
    }

    #[tokio::test]
    async fn a_claude_session_without_a_terminal_is_answered_once_a_query_while_it_has_no_viewer() {
        let mut stage = stage_without_terminal();

        stage.session.relay_output(b"\x1b[", None);
        assert_eq!(stage.written(), b"");
        stage.session.relay_output(b"c", None);
        assert_eq!(stage.written(), DEVICE_ATTRIBUTES);
        stage.session.relay_output(b"\x1b[c text \x1b[0c", None);
        assert_eq!(stage.written(), DEVICE_ATTRIBUTES.repeat(2));

        // A connection that has not joined is no viewer.
        stage.connect_server().await;
        stage.session.relay_output(b"\x1b[c", None);
        assert_eq!(stage.written(), DEVICE_ATTRIBUTES);
    }

    #[tokio::test]
    async fn an_answer_keeps_its_place_among_what_else_is_written_to_the_program() {
        let mut stage = stage_without_terminal();

        stage.session.relay_output(b"\x1b[c", None);
        stage.deliver("yes").await;
        stage.session.relay_output(b"\x1b[0c", None);

        let expected = [DEVICE_ATTRIBUTES, b"yes\r", DEVICE_ATTRIBUTES].concat();
        assert_eq!(stage.written(), expected);
    }

    #[tokio::test]
    async fn a_claude_session_without_a_terminal_is_not_answered_while_a_viewer_is_attached() {
        for desktop in [false, true] {
            let mut stage = stage_without_terminal();
            let (id, takes_the_size) = if desktop {
                let id = stage.connect_as(Served::DesktopViewer).await;
                (id, Request::ViewerSize { id, size: SIZE })
            } else {
                let id = stage.join_browser().await;
                (id, Request::TakeSize { id, size: SIZE })
            };

            stage.session.relay_output(b"\x1b[c", None);
            assert_eq!(stage.written(), b"");
            stage.request(takes_the_size).await;
            assert_eq!(stage.info().size_owner, Some(id.0));
            stage.session.relay_output(b"\x1b[0c", None);
            assert_eq!(stage.written(), b"");

            stage.request(Request::Closed { id }).await;
            stage.session.relay_output(b"\x1b[c", None);
            assert_eq!(stage.written(), DEVICE_ATTRIBUTES);
        }
    }

    #[tokio::test]
    async fn a_viewer_that_joins_in_the_middle_of_a_query_leaves_no_answer_to_the_session_host() {
        let mut stage = stage_without_terminal();

        stage.session.relay_output(b"\x1b[", None);
        stage.join_browser().await;
        stage.session.relay_output(b"c", None);

        assert_eq!(stage.written(), b"");
    }

    #[tokio::test]
    async fn a_claude_session_without_a_terminal_is_answered_no_other_query() {
        let mut stage = stage_without_terminal();

        stage
            .session
            .relay_output(b"\x1b[>0q\x1b[?u\x1b]7501;?\x07\x1b[6n\x1b[>c", None);

        assert_eq!(stage.written(), b"");
    }

    #[tokio::test]
    async fn a_claude_session_without_a_terminal_has_nothing_that_only_a_shell_has() {
        let stage = stage_without_terminal();

        assert!(stage.session.shell.is_none());
        assert!(stage.session.output_tail.is_some());
        assert_eq!(stage.info().kind, SessionKind::Claude);
    }

    #[tokio::test]
    async fn a_session_that_does_not_take_deliveries_writes_none() {
        let launching = Terminal::open();
        let mut stage = stage(&launching, false);

        stage.deliver("yes").await;

        assert_eq!(stage.written(), b"");
    }

    #[tokio::test]
    async fn deliveries_are_written_in_order_and_each_connection_closes_once_its_own_are() {
        let launching = Terminal::open();
        let Stage {
            session,
            mut input,
            requests,
            program: _program,
            _program_terminal,
            _fixture,
        } = stage(&launching, true);
        let deliveries = async {
            for texts in [["one", "two"], ["three", "four"]] {
                let mut peer = connect(&requests).await;
                for text in texts {
                    send_deliver(&mut peer, text).await;
                }
                peer.shutdown().await.unwrap();

                assert_eq!(protocol::read_message(&mut peer).await.unwrap(), None);
                for text in texts {
                    assert_eq!(input.try_recv().unwrap(), format!("{text}\r").into_bytes());
                }
            }
        };

        tokio::select! {
            finished = session.run() => panic!("the session ended: {:?}", finished.ending),
            done = timeout(PATIENCE, deliveries) => done.unwrap(),
        }
    }

    #[tokio::test]
    async fn a_delivery_sent_after_the_reply_is_written_after_everything_sent_before_the_request() {
        const FRAMES: usize = 400;
        let launching = Terminal::open();
        let Stage {
            session,
            mut input,
            requests,
            program: _program,
            _program_terminal,
            _fixture,
        } = stage(&launching, true);
        let exchange = async {
            let mut page = connect(&requests).await;
            protocol::write_message(&mut page, &Message::Join)
                .await
                .unwrap();
            for _ in 0..FRAMES {
                protocol::write_message(&mut page, &Message::Input(b"x".to_vec()))
                    .await
                    .unwrap();
            }
            protocol::write_message(&mut page, &Message::ConfirmHandled)
                .await
                .unwrap();
            while protocol::read_message(&mut page).await.unwrap() != Some(Message::Handled) {}

            let mut server = connect(&requests).await;
            send_deliver(&mut server, "yes").await;

            let mut written = Vec::new();
            while !written.ends_with(b"\r") {
                written.extend(input.recv().await.unwrap());
            }
            assert_eq!(written, [vec![b'x'; FRAMES], b"yes\r".to_vec()].concat());
        };

        tokio::select! {
            finished = session.run() => panic!("the session ended: {:?}", finished.ending),
            done = timeout(PATIENCE, exchange) => done.unwrap(),
        }
    }

    /// What a session made of the input of a page that shut its connection down.
    struct ShutDown {
        /// Whether the page was still a viewer when its input came to be handled.
        still_a_viewer: bool,
        sent: Vec<u8>,
        written: Vec<u8>,
    }

    /// Has a page send input and shut its connection down, and the session handle the input only
    /// after it relayed output.
    async fn input_handled_after_output(shutdown: Shutdown) -> ShutDown {
        // More than the request channel holds, so that part of it is still on the socket.
        const INPUTS: u8 = 20;
        let launching = Terminal::open();
        let mut stage = stage(&launching, true);
        let requests = stage.requests.clone();
        let (mut page, ()) = tokio::join!(connect(&requests), stage.handle_next());
        protocol::write_message(&mut page, &Message::Join)
            .await
            .unwrap();
        stage.handle_next().await;
        assert_eq!(stage.info().viewers.len(), 2);

        let sent: Vec<u8> = (b'a'..).take(INPUTS.into()).collect();
        for &byte in &sent {
            protocol::write_message(&mut page, &Message::Input(vec![byte]))
                .await
                .unwrap();
        }
        let page = page.into_std().unwrap();
        page.shutdown(shutdown).unwrap();
        let mut page = UnixStream::from_std(page).unwrap();
        let reading = tokio::spawn(async move {
            while let Ok(Some(_)) = protocol::read_message(&mut page).await {}
        });
        // The connection's writer runs in between: the first output it cannot write closes the
        // queue, and the next one finds it closed.
        for _ in 0..100 {
            stage.session.relay_output(b"output\r\n", None);
            tokio::task::yield_now().await;
        }
        let still_a_viewer = stage.info().viewers.len() == 2;

        while let Some(request) = stage.session.requests.recv().await {
            let closed = matches!(request, Request::Closed { .. });
            stage.request(request).await;
            if closed {
                break;
            }
        }
        reading.await.unwrap();
        ShutDown {
            still_a_viewer,
            sent,
            written: stage.written(),
        }
    }

    #[tokio::test]
    async fn input_of_a_page_that_can_no_longer_be_written_to_does_not_reach_the_program() {
        let page = timeout(PATIENCE, input_handled_after_output(Shutdown::Both))
            .await
            .unwrap();

        assert!(!page.still_a_viewer);
        assert_eq!(page.written, b"");
    }

    #[tokio::test]
    async fn input_of_a_page_that_closed_only_its_writing_half_reaches_the_program_in_full() {
        let page = timeout(PATIENCE, input_handled_after_output(Shutdown::Write))
            .await
            .unwrap();

        assert!(page.still_a_viewer);
        assert_eq!(page.written, page.sent);
    }

    #[tokio::test]
    async fn the_end_of_the_program_is_reported_unless_a_server_joined() {
        let name: SessionName = "api".parse().unwrap();
        for (joins, stays_connected) in [(false, false), (false, true), (true, false), (true, true)]
        {
            let launching = Terminal::open();
            let Stage {
                session,
                input: _input,
                requests,
                program,
                _program_terminal,
                _fixture,
            } = stage(&launching, true);
            let server = async move {
                let mut peer = connect(&requests).await;
                send_deliver(&mut peer, "yes").await;
                if joins {
                    protocol::write_message(&mut peer, &Message::Join)
                        .await
                        .unwrap();
                    while !matches!(
                        protocol::read_message(&mut peer).await.unwrap().unwrap(),
                        Message::Responder { .. }
                    ) {}
                }
                if !stays_connected {
                    peer.shutdown().await.unwrap();
                    while protocol::read_message(&mut peer).await.unwrap().is_some() {}
                }
                drop(program);
                peer
            };

            let (finished, _peer) =
                timeout(PATIENCE, async { tokio::join!(session.run(), server) })
                    .await
                    .unwrap();

            assert!(matches!(finished.ending, Ending::Exited(3)));
            assert_eq!(
                finished.report(&name).is_some(),
                !joins,
                "joins {joins}, stays connected {stays_connected}"
            );
        }
    }

    #[test]
    fn the_farewell_resets_the_terminal_and_tells_how_to_rejoin() {
        let name: SessionName = "api".parse().unwrap();

        assert_eq!(
            String::from_utf8(farewell(b"\x1b[?2004l", &name)).unwrap(),
            "\x1b[?2004l\r\nagent-board: this terminal has let go of session api, which carries on. \
             Rejoin it with: agent-board attach api. You can close this terminal.\r\n"
        );
    }

    #[test]
    fn the_session_information_holds_the_identity_the_size_and_the_viewers() {
        let identity = Identity {
            name: "api".parse().unwrap(),
            kind: SessionKind::Claude,
            location: SessionLocation::Cage,
            directory: PathBuf::from("/home/user/code/api"),
            program_pid: 4242,
            session_host_pids: vec![4240, 4100, 1],
            takes_deliveries: true,
            resumed_start: Some("5eed".to_owned()),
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
                kind: SessionKind::Claude,
                location: SessionLocation::Cage,
                directory: "/home/user/code/api".to_owned(),
                program_pid: 4242,
                session_host_pids: vec![4240, 4100, 1],
                size,
                viewers,
                size_owner: Some(0),
                takes_deliveries: true,
                resumed_start: Some("5eed".to_owned()),
            }
        );
    }

    fn finished(ending: Ending, server_joined: bool) -> Finished {
        let mut output_tail = OutputTail::new();
        output_tail.push(b"\x1b[31mboom\x1b[0m\r\n");
        Finished {
            ending,
            output_tail: Some(output_tail),
            server_joined,
        }
    }

    #[test]
    fn a_program_that_ends_before_a_server_joined_is_reported_with_its_plain_output() {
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
    fn nothing_is_reported_once_a_server_joined_or_when_the_program_did_not_end_by_itself() {
        let name: SessionName = "api".parse().unwrap();
        let endings = [
            (Ending::Exited(0), true),
            (Ending::Exited(3), true),
            (Ending::Signalled(143), false),
            (Ending::Failed(io::Error::other("x")), false),
        ];

        for (ending, server_joined) in endings {
            let described = format!("{ending:?}, server joined: {server_joined}");

            let report = finished(ending, server_joined).report(&name);

            assert_eq!(report, None, "{described}");
        }
    }
}
