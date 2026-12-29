//! The peers of a session host's control socket: a viewer, a listing or a control client that
//! speaks the protocol through the library, a client that writes and reads raw frames, and a
//! session host that is not the real one.
//!
//! Everything here is blocking, so that the tests stay synchronous. A [`Peer`] keeps a small
//! runtime of its own, which drains its socket in the background.

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use board_session_host::protocol::{
    self, Hello, Message, ProtocolError, Role, SessionInfo, read_message, write_message,
};
use board_session_host::socket_dir::{NameClaim, SessionName};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::{oneshot, watch};

use super::{PATIENCE, Sandbox, contains};

/// The message type codes of the control socket's frames that the tests write or expect, written
/// out here so that a test of the wire format does not rely on the code that is under test.
pub mod frame_type {
    pub const HELLO: u16 = 1;
    pub const INPUT: u16 = 5;
    pub const SESSION_INFO: u16 = 9;
    pub const VIEWER_SIZE: u16 = 10;
    pub const TAKE_SIZE: u16 = 12;
    pub const MESSAGE: u16 = 15;
    pub const JOIN: u16 = 16;
    pub const RELEASE_SIZE: u16 = 19;
    pub const CONFIRM_HANDLED: u16 = 21;
    pub const HANDLED: u16 = 22;
    pub const SESSION_TAG: u16 = 24;
}

