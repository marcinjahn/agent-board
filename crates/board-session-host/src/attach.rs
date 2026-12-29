//! Joining a running session from a terminal.

use std::io::{self, IsTerminal, Write};
use std::os::fd::BorrowedFd;
use std::time::Duration;

use tokio::net::UnixStream;
use tokio::net::unix::OwnedWriteHalf;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::mpsc;

use crate::client::{self, ClientError, Connection};
use crate::ledger::ModeLedger;
use crate::protocol::{self, Message, ProtocolError, Role};
use crate::socket_dir::{SessionName, SocketDirectory};
use crate::terminal::{self, RawMode, TerminalEvent, TerminalLink};

/// How long the session host has to send the snapshot, or the refusal, after the handshake.
const JOIN_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the terminal has to take the bytes that return it to default modes.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);
/// How many messages the reader of the control socket runs ahead of the relay.
const READ_AHEAD: usize = 16;
/// The offset of a shell's exit code for a process ended by a signal.
const SIGNAL_EXIT_BASE: i32 = 128;

pub struct AttachOptions {
    pub socket_dir: SocketDirectory,
    pub name: SessionName,
}

/// Joins session `options.name` as its desktop viewer and relays between it and this terminal
/// until the viewer leaves. Returns the exit code `attach` must exit with.
///
/// The terminal is switched to raw mode once the session host has accepted the viewer, and it is
/// put back, together with the modes the program set, on the way out. A terminal that hung up is
/// left alone, and the exit code is 129. A viewer that is let go by `detach` says so on standard
/// error, once its terminal is back, and the exit code is 0.
///
/// # Errors
///
/// Returns [`AttachError`] when there is no terminal, the session cannot be joined, or the session
/// host goes away without saying how the program ended.
pub fn attach(options: AttachOptions) -> Result<u8, AttachError> {
    let AttachOptions { socket_dir, name } = options;
    require_terminals(&io::stdin(), &io::stdout())?;

    client::run(async {
        let Connection { stream, .. } =
            client::connect(&socket_dir, &name, Role::DesktopViewer).await?;
        join(stream, rustix::stdio::stdin(), rustix::stdio::stdout()).await
    })
    .map(|ended| match ended {
        Ended::Exit(exit_code) => exit_code,
        Ended::LetGo => {
            let _ = writeln!(
                io::stderr(),
                "agent-board: attach: this terminal has let go of session {name}, which carries on"
            );
            0
        }
    })
}

#[derive(Debug, thiserror::Error)]
pub enum AttachError {
    #[error("needs a terminal on its standard input and output")]
    NotATerminal,
    #[error("{0}")]
    Refused(String),
    #[error("the session host went away")]
    SessionHostGone,
    #[error("the terminal: {0}")]
    Terminal(io::Error),
    #[error(transparent)]
    Client(#[from] ClientError),
}

fn require_terminals(input: &impl IsTerminal, output: &impl IsTerminal) -> Result<(), AttachError> {
    if input.is_terminal() && output.is_terminal() {
        Ok(())
    } else {
        Err(AttachError::NotATerminal)
    }
}

/// How a viewer's time in the session ended.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    /// The viewer leaves with this exit code.
    Exit(u8),
    /// The viewer was let go by `detach`; the session carries on.
    LetGo,
}

/// Takes the terminal on `input` and `output` over once the session host has sent the snapshot,
/// and relays until the viewer leaves. `stream` is a connection whose handshake is done.
async fn join(
    mut stream: UnixStream,
    input: BorrowedFd<'_>,
    output: BorrowedFd<'_>,
) -> Result<Ended, AttachError> {
    let welcome = tokio::time::timeout(JOIN_TIMEOUT, first_snapshot(&mut stream))
        .await
        .map_err(|_| ClientError::Timeout)??;
    let snapshot = match welcome {
        Welcome::Snapshot(snapshot) => snapshot,
        Welcome::Over(ended) => return Ok(ended),
    };

    // Signals are taken before the terminal is changed, so that none can end the process with the
    // terminal still in raw mode.
    let signals = Signals::register().map_err(AttachError::Terminal)?;
    let raw = RawMode::enter(input).map_err(AttachError::Terminal)?;
    let terminal = TerminalLink::new(input, output).map_err(AttachError::Terminal)?;
    let (reader, writer) = stream.into_split();
    let mut viewer = Viewer {
        input,
        terminal,
        writer,
        messages: spawn_reader(reader),
        signals,
        ledger: ModeLedger::new(),
    };

    let departure = viewer.relay(snapshot).await;

    let restored = if departure.restores_terminal() {
        viewer.leave(&raw).await
    } else {
        Ok(())
    };
    departure
        .into_result()
        .and_then(|ended| restored.map(|()| ended))
}

