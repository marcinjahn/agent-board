//! The session's event loop: the one task that owns the session's state, and the orderly
//! shutdown that ends it.

use std::future;
use std::io;
use std::os::fd::BorrowedFd;
use std::os::raw::c_int;
use std::pin::Pin;
use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Duration;

use tokio::process::Child;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, Sleep};

use super::connection::{Joining, Request, ViewerId};
use super::exit;
use super::master::Master;
use super::sizing::{self, SessionSize};
use crate::Size;
use crate::ledger::ModeLedger;
use crate::protocol::{MAX_PAYLOAD, Message, SizeChange};
use crate::recording::{Recorder, RecordingError};
use crate::socket_dir::SessionName;
use crate::terminal::{self, RawMode, TerminalEvent, TerminalLink};

const READ_CHUNK: usize = 64 * 1024;
/// How long output must pause after the program exits before the session ends, since a
/// descendant may still hold the terminal open.
const QUIET_AFTER_EXIT: Duration = Duration::from_millis(200);
/// How long a nudged session stays one column off before the viewer's size is applied again.
const NUDGE_DELAY: Duration = Duration::from_millis(200);
/// How long a departing viewer is given to take its last messages.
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

/// The terminal the session currently shows on, if any.
enum DesktopViewer {
    /// The terminal the launcher was started in.
    Launching(TerminalLink),
    Attached(AttachedViewer),
}

struct AttachedViewer {
    id: ViewerId,
    outgoing: mpsc::Sender<Message>,
    writer: JoinHandle<()>,
    /// Whether it has reported its size yet.
    sized: bool,
}

/// The viewer's size, applied again once the nudge has made the program redraw.
struct Nudge {
    due: Pin<Box<Sleep>>,
    size: Size,
}

/// What the event loop is given when the program has started.
pub(super) struct Parts<'fd> {
    pub(super) name: SessionName,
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

pub(super) struct Session<'fd> {
    name: SessionName,
    terminal: BorrowedFd<'fd>,
    raw_mode: RawMode,
    desktop: Option<DesktopViewer>,
    next_viewer: u64,
    master: Arc<Master>,
    master_open: bool,
    buffer: Vec<u8>,
    input: mpsc::UnboundedSender<Vec<u8>>,
    requests: mpsc::Receiver<Request>,
    child: Child,
    exited: Option<u8>,
    quiet: Option<Pin<Box<Sleep>>>,
    signals: Signals,
    ledger: ModeLedger,
    recorder: Option<Recorder>,
    size: SessionSize,
    nudge: Option<Nudge>,
}

impl<'fd> Session<'fd> {
    pub(super) fn new(parts: Parts<'fd>) -> Self {
        Self {
            name: parts.name,
            terminal: parts.terminal,
            raw_mode: parts.raw_mode,
            desktop: Some(DesktopViewer::Launching(parts.link)),
            next_viewer: 0,
            master: parts.master,
            master_open: true,
            buffer: vec![0; READ_CHUNK],
            input: parts.input,
            requests: parts.requests,
            child: parts.child,
            exited: None,
            quiet: None,
            signals: parts.signals,
            ledger: ModeLedger::new(),
            recorder: parts.recorder,
            size: SessionSize::new(parts.size),
            nudge: None,
        }
    }

    /// Runs the session until it ends, then shuts it down in order: the attached viewer, the
    /// launching terminal, the terminal settings and the recording.
    pub(super) async fn run(mut self) -> Ending {
        let ending = loop {
            if let Some(ending) = self.step().await {
                break ending;
            }
        };
        self.shut_down(&ending).await;
        ending
    }