/// One frame of `message_type` holding `payload`, as it is on the wire.
fn frame(message_type: u16, payload: &[u8]) -> Vec<u8> {
    let length = u32::try_from(payload.len() + size_of::<u16>()).expect("a frame that fits");
    let mut frame = length.to_be_bytes().to_vec();
    frame.extend_from_slice(&message_type.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

/// How much of a long byte string a failure message shows: its end.
const SHOWN_BYTES: usize = 256;

fn tail(bytes: &[u8]) -> String {
    let shown = &bytes[bytes.len().saturating_sub(SHOWN_BYTES)..];
    format!("{} bytes, ending \"{}\"", bytes.len(), shown.escape_ascii())
}

/// A message in a few words: the bytes of output or input are counted, not printed.
fn summary(message: &Message) -> String {
    match message {
        Message::Output(bytes) => format!("Output({})", tail(bytes)),
        Message::Input(bytes) => format!("Input({})", tail(bytes)),
        Message::Snapshot(bytes) => format!("Snapshot({})", tail(bytes)),
        other => format!("{other:?}"),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("cannot connect to the control socket: {0}")]
    Connect(io::Error),
    #[error("the handshake did not finish in time")]
    Timeout,
    #[error("the handshake failed: {0}")]
    Handshake(#[from] ProtocolError),
}

/// What the background reader hands over.
enum Delivery {
    Message(Message),
    /// The session host sent something the protocol does not allow.
    Unreadable(ProtocolError),
}

/// What waiting for the next delivery came to.
enum Received {
    Message(Message),
    Nothing,
    Closed,
}

/// A connection to a session host's control socket that has done the handshake, speaking
/// protocol version 1 through the library. A task of its runtime reads the socket as long as the
/// peer is not told to [stop reading](Self::stop_reading), and keeps what it read for the test.
pub struct Peer {
    runtime: Runtime,
    writer: OwnedWriteHalf,
    deliveries: mpsc::Receiver<Delivery>,
    draining: watch::Sender<bool>,
    /// Everything of the program's output and the snapshots that the test has taken so far.
    output: Vec<u8>,
    info: Option<SessionInfo>,
    received: usize,
}

impl Peer {
    /// Connects to session `name` in `role`; panics when that fails.
    pub fn connect(sandbox: &Sandbox, name: &str, role: Role) -> Self {
        Self::try_connect(sandbox, name, role)
            .unwrap_or_else(|error| panic!("cannot join session {name} as {role:?}: {error}"))
    }

    /// Connects to session `name` in `role`, and tells what went wrong when the session host is
    /// not there or speaks no version this peer does.
    pub fn try_connect(sandbox: &Sandbox, name: &str, role: Role) -> Result<Self, ConnectError> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("peer")
            .enable_all()
            .build()
            .expect("the peer's runtime");
        let path = sandbox.socket_path(name);
        let stream = runtime.block_on(async {
            let mut stream = UnixStream::connect(path)
                .await
                .map_err(ConnectError::Connect)?;
            tokio::time::timeout(PATIENCE, protocol::open(&mut stream, &Hello::new(role)))
                .await
                .map_err(|_| ConnectError::Timeout)??;
            Ok::<_, ConnectError>(stream)
        })?;

        let (reader, writer) = stream.into_split();
        let (deliver, deliveries) = mpsc::channel();
        let (draining, wanted) = watch::channel(true);
        runtime.spawn(drain(reader, wanted, deliver));
        Ok(Self {
            runtime,
            writer,
            deliveries,
            draining,
            output: Vec::new(),
            info: None,
            received: 0,
        })
    }

    /// The session information, which is the first message of every connection.
    pub fn info(&mut self) -> SessionInfo {
        if self.received == 0 {
            match self.receive(PATIENCE) {
                Received::Message(Message::SessionInfo(_)) => {}
                Received::Message(other) => panic!(
                    "the first message is not the session information: {}",
                    summary(&other)
                ),
                Received::Nothing => panic!("no session information arrived"),
                Received::Closed => panic!("the connection closed before any session information"),
            }
        }
        self.info
            .clone()
            .expect("the first message was the session information")
    }

    /// Makes this connection a browser viewer; for the `server` role.
    pub fn join(&mut self) {
        self.send(Message::Join);
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "a message is written as it is built"
    )]
    pub fn send(&mut self, message: Message) {
        self.runtime
            .block_on(async {
                tokio::time::timeout(PATIENCE, write_message(&mut self.writer, &message)).await
            })
            .unwrap_or_else(|_| panic!("sending {} took too long", summary(&message)))
            .unwrap_or_else(|error| panic!("cannot send {}: {error}", summary(&message)));
    }

    pub fn send_input(&mut self, bytes: &[u8]) {
        self.send(Message::Input(bytes.to_vec()));
    }

    /// The next message, or `None` when none arrives within `timeout` or the session host has
    /// closed the connection.
    pub fn next(&mut self, timeout: Duration) -> Option<Message> {
        match self.receive(timeout) {
            Received::Message(message) => Some(message),
            Received::Nothing | Received::Closed => None,
        }
    }

    /// The first message after the ones already taken that `predicate` accepts; the messages it
    /// does not accept are passed over.
    pub fn wait_for(
        &mut self,
        mut predicate: impl FnMut(&Message) -> bool,
        timeout: Duration,
    ) -> Message {
        let deadline = Instant::now() + timeout;
        let mut passed_over = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.receive(left) {
                Received::Message(message) if predicate(&message) => return message,
                Received::Message(message) => passed_over.push(summary(&message)),
                Received::Nothing => {
                    panic!("no wanted message within {timeout:?}; got {passed_over:#?}")
                }
                Received::Closed => {
                    panic!("the connection closed with no wanted message; got {passed_over:#?}")
                }
            }
        }
    }

    /// Takes messages until the output received so far contains `needle`, and returns that output:
    /// the bytes of every `Output` and `Snapshot` message, in order.
    pub fn wait_for_output(&mut self, needle: &[u8]) -> Vec<u8> {
        let deadline = Instant::now() + PATIENCE;
        while !contains(&self.output, needle) {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.receive(left) {
                Received::Message(_) => {}
                Received::Nothing => panic!(
                    "the peer did not receive \"{}\"; it received {}",
                    needle.escape_ascii(),
                    tail(&self.output)
                ),
                Received::Closed => panic!(
                    "the connection closed before \"{}\" arrived; it received {}",
                    needle.escape_ascii(),
                    tail(&self.output)
                ),
            }
        }
        self.output.clone()
    }

    /// The bytes of every `Output` and `Snapshot` message taken so far.
    pub fn output(&self) -> Vec<u8> {
        self.output.clone()
    }

    /// Waits until the session host closes the connection, and returns the messages that came
    /// before it.
    pub fn wait_for_close(&mut self) -> Vec<Message> {
        let deadline = Instant::now() + PATIENCE;
        let mut messages = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.receive(left) {
                Received::Message(message) => messages.push(message),
                Received::Nothing => panic!(
                    "the session host did not close the connection; got {:#?}",
                    messages.iter().map(summary).collect::<Vec<_>>()
                ),
                Received::Closed => return messages,
            }
        }
    }

    /// Stops draining the socket, as a viewer that hangs does: what the session host sends fills
    /// the socket's buffer, and then its queue for this peer. Messages read before are still
    /// there to take.
    pub fn stop_reading(&self) {
        self.draining.send_replace(false);
    }

    pub fn resume_reading(&self) {
        self.draining.send_replace(true);
    }

    /// Closes the connection.
    pub fn close(self) {
        drop(self);
    }

    fn receive(&mut self, timeout: Duration) -> Received {
        match self.deliveries.recv_timeout(timeout) {
            Ok(Delivery::Message(message)) => {
                self.record(&message);
                Received::Message(message)
            }
            Ok(Delivery::Unreadable(error)) => {
                panic!("the session host sent what cannot be read: {error}")
            }
            Err(RecvTimeoutError::Timeout) => Received::Nothing,
            Err(RecvTimeoutError::Disconnected) => Received::Closed,
        }
    }

    fn record(&mut self, message: &Message) {
        self.received += 1;
        match message {
            Message::Output(bytes) | Message::Snapshot(bytes) => {
                self.output.extend_from_slice(bytes);
            }
            Message::SessionInfo(info) if self.info.is_none() => self.info = Some(info.clone()),
            _ => {}
        }
    }
}