/// What the session host first sends a joining viewer that matters.
#[derive(Debug, PartialEq, Eq)]
enum Welcome {
    Snapshot(Vec<u8>),
    /// The program ended, or the viewer was let go, before the viewer joined.
    Over(Ended),
}

/// Reads until the snapshot, a refusal, the end of the program or a release by `detach`, ignoring
/// everything before it: the session information, the size, and messages of a type this build does
/// not know.
async fn first_snapshot(stream: &mut UnixStream) -> Result<Welcome, AttachError> {
    loop {
        let message = protocol::read_message(stream)
            .await
            .map_err(ClientError::from)?
            .ok_or(AttachError::SessionHostGone)?;
        if let Some(welcome) = welcome(message) {
            return welcome;
        }
    }
}

/// What `message`, received before the viewer joined, makes of the join; `None` for a message that
/// is not meant for a viewer that has not joined yet.
fn welcome(message: Message) -> Option<Result<Welcome, AttachError>> {
    match message {
        Message::Snapshot(snapshot) => Some(Ok(Welcome::Snapshot(snapshot))),
        Message::Refused { reason } => Some(Err(AttachError::Refused(reason))),
        Message::Exit { exit_code } => Some(Ok(Welcome::Over(Ended::Exit(exit_code)))),
        Message::Detached { .. } => Some(Ok(Welcome::Over(Ended::Exit(0)))),
        _ => None,
    }
}

/// Why the viewer left.
#[derive(Debug)]
enum Departure {
    SessionEnded {
        exit_code: u8,
    },
    /// `detach` let this viewer go.
    LetGo,
    Signal(SignalKind),
    /// The terminal went away, so there is nothing to restore.
    HungUp,
    SessionHostGone,
    ProtocolFailed(ProtocolError),
}

impl Departure {
    fn restores_terminal(&self) -> bool {
        !matches!(self, Self::HungUp)
    }

    fn into_result(self) -> Result<Ended, AttachError> {
        match self {
            Self::SessionEnded { exit_code } => Ok(Ended::Exit(exit_code)),
            Self::LetGo => Ok(Ended::LetGo),
            Self::Signal(kind) => Ok(Ended::Exit(signal_exit_code(kind))),
            Self::HungUp => Ok(Ended::Exit(signal_exit_code(SignalKind::hangup()))),
            Self::SessionHostGone => Err(AttachError::SessionHostGone),
            Self::ProtocolFailed(error) => Err(ClientError::Protocol(error).into()),
        }
    }
}

fn signal_exit_code(kind: SignalKind) -> u8 {
    u8::try_from(SIGNAL_EXIT_BASE + kind.as_raw_value()).unwrap_or(u8::MAX)
}

struct Viewer<'fd> {
    input: BorrowedFd<'fd>,
    terminal: TerminalLink,
    writer: OwnedWriteHalf,
    messages: mpsc::Receiver<Result<Message, ProtocolError>>,
    signals: Signals,
    /// Follows the same bytes as the terminal gets, to return it to default modes on leaving.
    ledger: ModeLedger,
}

