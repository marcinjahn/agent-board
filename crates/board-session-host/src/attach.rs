//! Joining a running session from a terminal.

use std::io::{self, IsTerminal};
use std::os::fd::BorrowedFd;
use std::time::Duration;

use tokio::net::UnixStream;
use tokio::net::unix::OwnedWriteHalf;
use tokio::runtime::Builder;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::mpsc;

use crate::ledger::ModeLedger;
use crate::protocol::{self, Hello, Message, ProtocolError, Role};
use crate::socket_dir::{ConnectFailure, SessionName, SocketDirectory};
use crate::terminal::{self, RawMode, TerminalEvent, TerminalLink};

/// How long the session host has to answer the handshake and, after it, to send the first message.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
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
/// left alone, and the exit code is 129.
///
/// # Errors
///
/// Returns [`AttachError`] when there is no terminal, the session cannot be joined, or the session
/// host goes away without saying how the program ended.
pub fn attach(options: AttachOptions) -> Result<u8, AttachError> {
    let AttachOptions { socket_dir, name } = options;
    require_terminals(&io::stdin(), &io::stdout())?;

    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|source| AttachError::Connect {
            name: name.clone(),
            source,
        })?;
    let result = runtime.block_on(async {
        let stream = socket_dir
            .connect(&name)
            .await
            .map_err(|failure| connect_error(&name, failure))?;
        join(stream, rustix::stdio::stdin(), rustix::stdio::stdout()).await
    });
    runtime.shutdown_background();
    result
}

#[derive(Debug, thiserror::Error)]
pub enum AttachError {
    #[error("attach needs a terminal on its standard input and output")]
    NotATerminal,
    #[error("there is no session named {0}")]
    NoSuchSession(SessionName),
    #[error("nothing answers on the control socket of session {0}")]
    NotAnswering(SessionName),
    #[error("{0}")]
    Refused(String),
    #[error("the session host did not answer in time")]
    Timeout,
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    #[error("the session host went away")]
    SessionHostGone,
    #[error("the terminal: {0}")]
    Terminal(io::Error),
    #[error("cannot reach session {name}: {source}")]
    Connect {
        name: SessionName,
        source: io::Error,
    },
}

fn require_terminals(input: &impl IsTerminal, output: &impl IsTerminal) -> Result<(), AttachError> {
    if input.is_terminal() && output.is_terminal() {
        Ok(())
    } else {
        Err(AttachError::NotATerminal)
    }
}

fn connect_error(name: &SessionName, failure: ConnectFailure) -> AttachError {
    match failure {
        ConnectFailure::NoSuchSession => AttachError::NoSuchSession(name.clone()),
        ConnectFailure::NotAnswering => AttachError::NotAnswering(name.clone()),
        ConnectFailure::Other(source) => AttachError::Connect {
            name: name.clone(),
            source,
        },
    }
}

/// Performs the handshake on `stream`, takes the terminal on `input` and `output` over once the
/// session host has accepted the viewer, and relays until the viewer leaves.
async fn join(
    mut stream: UnixStream,
    input: BorrowedFd<'_>,
    output: BorrowedFd<'_>,
) -> Result<u8, AttachError> {
    tokio::time::timeout(
        REPLY_TIMEOUT,
        protocol::open(&mut stream, &Hello::new(Role::DesktopViewer)),
    )
    .await
    .map_err(|_| AttachError::Timeout)??;

    let first = tokio::time::timeout(REPLY_TIMEOUT, protocol::read_message(&mut stream))
        .await
        .map_err(|_| AttachError::Timeout)??;
    let modes = match first {
        Some(Message::Modes(modes)) => modes,
        Some(Message::Refused { reason }) => return Err(AttachError::Refused(reason)),
        Some(Message::Exit { exit_code }) => return Ok(exit_code),
        Some(_) => {
            return Err(ProtocolError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "the session host did not start with the modes",
            ))
            .into());
        }
        None => return Err(AttachError::SessionHostGone),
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

    let departure = viewer.relay(modes).await;

    let restored = if departure.restores_terminal() {
        viewer.leave(&raw).await
    } else {
        Ok(())
    };
    departure
        .into_result()
        .and_then(|exit_code| restored.map(|()| exit_code))
}

/// Why the viewer left.
#[derive(Debug)]
enum Departure {
    SessionEnded {
        exit_code: u8,
    },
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