/// Reads the socket while `wanted` says so, and hands every message over. It ends at the end of
/// the stream, which closes the channel, or when the peer is dropped.
///
/// A pause stops polling the read of the message in hand without dropping it, so that a frame
/// that is read in part is picked up where it was left.
async fn drain(
    mut reader: OwnedReadHalf,
    mut wanted: watch::Receiver<bool>,
    deliver: mpsc::Sender<Delivery>,
) {
    loop {
        let mut reading = pin!(read_message(&mut reader));
        let read = loop {
            if wanted.wait_for(|wanted| *wanted).await.is_err() {
                return;
            }
            tokio::select! {
                biased;
                _ = wanted.wait_for(|wanted| !*wanted) => {}
                read = &mut reading => break read,
            }
        };
        let delivery = match read {
            Ok(Some(message)) => Delivery::Message(message),
            Err(error @ (ProtocolError::Malformed { .. } | ProtocolError::FrameTooLarge(_))) => {
                Delivery::Unreadable(error)
            }
            // The end of the stream, however abrupt: a session host that closes a connection on
            // its own terms may leave the peer's last read cut short.
            Ok(None) | Err(_) => return,
        };
        if deliver.send(delivery).is_err() {
            return;
        }
    }
}

/// One frame as it came over the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub message_type: u16,
    pub payload: Vec<u8>,
}

impl Frame {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.payload).unwrap_or_else(|error| {
            panic!(
                "the payload of type {} is not JSON ({error}): {}",
                self.message_type,
                self.payload.escape_ascii()
            )
        })
    }
}

/// A connection that does no handshake of its own and speaks in frames the test writes byte by
/// byte, for what the library's messages cannot say: unknown types, unknown fields, other
/// versions and broken frames.
pub struct RawClient {
    stream: StdUnixStream,
}

impl RawClient {
    pub fn connect(sandbox: &Sandbox, name: &str) -> Self {
        let stream = StdUnixStream::connect(sandbox.socket_path(name))
            .unwrap_or_else(|error| panic!("cannot connect to session {name}: {error}"));
        stream
            .set_read_timeout(Some(PATIENCE))
            .expect("the read timeout is set");
        stream
            .set_write_timeout(Some(PATIENCE))
            .expect("the write timeout is set");
        Self { stream }
    }