impl Viewer<'_> {
    /// Brings the terminal to the session's state, announces its size and relays both ways.
    async fn relay(&mut self, snapshot: Vec<u8>) -> Departure {
        self.ledger.feed(&snapshot);
        if self.terminal.write(snapshot).await.is_err() {
            return Departure::HungUp;
        }
        self.send_size().await;

        loop {
            let departure = tokio::select! {
                event = self.terminal.event() => self.on_terminal(event).await,
                message = self.messages.recv() => self.on_message(message).await,
                kind = self.signals.next() => self.on_signal(kind).await,
            };
            if let Some(departure) = departure {
                return departure;
            }
        }
    }

    async fn on_terminal(&mut self, event: TerminalEvent) -> Option<Departure> {
        match event {
            TerminalEvent::Input(bytes) => {
                self.send(Message::Input(bytes)).await;
                None
            }
            TerminalEvent::Gone => Some(Departure::HungUp),
        }
    }

    async fn on_message(
        &mut self,
        message: Option<Result<Message, ProtocolError>>,
    ) -> Option<Departure> {
        match message {
            Some(Ok(Message::Output(bytes) | Message::Snapshot(bytes))) => {
                self.ledger.feed(&bytes);
                self.write(bytes).await
            }
            Some(Ok(Message::Resync)) => {
                let reset = resync(&mut self.ledger);
                if reset.is_empty() {
                    None
                } else {
                    self.write(reset).await
                }
            }
            Some(Ok(Message::Detached { .. })) => Some(Departure::LetGo),
            Some(Ok(Message::Exit { exit_code })) => Some(Departure::SessionEnded { exit_code }),
            Some(Ok(_)) => None,
            Some(Err(error)) => Some(Departure::ProtocolFailed(error)),
            None => Some(Departure::SessionHostGone),
        }
    }

    async fn write(&mut self, bytes: Vec<u8>) -> Option<Departure> {
        self.terminal
            .write(bytes)
            .await
            .err()
            .map(|_| Departure::HungUp)
    }

    async fn on_signal(&mut self, kind: SignalKind) -> Option<Departure> {
        if kind == SignalKind::window_change() {
            self.send_size().await;
            None
        } else if kind == SignalKind::hangup() {
            Some(Departure::HungUp)
        } else {
            Some(Departure::Signal(kind))
        }
    }

    async fn send_size(&mut self) {
        if let Ok(size) = terminal::window_size(self.input) {
            self.send(Message::ViewerSize(size)).await;
        }
    }

    /// A failed write is not reported: the reader meets the same broken socket and reports how the
    /// session ended, with the exit code if the session host sent one before it closed.
    async fn send(&mut self, message: Message) {
        let _ = protocol::write_message(&mut self.writer, &message).await;
    }

    /// Returns the terminal to default modes and to the settings it had before the join.
    async fn leave(self, raw: &RawMode) -> Result<(), AttachError> {
        let reset = self.ledger.reset();
        if !reset.is_empty() {
            // A terminal that cannot take the bytes cannot be restored either, which is reported
            // below.
            let _ = self.terminal.write(reset).await;
        }
        self.terminal.close(FLUSH_TIMEOUT).await;
        raw.restore().map_err(AttachError::Terminal)
    }
}

/// Forgets what `ledger` followed and returns the bytes that put the terminal it followed back in
/// default modes, which is what the snapshot that follows a resynchronisation starts from.
fn resync(ledger: &mut ModeLedger) -> Vec<u8> {
    std::mem::take(ledger).reset()
}

/// Reads the control socket on its own task: a read cut short by another branch of the relay
/// would lose half a frame.
fn spawn_reader(
    mut reader: tokio::net::unix::OwnedReadHalf,
) -> mpsc::Receiver<Result<Message, ProtocolError>> {
    let (messages, received) = mpsc::channel(READ_AHEAD);
    tokio::spawn(async move {
        loop {
            match protocol::read_message(&mut reader).await {
                Ok(Some(message)) => {
                    if messages.send(Ok(message)).await.is_err() {
                        return;
                    }
                }
                Ok(None) => return,
                Err(error) => {
                    let _ = messages.send(Err(error)).await;
                    return;
                }
            }
        }
    });
    received
}

struct Signals {
    window_change: Signal,
    hangup: Signal,
    terminate: Signal,
    interrupt: Signal,
    quit: Signal,
}

impl Signals {
    fn register() -> io::Result<Self> {
        Ok(Self {
            window_change: signal(SignalKind::window_change())?,
            hangup: signal(SignalKind::hangup())?,
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
            quit: signal(SignalKind::quit())?,
        })
    }