    fn into_result(self) -> Result<u8, AttachError> {
        match self {
            Self::SessionEnded { exit_code } => Ok(exit_code),
            Self::Signal(kind) => Ok(signal_exit_code(kind)),
            Self::HungUp => Ok(signal_exit_code(SignalKind::hangup())),
            Self::SessionHostGone => Err(AttachError::SessionHostGone),
            Self::ProtocolFailed(error) => Err(AttachError::Protocol(error)),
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
    /// Brings the terminal into the program's modes, announces its size and relays both ways.
    async fn relay(&mut self, modes: Vec<u8>) -> Departure {
        self.ledger.feed(&modes);
        if self.terminal.write(modes).await.is_err() {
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
            Some(Ok(Message::Output(bytes))) => {
                self.ledger.feed(&bytes);
                self.terminal
                    .write(bytes)
                    .await
                    .err()
                    .map(|_| Departure::HungUp)
            }
            Some(Ok(Message::Exit { exit_code })) => Some(Departure::SessionEnded { exit_code }),
            Some(Ok(_)) => None,
            Some(Err(error)) => Some(Departure::ProtocolFailed(error)),
            None => Some(Departure::SessionHostGone),
        }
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
            self.send(Message::Size(size)).await;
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

    use super::*;
    use crate::Size;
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

        async fn join(&self, stream: UnixStream) -> Result<u8, AttachError> {
            tokio::time::timeout(
                PATIENCE,
                join(stream, self.slave.as_fd(), self.slave.as_fd()),
            )
            .await
            .expect("the join ends")
        }
    }

    fn same_settings(left: &Termios, right: &Termios) -> bool {
        format!("{left:?}") == format!("{right:?}")
    }

    async fn accept_viewer(host: &mut UnixStream) {
        let opened = protocol::accept(host, &Hello::new(Role::SessionHost))
            .await
            .unwrap();
        assert_eq!(opened.peer, Hello::new(Role::DesktopViewer));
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
        assert_eq!(departure.into_result().unwrap(), 3);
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
            assert_eq!(departure.into_result().unwrap(), code);
        }
    }

    #[test]
    fn a_hung_up_terminal_leaves_with_129_and_restores_nothing() {
        let departure = Departure::HungUp;

        assert!(!departure.restores_terminal());
        assert_eq!(departure.into_result().unwrap(), 129);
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
            Err(AttachError::Protocol(ProtocolError::TruncatedFrame))
        ));
    }

    #[test]
    fn connect_failures_map_to_the_errors_that_name_the_session() {
        let name: SessionName = "work".parse().unwrap();

        let missing = connect_error(&name, ConnectFailure::NoSuchSession);
        let silent = connect_error(&name, ConnectFailure::NotAnswering);
        let other = connect_error(
            &name,
            ConnectFailure::Other(io::ErrorKind::PermissionDenied.into()),
        );

        assert!(matches!(missing, AttachError::NoSuchSession(missing) if missing == name));
        assert!(matches!(silent, AttachError::NotAnswering(silent) if silent == name));
        assert_eq!(
            other.to_string(),
            "cannot reach session work: permission denied"
        );
    }

    #[test]
    fn standard_streams_that_are_not_terminals_are_refused() {
        let not_a_terminal = File::open("/dev/null").unwrap();

        let result = require_terminals(&not_a_terminal, &not_a_terminal);

        assert!(matches!(result, Err(AttachError::NotATerminal)));
    }

    #[tokio::test]
    async fn a_joined_viewer_replays_the_modes_announces_its_size_and_relays_both_ways() {
        let terminal = TestTerminal::open();
        let before = terminal.settings();
        let (viewer, mut host) = UnixStream::pair().unwrap();
        let mut ledger = ModeLedger::new();
        ledger.feed(ALTERNATE_SCREEN);
        let reset = ledger.reset();
        assert_ne!(reset, Vec::<u8>::new());

        let host = async {
            accept_viewer(&mut host).await;
            protocol::write_message(&mut host, &Message::Modes(ALTERNATE_SCREEN.to_vec()))
                .await
                .unwrap();
            assert_eq!(next_message(&mut host).await, Message::Size(TERMINAL_SIZE));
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

        assert_eq!(result.unwrap(), 3);
        let mut expected = ALTERNATE_SCREEN.to_vec();
        expected.extend_from_slice(b"files");
        expected.extend_from_slice(&reset);
        let mut written = vec![0; expected.len()];
        terminal.master().read_exact(&mut written).unwrap();
        assert_eq!(written, expected);
        assert!(same_settings(&terminal.settings(), &before));
    }

    #[tokio::test]
    async fn a_refused_join_leaves_the_terminal_untouched() {
        let terminal = TestTerminal::open();
        let before = terminal.settings();
        let (viewer, mut host) = UnixStream::pair().unwrap();

        let host = async {
            accept_viewer(&mut host).await;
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
            accept_viewer(&mut host).await;
            protocol::write_message(&mut host, &Message::Modes(Vec::new()))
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
            accept_viewer(&mut host).await;
            protocol::write_message(&mut host, &Message::Modes(Vec::new()))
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

        assert_eq!(result.unwrap(), 129);
    }
}