    /// Writes one frame of `message_type` holding `payload`.
    pub fn write_frame(&mut self, message_type: u16, payload: &[u8]) {
        self.write_bytes(&frame(message_type, payload));
    }

    /// Writes a `Hello` offering `versions` in `role`, which may be any string.
    pub fn write_hello(&mut self, versions: &[u16], role: &str) {
        let payload = json!({ "versions": versions, "role": role });
        self.write_frame(
            frame_type::HELLO,
            &serde_json::to_vec(&payload).expect("the hello's JSON"),
        );
    }

    /// Writes bytes as they are.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.stream
            .write_all(bytes)
            .and_then(|()| self.stream.flush())
            .unwrap_or_else(|error| panic!("cannot write to the control socket: {error}"));
    }

    /// The next frame, whatever its type, or `None` when the session host has closed the
    /// connection between two frames. Panics when nothing comes in time.
    pub fn read_frame(&mut self) -> Option<Frame> {
        let mut length = [0; size_of::<u32>()];
        if !self.read_or_end(&mut length) {
            return None;
        }
        let length = u32::from_be_bytes(length) as usize;
        let mut message_type = [0; size_of::<u16>()];
        self.stream
            .read_exact(&mut message_type)
            .expect("the message type of a frame");
        let mut payload = vec![0; length.saturating_sub(size_of::<u16>())];
        self.stream
            .read_exact(&mut payload)
            .expect("the payload of a frame");
        Some(Frame {
            message_type: u16::from_be_bytes(message_type),
            payload,
        })
    }

    /// The next frame of `message_type`, passing over the frames of other types.
    pub fn read_frame_of_type(&mut self, message_type: u16) -> Frame {
        loop {
            let frame = self.read_frame().unwrap_or_else(|| {
                panic!("the connection closed before a frame of type {message_type}")
            });
            if frame.message_type == message_type {
                return frame;
            }
        }
    }

    /// Waits until the session host closes the connection, and returns the frames that came
    /// before it.
    pub fn wait_for_close(&mut self) -> Vec<Frame> {
        std::iter::from_fn(|| self.read_frame()).collect()
    }

    /// Fills `buffer`; `false` when the stream ended before its first byte.
    fn read_or_end(&mut self, buffer: &mut [u8]) -> bool {
        match self.stream.read(buffer) {
            Ok(0) => false,
            Ok(read) => {
                self.stream
                    .read_exact(&mut buffer[read..])
                    .expect("the rest of a frame's length");
                true
            }
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => false,
            Err(error) => panic!("no frame arrived: {error}"),
        }
    }
}

/// The information that the session host of session `name` tells a listing, as it is on the wire.
pub fn session_info_on_the_wire(sandbox: &Sandbox, name: &str) -> Value {
    let mut client = RawClient::connect(sandbox, name);
    client.write_hello(&[1], "listing");
    client.read_frame_of_type(frame_type::SESSION_INFO).json()
}

/// A session host that is not one: it holds a session's name and control socket like the real
/// one, answers each connection's `Hello` with the versions it was given, and closes the
/// connection. It lets a test see how the commands treat a session host of another protocol
/// version.
pub struct FakeSessionHost {
    socket: PathBuf,
    claim: Option<NameClaim>,
    stop: Option<oneshot::Sender<()>>,
    server: Option<JoinHandle<()>>,
}

impl FakeSessionHost {
    /// Claims the name `name`, binds `<name>.sock` in the sandbox's socket directory and starts
    /// answering, offering `versions`.
    pub fn start(sandbox: &Sandbox, name: &str, versions: &[u16]) -> Self {
        let hello = Hello {
            versions: versions.to_vec(),
            role: Role::SessionHost,
        };
        let claim = claim(sandbox, name);
        Self::bind(sandbox, name, Some(claim), Answer::HandshakeOnly(hello))
    }