    async fn step(&mut self) -> Option<Ending> {
        tokio::select! {
            read = self.master.read(&mut self.buffer), if self.master_open => {
                self.on_master_read(read).await
            }
            event = launching_terminal_event(&mut self.desktop) => {
                self.on_terminal_event(event).await;
                None
            }
            Some(request) = self.requests.recv() => self.on_request(request),
            status = self.child.wait(), if self.exited.is_none() => self.on_exit(status),
            () = elapsed(&mut self.quiet) => self.exited.map(Ending::Exited),
            size = nudge_due(&mut self.nudge) => {
                self.nudge = None;
                self.apply_size(size).err().map(Ending::Failed)
            }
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

    async fn on_master_read(&mut self, read: io::Result<usize>) -> Option<Ending> {
        match read {
            Ok(0) => {
                self.master_open = false;
                self.exited.map(Ending::Exited)
            }
            Ok(length) => {
                let chunk = self.buffer[..length].to_vec();
                self.relay_output(chunk).await;
                if let Some(quiet) = &mut self.quiet {
                    quiet.as_mut().reset(Instant::now() + QUIET_AFTER_EXIT);
                }
                None
            }
            Err(error) => Some(Ending::Failed(error)),
        }
    }

    /// Feeds the ledger and the recording before any viewer is sent the chunk, so that the ledger
    /// covers everything a viewer has seen.
    async fn relay_output(&mut self, chunk: Vec<u8>) {
        self.ledger.feed(&chunk);
        self.record(|recorder| recorder.output(&chunk));
        match &self.desktop {
            Some(DesktopViewer::Launching(link)) => {
                if link.write(chunk).await.is_err() {
                    self.hang_up().await;
                }
            }
            Some(DesktopViewer::Attached(viewer)) => {
                for piece in chunk.chunks(MAX_PAYLOAD) {
                    let output = Message::Output(piece.to_vec());
                    if viewer.outgoing.send(output).await.is_err() {
                        self.desktop = None;
                        break;
                    }
                }
            }
            None => {}
        }
    }

    async fn on_terminal_event(&mut self, event: TerminalEvent) {
        match event {
            TerminalEvent::Input(bytes) => {
                let _ = self.input.send(bytes);
            }
            TerminalEvent::Gone => self.hang_up().await,
        }
    }

    /// Drops the launching terminal and goes on headless, leaving the terminal clean where it is
    /// still there.
    async fn hang_up(&mut self) {
        if !matches!(self.desktop, Some(DesktopViewer::Launching(_))) {
            return;
        }
        if let Some(DesktopViewer::Launching(link)) = self.desktop.take() {
            release_terminal(link, self.ledger.reset()).await;
        }
        let _ = self.raw_mode.restore();
    }

    fn on_window_change(&mut self) -> io::Result<()> {
        if !matches!(self.desktop, Some(DesktopViewer::Launching(_))) {
            return Ok(());
        }
        // A terminal that cannot report its size is going away, which its link reports.
        match terminal::window_size(self.terminal) {
            Ok(size) => self.apply_reported_size(size),
            Err(_) => Ok(()),
        }
    }

    fn on_request(&mut self, request: Request) -> Option<Ending> {
        let applied = match request {
            Request::Join(joining) => {
                self.join(joining);
                Ok(())
            }
            Request::ViewerSize { viewer, size } => self.on_viewer_size(viewer, size),
            Request::ViewerLeft { viewer } => {
                if self.attached_viewer(viewer).is_some() {
                    self.desktop = None;
                }
                Ok(())
            }
            Request::Resize { change, reply } => {
                let applied = self.change_size(change);
                let _ = reply.send(self.size.current());
                applied
            }
        };
        applied.err().map(Ending::Failed)
    }

    /// Takes the replay and registers the viewer in one step, so that the viewer is sent every
    /// output chunk the replay does not cover, and no other.
    fn join(&mut self, joining: Joining) {
        let Joining {
            outgoing,
            writer,
            reply,
        } = joining;
        if self.desktop.is_some() {
            let reason = format!("session {} already has a desktop viewer", self.name);
            let _ = outgoing.try_send(Message::Refused { reason });
            let _ = reply.send(None);
            return;
        }
        if outgoing
            .try_send(Message::Modes(self.ledger.replay()))
            .is_err()
        {
            let _ = reply.send(None);
            return;
        }
        let id = ViewerId(self.next_viewer);
        self.next_viewer += 1;
        if reply.send(Some(id)).is_ok() {
            self.desktop = Some(DesktopViewer::Attached(AttachedViewer {
                id,
                outgoing,
                writer,
                sized: false,
            }));
        }
    }

    fn attached_viewer(&mut self, id: ViewerId) -> Option<&mut AttachedViewer> {
        match &mut self.desktop {
            Some(DesktopViewer::Attached(viewer)) if viewer.id == id => Some(viewer),
            _ => None,
        }
    }

    /// The first size a viewer reports also makes the program redraw for it: applying a different
    /// size does that by itself, the same size needs a nudge.
    fn on_viewer_size(&mut self, viewer: ViewerId, size: Size) -> io::Result<()> {
        let Some(viewer) = self.attached_viewer(viewer) else {
            return Ok(());
        };
        let first = !viewer.sized;
        viewer.sized = true;
        if first && size == self.size.current() {
            self.size.forget_change();
            self.nudge = Some(Nudge {
                due: Box::pin(tokio::time::sleep(NUDGE_DELAY)),
                size,
            });
            self.apply_size(sizing::nudge(size))
        } else {
            self.apply_reported_size(size)
        }
    }

    fn apply_reported_size(&mut self, size: Size) -> io::Result<()> {
        self.nudge = None;
        self.size.forget_change();
        self.apply_size(size)
    }

    fn change_size(&mut self, change: SizeChange) -> io::Result<()> {
        if let Some(nudge) = self.nudge.take() {
            self.apply_size(nudge.size)?;
        }
        let target = self.size.change(change);
        self.apply_size(target)
    }

    fn apply_size(&mut self, size: Size) -> io::Result<()> {
        if size == self.size.current() {
            return Ok(());
        }
        self.master.set_size(size)?;
        self.size.set_current(size);
        self.record(|recorder| recorder.size_change(size));
        Ok(())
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

    /// A recording that fails to write is stopped, and the session carries on without it.
    fn record(&mut self, write: impl FnOnce(&mut Recorder) -> Result<(), RecordingError>) {
        if let Some(recorder) = &mut self.recorder
            && write(recorder).is_err()
        {
            self.recorder = None;
        }
    }

    async fn shut_down(mut self, ending: &Ending) {
        match self.desktop.take() {
            Some(DesktopViewer::Attached(viewer)) => {
                let exit_code = match ending {
                    Ending::Exited(code) => Some(*code),
                    Ending::Signalled(_) | Ending::Failed(_) => None,
                };
                release_viewer(viewer, exit_code).await;
            }
            Some(DesktopViewer::Launching(link)) => {
                release_terminal(link, self.ledger.reset()).await;
            }
            None => {}
        }
        let _ = self.raw_mode.restore();
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.end(ending.exit_code());
        }
    }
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

/// Sends `Exit` to an attached viewer when there is an exit code, then closes its connection once
/// everything queued is written, giving up on a viewer that does not take it in time.
async fn release_viewer(viewer: AttachedViewer, exit_code: Option<u8>) {
    let AttachedViewer {
        outgoing, writer, ..
    } = viewer;
    let _ = tokio::time::timeout(RELEASE_TIMEOUT, async move {
        if let Some(exit_code) = exit_code {
            let _ = outgoing.send(Message::Exit { exit_code }).await;
        }
        drop(outgoing);
        let _ = writer.await;
    })
    .await;
}

async fn launching_terminal_event(desktop: &mut Option<DesktopViewer>) -> TerminalEvent {
    match desktop {
        Some(DesktopViewer::Launching(link)) => link.event().await,
        _ => future::pending().await,
    }
}

async fn elapsed(timer: &mut Option<Pin<Box<Sleep>>>) {
    match timer {
        Some(timer) => timer.as_mut().await,
        None => future::pending().await,
    }
}

async fn nudge_due(nudge: &mut Option<Nudge>) -> Size {
    match nudge {
        Some(nudge) => {
            nudge.due.as_mut().await;
            nudge.size
        }
        None => future::pending().await,
    }
}