    async fn next(&mut self) -> SignalKind {
        tokio::select! {
            kind = delivered(&mut self.window_change, SignalKind::window_change()) => kind,
            kind = delivered(&mut self.hangup, SignalKind::hangup()) => kind,
            kind = delivered(&mut self.terminate, SignalKind::terminate()) => kind,
            kind = delivered(&mut self.interrupt, SignalKind::interrupt()) => kind,
            kind = delivered(&mut self.quit, SignalKind::quit()) => kind,
        }
    }
}

/// Waits for `signal` to be delivered and returns `kind`. A stream that has ended never yields.
async fn delivered(signal: &mut Signal, kind: SignalKind) -> SignalKind {
    if signal.recv().await.is_none() {
        std::future::pending::<()>().await;
    }
    kind
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsFd, OwnedFd};

    use rustix::fs::{Mode, OFlags};
    use rustix::termios::Termios;

    use tokio::io::AsyncWriteExt;

    use super::*;
    use crate::Size;
    use crate::protocol::{SessionInfo, SessionKind, SessionLocation};
    use crate::pty::Pty;

    const PATIENCE: Duration = Duration::from_secs(10);
    const TERMINAL_SIZE: Size = Size { cols: 91, rows: 33 };
    const ALTERNATE_SCREEN: &[u8] = b"\x1b[?1049h";

    struct TestTerminal {
        pty: Pty,
        slave: OwnedFd,
    }

    impl TestTerminal {
        fn open() -> Self {
            let pty = Pty::open(TERMINAL_SIZE).unwrap();
            let slave = rustix::fs::open(
                pty.slave_path(),
                OFlags::RDWR | OFlags::NOCTTY,
                Mode::empty(),
            )
            .unwrap();
            Self { pty, slave }
        }

        fn settings(&self) -> Termios {
            rustix::termios::tcgetattr(&self.slave).unwrap()
        }

        fn master(&self) -> File {
            File::from(self.pty.master().try_clone_to_owned().unwrap())
        }

        async fn join(&self, stream: UnixStream) -> Result<Ended, AttachError> {
            tokio::time::timeout(
                PATIENCE,
                join(stream, self.slave.as_fd(), self.slave.as_fd()),
            )
            .await
            .expect("the join ends")
        }
    }

    /// A frame of a message type no version defines.
    fn frame(message_type: u16, payload: &[u8]) -> Vec<u8> {
        let length = u32::try_from(payload.len() + 2).unwrap();
        let mut frame = length.to_be_bytes().to_vec();
        frame.extend_from_slice(&message_type.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    fn same_settings(left: &Termios, right: &Termios) -> bool {
        format!("{left:?}") == format!("{right:?}")
    }

    async fn next_message(host: &mut UnixStream) -> Message {
        tokio::time::timeout(PATIENCE, protocol::read_message(host))
            .await
            .expect("a message arrives")
            .unwrap()
            .expect("the viewer is still connected")
    }

    #[test]
    fn the_session_ending_leaves_with_the_exit_code_of_the_program() {
        let departure = Departure::SessionEnded { exit_code: 3 };

        assert!(departure.restores_terminal());
        assert_eq!(departure.into_result().unwrap(), Ended::Exit(3));
    }

    #[test]
    fn being_let_go_restores_the_terminal_and_is_not_a_failure() {
        let departure = Departure::LetGo;

        assert!(departure.restores_terminal());
        assert_eq!(departure.into_result().unwrap(), Ended::LetGo);
    }

    #[test]
    fn a_termination_signal_leaves_with_128_plus_its_number() {
        let cases = [
            (SignalKind::terminate(), 143),
            (SignalKind::interrupt(), 130),
            (SignalKind::quit(), 131),
        ];

        for (kind, code) in cases {
            let departure = Departure::Signal(kind);

            assert!(departure.restores_terminal());
            assert_eq!(departure.into_result().unwrap(), Ended::Exit(code));
        }
    }

    #[test]
    fn a_hung_up_terminal_leaves_with_129_and_restores_nothing() {
        let departure = Departure::HungUp;

        assert!(!departure.restores_terminal());
        assert_eq!(departure.into_result().unwrap(), Ended::Exit(129));
    }

    #[test]
    fn a_session_host_that_closed_without_an_exit_is_an_error_after_restoring() {
        let gone = Departure::SessionHostGone;
        let failed = Departure::ProtocolFailed(ProtocolError::TruncatedFrame);

        assert!(gone.restores_terminal());
        assert!(failed.restores_terminal());
        assert!(matches!(
            gone.into_result(),
            Err(AttachError::SessionHostGone)
        ));
        assert!(matches!(
            failed.into_result(),
            Err(AttachError::Client(ClientError::Protocol(
                ProtocolError::TruncatedFrame
            )))
        ));
    }

    #[test]
    fn a_snapshot_starts_the_viewing() {
        let welcome = welcome(Message::Snapshot(ALTERNATE_SCREEN.to_vec()));

        assert!(matches!(
            welcome,
            Some(Ok(Welcome::Snapshot(snapshot))) if snapshot == ALTERNATE_SCREEN
        ));
    }

    #[test]
    fn a_refusal_before_the_snapshot_fails_with_its_reason() {
        let refused = Message::Refused {
            reason: "unknown role".to_owned(),
        };

        assert!(matches!(
            welcome(refused),
            Some(Err(AttachError::Refused(reason))) if reason == "unknown role"
        ));
    }

    #[test]
    fn the_end_of_the_program_or_a_release_before_the_snapshot_ends_the_join() {
        assert!(matches!(
            welcome(Message::Exit { exit_code: 7 }),
            Some(Ok(Welcome::Over(Ended::Exit(7))))
        ));
        assert!(matches!(
            welcome(Message::Detached { desktop_viewers: 1 }),
            Some(Ok(Welcome::Over(Ended::Exit(0))))
        ));
    }

    #[test]
    fn messages_that_are_not_meant_for_a_viewer_that_has_not_joined_are_skipped() {
        let skipped = [
            Message::Size(TERMINAL_SIZE),
            Message::Responder { responder: true },
            Message::Output(b"output".to_vec()),
            Message::Resync,
            Message::Hello(protocol::Hello::new(Role::SessionHost)),
        ];

        for message in skipped {
            assert!(welcome(message).is_none());
        }
    }

    #[test]
    fn a_resynchronisation_resets_what_the_terminal_was_told_and_starts_the_ledger_afresh() {
        let mut ledger = ModeLedger::new();
        ledger.feed(b"\x1b[?2004h");
        assert!(ledger.bracketed_paste());

        let reset = resync(&mut ledger);
        ledger.feed(ALTERNATE_SCREEN);

        assert!(reset.windows(8).any(|bytes| bytes == b"\x1b[?2004l"));
        assert!(!ledger.bracketed_paste());
    }

    #[test]
    fn standard_streams_that_are_not_terminals_are_refused() {
        let not_a_terminal = File::open("/dev/null").unwrap();

        let result = require_terminals(&not_a_terminal, &not_a_terminal);

        assert!(matches!(result, Err(AttachError::NotATerminal)));
    }

    #[tokio::test]
    async fn a_joined_viewer_applies_the_snapshot_announces_its_size_and_relays_both_ways() {
        let terminal = TestTerminal::open();
        let before = terminal.settings();
        let (viewer, mut host) = UnixStream::pair().unwrap();
        let mut ledger = ModeLedger::new();
        ledger.feed(ALTERNATE_SCREEN);
        let reset = ledger.reset();
        assert_ne!(reset, Vec::<u8>::new());

        let host = async {
            protocol::write_message(&mut host, &Message::Snapshot(ALTERNATE_SCREEN.to_vec()))
                .await
                .unwrap();
            assert_eq!(
                next_message(&mut host).await,
                Message::ViewerSize(TERMINAL_SIZE)
            );
            terminal.master().write_all(b"ls\r").unwrap();
            assert_eq!(
                next_message(&mut host).await,
                Message::Input(b"ls\r".to_vec())
            );
            protocol::write_message(&mut host, &Message::Output(b"files".to_vec()))
                .await
                .unwrap();
            protocol::write_message(&mut host, &Message::Exit { exit_code: 3 })
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(terminal.join(viewer), host);

        assert_eq!(result.unwrap(), Ended::Exit(3));
        let mut expected = ALTERNATE_SCREEN.to_vec();
        expected.extend_from_slice(b"files");
        expected.extend_from_slice(&reset);
        let mut written = vec![0; expected.len()];
        terminal.master().read_exact(&mut written).unwrap();
        assert_eq!(written, expected);
        assert!(same_settings(&terminal.settings(), &before));
    }

    #[tokio::test]
    async fn everything_before_the_snapshot_is_ignored() {
        let terminal = TestTerminal::open();
        let (viewer, mut host) = UnixStream::pair().unwrap();
        let before_the_snapshot = [
            Message::SessionInfo(SessionInfo {
                name: "work".to_owned(),
                kind: SessionKind::Claude,
                location: SessionLocation::Host,
                directory: "/".to_owned(),
                program_pid: 1,
                session_host_pids: vec![2],
                size: TERMINAL_SIZE,
                viewers: Vec::new(),
                size_owner: None,
                takes_deliveries: false,
                resumed_start: None,
            }),
            Message::Size(TERMINAL_SIZE),
            Message::Responder { responder: false },
        ];

        let host = async {
            for message in &before_the_snapshot {
                protocol::write_message(&mut host, message).await.unwrap();
            }
            host.write_all(&frame(999, b"from a later version"))
                .await
                .unwrap();
            protocol::write_message(&mut host, &Message::Snapshot(ALTERNATE_SCREEN.to_vec()))
                .await
                .unwrap();
            next_message(&mut host).await;
            protocol::write_message(&mut host, &Message::Exit { exit_code: 0 })
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(terminal.join(viewer), host);

        assert_eq!(result.unwrap(), Ended::Exit(0));
        let mut written = vec![0; ALTERNATE_SCREEN.len()];
        terminal.master().read_exact(&mut written).unwrap();
        assert_eq!(written, ALTERNATE_SCREEN);
    }

    #[tokio::test]
    async fn a_program_that_ended_before_the_snapshot_leaves_with_its_exit_code() {
        let terminal = TestTerminal::open();
        let before = terminal.settings();
        let (viewer, mut host) = UnixStream::pair().unwrap();

        let host = async {
            protocol::write_message(&mut host, &Message::Exit { exit_code: 4 })
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(terminal.join(viewer), host);

        assert_eq!(result.unwrap(), Ended::Exit(4));
        assert!(same_settings(&terminal.settings(), &before));
    }

    #[tokio::test]
    async fn a_session_host_that_closes_before_the_snapshot_is_gone() {
        let terminal = TestTerminal::open();
        let (viewer, host) = UnixStream::pair().unwrap();
        drop(host);

        let result = terminal.join(viewer).await;

        assert!(matches!(result, Err(AttachError::SessionHostGone)));
    }

    #[tokio::test]
    async fn a_refused_join_leaves_the_terminal_untouched() {
        let terminal = TestTerminal::open();
        let before = terminal.settings();
        let (viewer, mut host) = UnixStream::pair().unwrap();

        let host = async {
            let refused = Message::Refused {
                reason: "another viewer is attached".to_owned(),
            };
            protocol::write_message(&mut host, &refused).await.unwrap();
        };
        let (result, ()) = tokio::join!(terminal.join(viewer), host);

        assert!(matches!(
            result,
            Err(AttachError::Refused(reason)) if reason == "another viewer is attached"
        ));
        assert!(same_settings(&terminal.settings(), &before));
    }

    #[tokio::test]
    async fn a_session_host_that_closes_without_an_exit_fails_the_join_after_restoring() {
        let terminal = TestTerminal::open();
        let before = terminal.settings();
        let (viewer, mut host) = UnixStream::pair().unwrap();

        let host = async {
            protocol::write_message(&mut host, &Message::Snapshot(Vec::new()))
                .await
                .unwrap();
            next_message(&mut host).await;
            drop(host);
        };
        let (result, ()) = tokio::join!(terminal.join(viewer), host);

        assert!(matches!(result, Err(AttachError::SessionHostGone)));
        assert!(same_settings(&terminal.settings(), &before));
    }

    #[tokio::test]
    async fn a_terminal_that_goes_away_leaves_with_129() {
        let terminal = TestTerminal::open();
        let TestTerminal { pty, slave } = terminal;
        let (viewer, mut host) = UnixStream::pair().unwrap();

        let host = async {
            protocol::write_message(&mut host, &Message::Snapshot(Vec::new()))
                .await
                .unwrap();
            next_message(&mut host).await;
            drop(pty);
            // Keeps the control socket open: only the terminal is gone.
            std::future::pending::<()>().await;
        };
        let join = tokio::time::timeout(PATIENCE, join(viewer, slave.as_fd(), slave.as_fd()));
        let result = tokio::select! {
            result = join => result.expect("the join ends"),
            () = host => unreachable!("the host does not end"),
        };

        assert_eq!(result.unwrap(), Ended::Exit(129));
    }

    #[tokio::test]
    async fn a_viewer_applies_snapshot_pieces_and_resynchronises_ignoring_what_is_not_for_it() {
        let terminal = TestTerminal::open();
        let (viewer, mut host) = UnixStream::pair().unwrap();
        let mut ledger = ModeLedger::new();
        ledger.feed(b"\x1b[?2004h");
        let resync_reset = ledger.reset();
        let mut ledger = ModeLedger::new();
        ledger.feed(ALTERNATE_SCREEN);
        let leaving_reset = ledger.reset();

        let host = async {
            protocol::write_message(&mut host, &Message::Snapshot(b"\x1b[?2004h".to_vec()))
                .await
                .unwrap();
            next_message(&mut host).await;
            for message in [
                Message::Size(TERMINAL_SIZE),
                Message::Responder { responder: true },
                Message::Output(b"one".to_vec()),
                Message::Resync,
                Message::Snapshot(b"two".to_vec()),
            ] {
                protocol::write_message(&mut host, &message).await.unwrap();
            }
            host.write_all(&frame(999, b"from a later version"))
                .await
                .unwrap();
            for message in [
                Message::Snapshot(ALTERNATE_SCREEN.to_vec()),
                Message::Exit { exit_code: 2 },
            ] {
                protocol::write_message(&mut host, &message).await.unwrap();
            }
        };
        let (result, ()) = tokio::join!(terminal.join(viewer), host);

        assert_eq!(result.unwrap(), Ended::Exit(2));
        let mut expected = b"\x1b[?2004hone".to_vec();
        expected.extend_from_slice(&resync_reset);
        expected.extend_from_slice(b"two");
        expected.extend_from_slice(ALTERNATE_SCREEN);
        expected.extend_from_slice(&leaving_reset);
        let mut written = vec![0; expected.len()];
        terminal.master().read_exact(&mut written).unwrap();
        assert_eq!(written, expected);
    }

    #[tokio::test]
    async fn a_viewer_that_is_let_go_restores_its_terminal_and_reports_it() {
        let terminal = TestTerminal::open();
        let before = terminal.settings();
        let (viewer, mut host) = UnixStream::pair().unwrap();
        let mut ledger = ModeLedger::new();
        ledger.feed(ALTERNATE_SCREEN);
        let reset = ledger.reset();

        let host = async {
            protocol::write_message(&mut host, &Message::Snapshot(ALTERNATE_SCREEN.to_vec()))
                .await
                .unwrap();
            next_message(&mut host).await;
            protocol::write_message(&mut host, &Message::Detached { desktop_viewers: 1 })
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(terminal.join(viewer), host);

        assert_eq!(result.unwrap(), Ended::LetGo);
        let mut expected = ALTERNATE_SCREEN.to_vec();
        expected.extend_from_slice(&reset);
        let mut written = vec![0; expected.len()];
        terminal.master().read_exact(&mut written).unwrap();
        assert_eq!(written, expected);
        assert!(same_settings(&terminal.settings(), &before));
    }

    #[tokio::test]
    async fn a_release_before_the_snapshot_leaves_the_terminal_untouched() {
        let terminal = TestTerminal::open();
        let before = terminal.settings();
        let (viewer, mut host) = UnixStream::pair().unwrap();

        let host = async {
            protocol::write_message(&mut host, &Message::Detached { desktop_viewers: 1 })
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(terminal.join(viewer), host);

        assert_eq!(result.unwrap(), Ended::Exit(0));
        assert!(same_settings(&terminal.settings(), &before));
    }
}