    /// Like [`FakeSessionHost::start`], but takes the control socket of the running session `name`
    /// from its session host, which keeps the name.
    pub fn in_place_of(sandbox: &Sandbox, name: &str, versions: &[u16]) -> Self {
        let hello = Hello {
            versions: versions.to_vec(),
            role: Role::SessionHost,
        };
        Self::bind(sandbox, name, None, Answer::HandshakeOnly(hello))
    }

    /// Like [`FakeSessionHost::start`], for a session host that tells a listing `info` and drops
    /// every other connection before the handshake is done.
    pub fn answering_listings(sandbox: &Sandbox, info: SessionInfo) -> Self {
        let name = info.name.clone();
        let claim = claim(sandbox, &name);
        let info = serde_json::to_value(info).expect("the information is JSON");
        Self::bind(sandbox, &name, Some(claim), Answer::ListingsOnly(info))
    }

    /// Takes the control socket of the running session `name` from its session host, which keeps
    /// the name, and tells a listing `info`, as a session host of another build words it.
    pub fn telling_in_place_of(sandbox: &Sandbox, name: &str, info: Value) -> Self {
        Self::bind(sandbox, name, None, Answer::ListingsOnly(info))
    }

    fn bind(sandbox: &Sandbox, name: &str, claim: Option<NameClaim>, answer: Answer) -> Self {
        let socket = sandbox.socket_path(name);
        match fs::remove_file(&socket) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                panic!("cannot replace a leftover socket: {error}")
            }
            _ => {}
        }
        let listener = std::os::unix::net::UnixListener::bind(&socket).expect("the socket binds");
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
            .expect("the socket is private");
        listener
            .set_nonblocking(true)
            .expect("the listener is non-blocking");

        let (stop, stopped) = oneshot::channel();
        let server = thread::Builder::new()
            .name("fake-session-host".into())
            .spawn(move || serve(listener, answer, stopped))
            .expect("the fake session host starts");
        Self {
            socket,
            claim,
            stop: Some(stop),
            server: Some(server),
        }
    }

    /// Stops answering and gives up the socket and the name.
    pub fn stop(self) {
        drop(self);
    }
}

fn claim(sandbox: &Sandbox, name: &str) -> NameClaim {
    let directory = sandbox.socket_directory();
    directory.ensure().expect("the socket directory");
    let name: SessionName = name.parse().expect("a valid session name");
    directory.claim(&name).expect("the name is free")
}

impl Drop for FakeSessionHost {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
        let _ = fs::remove_file(&self.socket);
        if let Some(claim) = self.claim.take() {
            let _ = claim.release();
        }
    }
}

impl fmt::Debug for FakeSessionHost {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FakeSessionHost")
            .field("socket", &self.socket)
            .finish_non_exhaustive()
    }
}

fn serve(
    listener: std::os::unix::net::UnixListener,
    answer: Answer,
    mut stopped: oneshot::Receiver<()>,
) {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the fake session host's runtime");
    runtime.block_on(async move {
        let listener = tokio::net::UnixListener::from_std(listener).expect("the listener");
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { return };
                    tokio::spawn(answer.clone().to(stream));
                }
                _ = &mut stopped => return,
            }
        }
    });
}

/// What a [`FakeSessionHost`] does with a connection.
#[derive(Clone)]
enum Answer {
    /// Answers the handshake with this whether or not a version is common, then lets go.
    HandshakeOnly(Hello),
    ListingsOnly(Value),
}

impl Answer {
    async fn to(self, mut stream: UnixStream) {
        match self {
            Self::HandshakeOnly(hello) => {
                let _ = protocol::accept(&mut stream, &hello).await;
            }
            Self::ListingsOnly(info) => {
                let Ok(Some(Message::Hello(hello))) = read_message(&mut stream).await else {
                    return;
                };
                if hello.role != Role::Listing {
                    return;
                }
                let ours = Message::Hello(Hello::new(Role::SessionHost));
                if write_message(&mut stream, &ours).await.is_ok() {
                    let info = frame(frame_type::SESSION_INFO, info.to_string().as_bytes());
                    let _ = stream.write_all(&info).await;
                }
            }
        }
    }
}
