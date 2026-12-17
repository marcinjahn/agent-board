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
use super::sizing;
use super::viewers::{Connection, Delivery, ViewerId, Viewers};
use crate::Size;
use crate::ledger::ModeLedger;
use crate::protocol::{MAX_PAYLOAD, Message, SessionInfo, SessionLocation, ViewerInfo, ViewerKind};
use crate::recording::{Recorder, RecordingError};
use crate::socket_dir::SessionName;
use crate::terminal::{self, OutputPermit, RawMode, TerminalEvent, TerminalGone, TerminalLink};

const READ_CHUNK: usize = 64 * 1024;
/// How long output must pause after the program exits before the session ends, since a
/// descendant may still hold the terminal open.
const QUIET_AFTER_EXIT: Duration = Duration::from_millis(200);
/// How long a nudge holds the pseudo-terminal one column off before the session size is applied
/// again.
const NUDGE_DELAY: Duration = Duration::from_millis(200);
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
    fn info(&self, size: Size, viewers: Vec<ViewerInfo>) -> SessionInfo {
        SessionInfo {
            name: self.name.to_string(),
            location: self.location,
            directory: self.directory.to_string_lossy().into_owned(),
            program_pid: self.program_pid,
            session_host_pids: self.session_host_pids.clone(),
            size,
            viewers,
            size_owner: None,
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
    signals: Signals,
    ledger: ModeLedger,
    recorder: Option<Recorder>,
    /// The size every viewer is told about.
    size: Size,
    /// The pseudo-terminal's size, which a nudge holds one column off `size` for a while.
    master_size: Size,
    /// When the pseudo-terminal goes back to `size` after a nudge.
    nudge: Option<Pin<Box<Sleep>>>,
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
            signals: parts.signals,
            ledger: ModeLedger::new(),
            recorder: parts.recorder,
            size: parts.size,
            master_size: parts.size,
            nudge: None,
        }
    }

    /// Runs the session until it ends, then shuts it down in order: the connections and the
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
        let room = self.viewers.launching().map(TerminalLink::reserve);
        tokio::select! {
            output = next_output(&self.master, &mut self.buffer, room), if self.master_open => {
                self.on_master_output(output).await
            }
            event = terminal_event(&mut self.viewers) => {
                if let Some(event) = event {
                    self.on_terminal_event(event).await;
                }
                None
            }
            Some(request) = self.requests.recv() => self.on_request(request).await,
            status = self.child.wait(), if self.exited.is_none() => self.on_exit(status),
            () = elapsed(&mut self.quiet) => self.exited.map(Ending::Exited),
            () = elapsed(&mut self.nudge) => {
                self.nudge = None;
                self.resize_master(self.size).err().map(Ending::Failed)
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
                self.exited.map(Ending::Exited)
            }
            Ok(length) => {
                let chunk = self.buffer[..length].to_vec();
                if let Err(error) = self.relay_output(chunk, room) {
                    return Some(Ending::Failed(error));
                }
                if let Some(quiet) = &mut self.quiet {
                    quiet.as_mut().reset(Instant::now() + QUIET_AFTER_EXIT);
                }
                None
            }
            Err(error) => Some(Ending::Failed(error)),
        }
    }

    /// Feeds the ledger and the recording before any viewer is sent the chunk, so that the ledger
    /// covers everything a viewer has seen. Nothing here waits for a viewer.
    fn relay_output(&mut self, chunk: Vec<u8>, room: Option<OutputPermit>) -> io::Result<()> {
        self.ledger.feed(&chunk);
        self.record(|recorder| recorder.output(&chunk));
        let pieces: Vec<Message> = chunk
            .chunks(MAX_PAYLOAD)
            .map(|piece| Message::Output(piece.to_vec()))
            .collect();
        if let Some(room) = room {
            room.write(chunk);
        }
        for piece in &pieces {
            for id in self.viewers.broadcast(piece) {
                self.resynchronise(id)?;
            }
        }
        Ok(())
    }

    /// Brings a viewer whose queue overflowed back to the session's current state.
    fn resynchronise(&mut self, id: ViewerId) -> io::Result<()> {
        let snapshot = self.catch_up()?;
        self.viewers.send_snapshot(id, true, &snapshot);
        Ok(())
    }

    /// What brings a terminal of the session size to the session's current state: the modes
    /// replayed, and the program made to redraw its screen.
    fn catch_up(&mut self) -> io::Result<Vec<u8>> {
        self.redraw()?;
        Ok(self.ledger.replay())
    }

    /// Makes the program redraw by holding the pseudo-terminal one column off the session size for
    /// a while. A redraw already on its way serves too.
    fn redraw(&mut self) -> io::Result<()> {
        if self.nudge.is_some() {
            return Ok(());
        }
        self.resize_master(sizing::nudge(self.size))?;
        self.nudge = Some(Box::pin(tokio::time::sleep(NUDGE_DELAY)));
        Ok(())
    }

    async fn on_terminal_event(&mut self, event: TerminalEvent) {
        match event {
            TerminalEvent::Input(bytes) => {
                let _ = self.input.send(bytes);
            }
            TerminalEvent::Gone => self.hang_up().await,
        }
    }

    /// Drops the launching terminal and carries on without it, leaving the terminal clean where it
    /// is still there.
    async fn hang_up(&mut self) {
        let Some(link) = self.viewers.take_launching() else {
            return;
        };
        release_terminal(link, self.ledger.reset()).await;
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
                self.set_size(size)
            }
            Err(_) => Ok(()),
        }
    }

    async fn on_request(&mut self, request: Request) -> Option<Ending> {
        let handled = match request {
            Request::Open(opening) => self.open(opening),
            Request::Join { id } => self.join(id, ViewerKind::Browser),
            Request::ViewerSize { id, size } => match self.viewers.set_size(id, size) {
                Some(ViewerKind::Desktop) => self.set_size(size),
                Some(ViewerKind::Browser) | None => Ok(()),
            },
            Request::Message { id, text } => {
                self.on_message(id, &text);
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
    fn open(&mut self, opening: Opening) -> io::Result<()> {
        let Opening {
            role,
            queue,
            writer,
            reply,
        } = opening;
        let info = self.identity.info(self.size, self.viewers.info());
        let id = self.viewers.connect(queue, writer);
        if reply.send(id).is_err() {
            self.viewers.remove(id);
            return Ok(());
        }
        self.viewers.send(id, Message::SessionInfo(info));
        match role {
            Served::DesktopViewer => self.join(id, ViewerKind::Desktop),
            Served::Listing => {
                self.viewers.let_go(id, None);
                Ok(())
            }
            Served::Server | Served::Detach => Ok(()),
        }
    }

    /// Delivers a browser viewer's message to the program as one paste, followed by Enter.
    fn on_message(&self, id: ViewerId, text: &str) {
        if self.viewers.kind(id) != Some(ViewerKind::Browser) {
            return;
        }
        let input = message_box::encode(
            text,
            self.ledger.bracketed_paste(),
            self.ledger.kitty_flags(),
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
        let farewell = farewell(&self.ledger.reset(), &self.identity.name);
        if let Some(link) = self.viewers.let_go_launching() {
            let _ = timeout(RELEASE_TIMEOUT, link.write(farewell)).await;
        }
    }

    /// Registers the viewer and queues its catch-up in one step, so that it is sent every output
    /// chunk the catch-up does not cover, and no other.
    fn join(&mut self, id: ViewerId, kind: ViewerKind) -> io::Result<()> {
        if !self.viewers.join(id, kind) {
            return Ok(());
        }
        let snapshot = self.catch_up()?;
        match self.viewers.send(id, Message::Size(self.size)) {
            Delivery::Queued => self.viewers.send_snapshot(id, false, &snapshot),
            Delivery::Overflowed => self.viewers.send_snapshot(id, true, &snapshot),
            Delivery::Gone => {}
        }
        Ok(())
    }

    /// Makes `size` the session size and tells every viewer. A different size makes the program
    /// redraw by itself, so a pending nudge is dropped.
    fn set_size(&mut self, size: Size) -> io::Result<()> {
        if size == self.size {
            return Ok(());
        }
        self.nudge = None;
        self.resize_master(size)?;
        self.size = size;
        for id in self.viewers.broadcast(&Message::Size(size)) {
            self.resynchronise(id)?;
        }
        Ok(())
    }

    fn resize_master(&mut self, size: Size) -> io::Result<()> {
        if size == self.master_size {
            return Ok(());
        }
        self.master.set_size(size)?;
        self.master_size = size;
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
        let exit = match ending {
            Ending::Exited(code) => Some(Message::Exit { exit_code: *code }),
            Ending::Signalled(_) | Ending::Failed(_) => None,
        };
        let connections = release_connections(self.viewers.take_connections(), exit);
        let launching = async {
            if let Some(link) = self.viewers.take_launching() {
                release_terminal(link, self.ledger.reset()).await;
            } else if let Some(link) = self.viewers.take_let_go() {
                release_terminal(link, Vec::new()).await;
            }
        };
        tokio::join!(connections, launching);
        let _ = self.raw_mode.restore();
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

async fn elapsed(timer: &mut Option<Pin<Box<Sleep>>>) {
    match timer {
        Some(timer) => timer.as_mut().await,
        None => future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            identity.info(size, viewers.clone()),
            SessionInfo {
                name: "api".to_owned(),
                location: SessionLocation::Cage,
                directory: "/home/user/code/api".to_owned(),
                program_pid: 4242,
                session_host_pids: vec![4240, 4100, 1],
                size,
                viewers,
                size_owner: None,
            }
        );
    }
}
