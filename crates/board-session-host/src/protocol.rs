//! Framing, messages and the version handshake of the control socket, protocol version 1.
//!
//! Version 1 is the first released version: from its release on a change within it only adds, and
//! anything that cannot be additive is a new version.
//!
//! A frame is a 4-byte big-endian length, a 2-byte big-endian message type and the payload. The
//! length counts the message type and the payload.

use std::fmt;
use std::io;
use std::str::FromStr;

use board_core::session_tag::SessionTag;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::Size;
use crate::secret::SecretDigest;

/// The protocol versions this build speaks.
pub const SUPPORTED_VERSIONS: &[u16] = &[1];
/// The longest payload of one frame.
pub const MAX_PAYLOAD: usize = 1 << 20;

const LENGTH_BYTES: usize = 4;
const TYPE_BYTES: usize = 2;

// Types 3 and 7 are retired and never reused.
const HELLO: u16 = 1;
const REFUSED: u16 = 2;
const OUTPUT: u16 = 4;
const INPUT: u16 = 5;
const SIZE: u16 = 6;
const EXIT: u16 = 8;
const SESSION_INFO: u16 = 9;
const VIEWER_SIZE: u16 = 10;
const SNAPSHOT: u16 = 11;
const TAKE_SIZE: u16 = 12;
const RESPONDER: u16 = 13;
const RESYNC: u16 = 14;
const MESSAGE: u16 = 15;
const JOIN: u16 = 16;
const DETACH: u16 = 17;
const DETACHED: u16 = 18;
const RELEASE_SIZE: u16 = 19;
const DELIVER: u16 = 20;
const CONFIRM_HANDLED: u16 = 21;
const HANDLED: u16 = 22;
const SESSION_KEY: u16 = 23;
const SESSION_TAG: u16 = 24;

/// What a peer is to the session host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    SessionHost,
    /// Joins the session as a desktop viewer at once.
    DesktopViewer,
    /// A board server's connection, which becomes a browser viewer when it sends `Join`.
    Server,
    /// Receives the session information and nothing else.
    Listing,
    /// Receives the session information, then makes requests of the session host.
    Detach,
    /// Receives the digest of the session key and nothing else.
    SessionKey,
    /// A role a later version added.
    #[serde(other)]
    Unknown,
}

/// The first message each side sends on a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub versions: Vec<u16>,
    pub role: Role,
}

impl Hello {
    /// A `Hello` offering every version this build speaks.
    #[must_use]
    pub fn new(role: Role) -> Self {
        Self {
            versions: SUPPORTED_VERSIONS.to_vec(),
            role,
        }
    }
}

/// Why a cage session is refused where its program is not installed.
pub const NO_CAGE_PROGRAM: &str =
    "a cage session needs claude-cage of agent-cage, which is not on PATH";

/// Where a controllable session runs, which decides the program it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionLocation {
    Host,
    Cage,
}

impl SessionLocation {
    /// The program a session of this location runs.
    #[must_use]
    pub fn program(self) -> &'static str {
        match self {
            Self::Host => "claude",
            Self::Cage => "claude-cage",
        }
    }
}

impl fmt::Display for SessionLocation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Host => "host",
            Self::Cage => "cage",
        })
    }
}

impl FromStr for SessionLocation {
    type Err = InvalidSessionLocation;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "host" => Ok(Self::Host),
            "cage" => Ok(Self::Cage),
            _ => Err(InvalidSessionLocation(value.to_owned())),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the session location is host or cage, not {0}")]
pub struct InvalidSessionLocation(String);

/// What a session runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    /// Also a session whose session host does not say its kind: it knows no other.
    #[default]
    Claude,
    Shell,
    /// A kind this version does not know; the rest of the information stays readable.
    #[serde(other)]
    Unknown,
}

impl fmt::Display for SessionKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Claude => "claude",
            Self::Shell => "shell",
            Self::Unknown => "unknown",
        })
    }
}

/// What kind of viewer is attached to a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewerKind {
    Desktop,
    Browser,
}

/// One viewer attached to a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewerInfo {
    /// Unique for the session's lifetime; the launching terminal has id 0.
    pub id: u64,
    pub kind: ViewerKind,
    /// Whether this is the terminal the session was launched from.
    pub launching: bool,
}

/// What a session host tells every connection first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub name: String,
    #[serde(default)]
    pub kind: SessionKind,
    pub location: SessionLocation,
    /// The directory the program was started in, as lossy UTF-8.
    pub directory: String,
    /// The process id of the trampoline, which becomes the program.
    pub program_pid: u32,
    /// The session host's own process id followed by its ancestors, nearest first, as recorded
    /// when it started.
    pub session_host_pids: Vec<u32>,
    pub size: Size,
    pub viewers: Vec<ViewerInfo>,
    /// The id of the viewer whose terminal sets the session size.
    pub size_owner: Option<u64>,
    /// Whether the session takes [`Message::Deliver`], and its session host answers
    /// [`Message::ConfirmHandled`]. Left out when it does not, as by a session host that does not
    /// know the messages.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub takes_deliveries: bool,
    /// The id of the resumed start whose launcher this is, as the board server gave it. An
    /// identifier and no secret. Left out for any other session, and by a session host that does
    /// not know the member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_start: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Hello(Hello),
    /// The session host closes the connection after it.
    Refused {
        reason: String,
    },
    /// The program's output.
    Output(Vec<u8>),
    /// Input for the program.
    Input(Vec<u8>),
    /// The session size.
    Size(Size),
    /// The program ended with this status.
    Exit {
        exit_code: u8,
    },
    SessionInfo(SessionInfo),
    /// The size of the sending viewer's own terminal.
    ViewerSize(Size),
    /// Bytes that bring a terminal of the session size to the session's current modes and screen.
    /// A snapshot longer than [`MAX_PAYLOAD`] is sent as several consecutive messages, applied in
    /// order.
    Snapshot(Vec<u8>),
    /// Makes the sending viewer the size owner, at this size.
    TakeSize(Size),
    /// Whether the receiving viewer is now the responder.
    Responder {
        responder: bool,
    },
    /// The receiving viewer's pending output was dropped: it resets its terminal, then applies the
    /// snapshot that follows.
    Resync,
    /// A whole message for the message box.
    Message {
        text: String,
    },
    /// Makes a server connection a browser viewer.
    Join,
    /// Asks the session host to let go of every desktop viewer.
    Detach,
    /// How many desktop viewers were let go.
    Detached {
        desktop_viewers: u32,
    },
    /// Gives the size up, when the sending browser viewer is the size owner. Nobody owns the size
    /// from then on, and it stays as it is until a viewer takes it. Sent by the board server only; a
    /// session host that does not know it ignores it.
    ReleaseSize,
    /// A whole message for the program from the board server itself, sent on a connection that has
    /// not joined. It reaches the program as [`Message::Message`] does, but is no viewer's input: it
    /// takes neither the session size nor the responder's role. There is no reply, and a session
    /// that does not [take deliveries](SessionInfo::takes_deliveries) ignores it.
    Deliver {
        text: String,
    },
    /// Asks for [`Message::Handled`]. Sent by the board server only, on a connection that has
    /// joined.
    ConfirmHandled,
    /// Everything the receiving connection sent before its [`Message::ConfirmHandled`] is handled:
    /// what any connection sends from now on reaches the program after it. Each request gets one
    /// reply, in order.
    Handled,
    /// The digest of the key that the session host gave its program.
    SessionKey {
        digest: SecretDigest,
    },
    /// The session tag from now on, or none. Sent by the board server only, on a connection that
    /// has not joined. It has no reply, and the session host keeps the tag in memory only.
    SessionTag {
        tag: Option<SessionTag>,
    },
}

#[derive(Serialize, Deserialize)]
struct RefusedBody {
    reason: String,
}

#[derive(Serialize, Deserialize)]
struct ExitBody {
    exit_code: u8,
}

#[derive(Serialize, Deserialize)]
struct ResponderBody {
    responder: bool,
}

#[derive(Serialize, Deserialize)]
struct MessageBody {
    text: String,
}

#[derive(Serialize, Deserialize)]
struct DetachedBody {
    desktop_viewers: u32,
}

#[derive(Serialize, Deserialize)]
struct SessionKeyBody {
    digest: SecretDigest,
}

#[derive(Serialize, Deserialize)]
struct SessionTagBody {
    /// The tag's word. One that this build does not know reads as no tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
}

/// The payload of a message that carries nothing yet: an object that later versions may add
/// fields to.
#[derive(Serialize, Deserialize)]
struct EmptyBody {}

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("control socket I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("frame payload of {0} bytes exceeds the limit of {MAX_PAYLOAD}")]
    FrameTooLarge(usize),
    #[error("message of type {message_type} is malformed")]
    Malformed {
        message_type: u16,
        source: serde_json::Error,
    },
    #[error("the peer did not start with a hello")]
    NoHello,
    #[error("no common protocol version: we speak {ours:?}, the peer speaks {theirs:?}")]
    NoCommonVersion { ours: Vec<u16>, theirs: Vec<u16> },
    #[error("the stream ended in the middle of a frame")]
    TruncatedFrame,
}

/// Reads the next known message, skipping frames of an unknown type. `Ok(None)` is the end of the
/// stream at a frame boundary.
///
/// # Errors
///
/// Returns [`ProtocolError`] when the stream fails or ends in the middle of a frame, when a frame
/// is longer than [`MAX_PAYLOAD`], or when a payload does not parse.
pub async fn read_message<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<Option<Message>, ProtocolError> {
    loop {
        let Some((message_type, length)) = read_frame_header(reader).await? else {
            return Ok(None);
        };
        let mut payload = vec![0; length];
        reader.read_exact(&mut payload).await.map_err(truncated)?;
        if let Some(message) = decode(message_type, payload)? {
            return Ok(Some(message));
        }
    }
}

/// Writes `message` as one frame and flushes it.
///
/// # Errors
///
/// Returns [`ProtocolError::FrameTooLarge`] when the payload is longer than [`MAX_PAYLOAD`], and
/// the I/O error when the stream fails.
pub async fn write_message<W: AsyncWrite + Unpin>(
    writer: &mut W,
    message: &Message,
) -> Result<(), ProtocolError> {
    let (message_type, payload) = encode(message)?;
    if payload.len() > MAX_PAYLOAD {
        return Err(ProtocolError::FrameTooLarge(payload.len()));
    }
    let length = u32::try_from(payload.len() + TYPE_BYTES)
        .map_err(|_| ProtocolError::FrameTooLarge(payload.len()))?;

    let mut frame = Vec::with_capacity(LENGTH_BYTES + TYPE_BYTES + payload.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&message_type.to_be_bytes());
    frame.extend_from_slice(&payload);
    writer.write_all(&frame).await?;
    writer.flush().await?;
    Ok(())
}

/// The highest version both lists contain.
#[must_use]
pub fn negotiate(ours: &[u16], theirs: &[u16]) -> Option<u16> {
    ours.iter()
        .copied()
        .filter(|version| theirs.contains(version))
        .max()
}

/// A connection after the handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// The version both sides speak.
    pub version: u16,
    pub peer: Hello,
}

/// The connecting side of the handshake: sends `ours`, then reads the peer's `Hello`.
///
/// # Errors
///
/// Returns [`ProtocolError::NoHello`] when the peer's first message is not a `Hello`,
/// [`ProtocolError::NoCommonVersion`] when the versions do not overlap, and the other
/// [`ProtocolError`]s of reading and writing.
pub async fn open<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    ours: &Hello,
) -> Result<Opened, ProtocolError> {
    write_message(stream, &Message::Hello(ours.clone())).await?;
    let peer = read_hello(stream).await?;
    settle(ours, peer)
}

/// The session host's side of the handshake: reads the peer's `Hello`, then sends `ours` even
/// when there is no common version, so that the peer can tell.
///
/// # Errors
///
/// Returns [`ProtocolError::NoHello`] when the peer's first message is not a `Hello`,
/// [`ProtocolError::NoCommonVersion`] when the versions do not overlap, and the other
/// [`ProtocolError`]s of reading and writing.
pub async fn accept<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    ours: &Hello,
) -> Result<Opened, ProtocolError> {
    let peer = read_hello(stream).await?;
    write_message(stream, &Message::Hello(ours.clone())).await?;
    settle(ours, peer)
}

async fn read_hello<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Hello, ProtocolError> {
    match read_message(reader).await? {
        Some(Message::Hello(hello)) => Ok(hello),
        _ => Err(ProtocolError::NoHello),
    }
}

fn settle(ours: &Hello, peer: Hello) -> Result<Opened, ProtocolError> {
    match negotiate(&ours.versions, &peer.versions) {
        Some(version) => Ok(Opened { version, peer }),
        None => Err(ProtocolError::NoCommonVersion {
            ours: ours.versions.clone(),
            theirs: peer.versions,
        }),
    }
}

/// Reads a frame's message type and payload length, or `None` at the end of the stream.
async fn read_frame_header<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<Option<(u16, usize)>, ProtocolError> {
    let mut length = [0; LENGTH_BYTES];
    if reader.read(&mut length[..1]).await? == 0 {
        return Ok(None);
    }
    reader
        .read_exact(&mut length[1..])
        .await
        .map_err(truncated)?;
    let mut message_type = [0; TYPE_BYTES];
    reader
        .read_exact(&mut message_type)
        .await
        .map_err(truncated)?;

    let length = u32::from_be_bytes(length) as usize;
    let payload = length.checked_sub(TYPE_BYTES).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "a frame is shorter than its message type",
        )
    })?;
    if payload > MAX_PAYLOAD {
        return Err(ProtocolError::FrameTooLarge(payload));
    }
    Ok(Some((u16::from_be_bytes(message_type), payload)))
}

fn truncated(error: io::Error) -> ProtocolError {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        ProtocolError::TruncatedFrame
    } else {
        ProtocolError::Io(error)
    }
}

/// `None` for a message type this build does not know.
fn decode(message_type: u16, payload: Vec<u8>) -> Result<Option<Message>, ProtocolError> {
    Ok(Some(match message_type {
        HELLO => Message::Hello(parse(message_type, &payload)?),
        REFUSED => Message::Refused {
            reason: parse::<RefusedBody>(message_type, &payload)?.reason,
        },
        OUTPUT => Message::Output(payload),
        INPUT => Message::Input(payload),
        SIZE => Message::Size(parse(message_type, &payload)?),
        EXIT => Message::Exit {
            exit_code: parse::<ExitBody>(message_type, &payload)?.exit_code,
        },
        SESSION_INFO => Message::SessionInfo(parse(message_type, &payload)?),
        VIEWER_SIZE => Message::ViewerSize(parse(message_type, &payload)?),
        SNAPSHOT => Message::Snapshot(payload),
        TAKE_SIZE => Message::TakeSize(parse(message_type, &payload)?),
        RESPONDER => Message::Responder {
            responder: parse::<ResponderBody>(message_type, &payload)?.responder,
        },
        RESYNC => {
            parse::<EmptyBody>(message_type, &payload)?;
            Message::Resync
        }
        MESSAGE => Message::Message {
            text: parse::<MessageBody>(message_type, &payload)?.text,
        },
        JOIN => {
            parse::<EmptyBody>(message_type, &payload)?;
            Message::Join
        }
        DETACH => {
            parse::<EmptyBody>(message_type, &payload)?;
            Message::Detach
        }
        DETACHED => Message::Detached {
            desktop_viewers: parse::<DetachedBody>(message_type, &payload)?.desktop_viewers,
        },
        RELEASE_SIZE => {
            parse::<EmptyBody>(message_type, &payload)?;
            Message::ReleaseSize
        }
        DELIVER => Message::Deliver {
            text: parse::<MessageBody>(message_type, &payload)?.text,
        },
        CONFIRM_HANDLED => {
            parse::<EmptyBody>(message_type, &payload)?;
            Message::ConfirmHandled
        }
        HANDLED => {
            parse::<EmptyBody>(message_type, &payload)?;
            Message::Handled
        }
        SESSION_KEY => Message::SessionKey {
            digest: parse::<SessionKeyBody>(message_type, &payload)?.digest,
        },
        SESSION_TAG => Message::SessionTag {
            tag: parse::<SessionTagBody>(message_type, &payload)?
                .tag
                .as_deref()
                .and_then(SessionTag::from_word),
        },
        _ => return Ok(None),
    }))
}

fn encode(message: &Message) -> Result<(u16, Vec<u8>), ProtocolError> {
    Ok(match message {
        Message::Hello(hello) => (HELLO, to_json(HELLO, hello)?),
        Message::Refused { reason } => (
            REFUSED,
            to_json(
                REFUSED,
                &RefusedBody {
                    reason: reason.clone(),
                },
            )?,
        ),
        Message::Output(bytes) => (OUTPUT, bytes.clone()),
        Message::Input(bytes) => (INPUT, bytes.clone()),
        Message::Size(size) => (SIZE, to_json(SIZE, size)?),
        Message::Exit { exit_code } => (
            EXIT,
            to_json(
                EXIT,
                &ExitBody {
                    exit_code: *exit_code,
                },
            )?,
        ),
        Message::SessionInfo(info) => (SESSION_INFO, to_json(SESSION_INFO, info)?),
        Message::ViewerSize(size) => (VIEWER_SIZE, to_json(VIEWER_SIZE, size)?),
        Message::Snapshot(bytes) => (SNAPSHOT, bytes.clone()),
        Message::TakeSize(size) => (TAKE_SIZE, to_json(TAKE_SIZE, size)?),
        Message::Responder { responder } => (
            RESPONDER,
            to_json(
                RESPONDER,
                &ResponderBody {
                    responder: *responder,
                },
            )?,
        ),
        Message::Resync => (RESYNC, to_json(RESYNC, &EmptyBody {})?),
        Message::Message { text } => (
            MESSAGE,
            to_json(MESSAGE, &MessageBody { text: text.clone() })?,
        ),
        Message::Join => (JOIN, to_json(JOIN, &EmptyBody {})?),
        Message::Detach => (DETACH, to_json(DETACH, &EmptyBody {})?),
        Message::Detached { desktop_viewers } => (
            DETACHED,
            to_json(
                DETACHED,
                &DetachedBody {
                    desktop_viewers: *desktop_viewers,
                },
            )?,
        ),
        Message::ReleaseSize => (RELEASE_SIZE, to_json(RELEASE_SIZE, &EmptyBody {})?),
        Message::Deliver { text } => (
            DELIVER,
            to_json(DELIVER, &MessageBody { text: text.clone() })?,
        ),
        Message::ConfirmHandled => (CONFIRM_HANDLED, to_json(CONFIRM_HANDLED, &EmptyBody {})?),
        Message::Handled => (HANDLED, to_json(HANDLED, &EmptyBody {})?),
        Message::SessionKey { digest } => (
            SESSION_KEY,
            to_json(SESSION_KEY, &SessionKeyBody { digest: *digest })?,
        ),
        Message::SessionTag { tag } => (
            SESSION_TAG,
            to_json(
                SESSION_TAG,
                &SessionTagBody {
                    tag: tag.map(|tag| tag.word().to_owned()),
                },
            )?,
        ),
    })
}

fn parse<T: DeserializeOwned>(message_type: u16, payload: &[u8]) -> Result<T, ProtocolError> {
    serde_json::from_slice(payload).map_err(|source| ProtocolError::Malformed {
        message_type,
        source,
    })
}

fn to_json<T: Serialize>(message_type: u16, value: &T) -> Result<Vec<u8>, ProtocolError> {
    serde_json::to_vec(value).map_err(|source| ProtocolError::Malformed {
        message_type,
        source,
    })
}

#[cfg(test)]
mod tests {
    use tokio::io::duplex;

    use super::*;
    use crate::secret::SessionKey;

    fn frame(message_type: u16, payload: &[u8]) -> Vec<u8> {
        let length = u32::try_from(payload.len() + TYPE_BYTES).unwrap();
        let mut frame = length.to_be_bytes().to_vec();
        frame.extend_from_slice(&message_type.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    async fn read_all(bytes: &[u8]) -> Result<Vec<Message>, ProtocolError> {
        let mut reader = bytes;
        let mut messages = Vec::new();
        while let Some(message) = read_message(&mut reader).await? {
            messages.push(message);
        }
        Ok(messages)
    }

    fn size(cols: u16, rows: u16) -> Size {
        Size { cols, rows }
    }

    fn session_info() -> SessionInfo {
        SessionInfo {
            name: "api".to_owned(),
            kind: SessionKind::Claude,
            location: SessionLocation::Cage,
            directory: "/home/user/code/api".to_owned(),
            program_pid: 4242,
            session_host_pids: vec![4240, 4100, 4099, 1],
            size: size(113, 53),
            viewers: vec![
                ViewerInfo {
                    id: 0,
                    kind: ViewerKind::Desktop,
                    launching: true,
                },
                ViewerInfo {
                    id: 3,
                    kind: ViewerKind::Browser,
                    launching: false,
                },
            ],
            size_owner: Some(0),
            takes_deliveries: false,
            resumed_start: None,
        }
    }

    #[tokio::test]
    async fn every_message_round_trips() {
        let messages = [
            Message::Hello(Hello::new(Role::DesktopViewer)),
            Message::Refused {
                reason: "unknown role".to_owned(),
            },
            Message::Output(vec![0, 1, 2, 255]),
            Message::Output(Vec::new()),
            Message::Input(b"ls\r".to_vec()),
            Message::Size(size(120, 40)),
            Message::Exit { exit_code: 0 },
            Message::Exit { exit_code: 255 },
            Message::SessionInfo(session_info()),
            Message::SessionInfo(SessionInfo {
                size_owner: None,
                viewers: Vec::new(),
                ..session_info()
            }),
            Message::SessionInfo(SessionInfo {
                takes_deliveries: true,
                ..session_info()
            }),
            Message::ViewerSize(size(80, 24)),
            Message::Snapshot(b"\x1b[?1049h".to_vec()),
            Message::TakeSize(size(46, 30)),
            Message::Responder { responder: true },
            Message::Responder { responder: false },
            Message::Resync,
            Message::Message {
                text: "run the tests \"now\"\n".to_owned(),
            },
            Message::Join,
            Message::Detach,
            Message::Detached { desktop_viewers: 2 },
            Message::ReleaseSize,
            Message::Deliver {
                text: "my answer\n\"yes\"".to_owned(),
            },
            Message::ConfirmHandled,
            Message::Handled,
            Message::SessionKey {
                digest: SessionKey::shown("abs_example").unwrap().digest(),
            },
            Message::SessionTag {
                tag: Some(SessionTag::Lime),
            },
            Message::SessionTag { tag: None },
        ];
        let (mut writer, mut reader) = duplex(64 * 1024);

        for message in &messages {
            write_message(&mut writer, message).await.unwrap();
        }
        drop(writer);

        let mut read = Vec::new();
        while let Some(message) = read_message(&mut reader).await.unwrap() {
            read.push(message);
        }
        assert_eq!(read, messages);
    }

    #[tokio::test]
    async fn the_wire_format_is_a_length_a_type_and_the_payload() {
        let mut written = Vec::new();

        write_message(&mut written, &Message::Input(b"hi".to_vec()))
            .await
            .unwrap();
        write_message(&mut written, &Message::Exit { exit_code: 3 })
            .await
            .unwrap();

        let mut expected = frame(5, b"hi");
        expected.extend(frame(8, br#"{"exit_code":3}"#));
        assert_eq!(written, expected);
    }

    #[tokio::test]
    async fn every_message_has_its_type_code_and_payload() {
        let cases = [
            (
                Message::Refused {
                    reason: "unknown role".to_owned(),
                },
                frame(2, br#"{"reason":"unknown role"}"#),
            ),
            (Message::Output(b"out".to_vec()), frame(4, b"out")),
            (
                Message::Size(size(113, 53)),
                frame(6, br#"{"cols":113,"rows":53}"#),
            ),
            (
                Message::ViewerSize(size(80, 24)),
                frame(10, br#"{"cols":80,"rows":24}"#),
            ),
            (Message::Snapshot(b"snap".to_vec()), frame(11, b"snap")),
            (
                Message::TakeSize(size(46, 30)),
                frame(12, br#"{"cols":46,"rows":30}"#),
            ),
            (
                Message::Responder { responder: true },
                frame(13, br#"{"responder":true}"#),
            ),
            (Message::Resync, frame(14, b"{}")),
            (
                Message::Message {
                    text: "hi".to_owned(),
                },
                frame(15, br#"{"text":"hi"}"#),
            ),
            (Message::Join, frame(16, b"{}")),
            (Message::Detach, frame(17, b"{}")),
            (
                Message::Detached { desktop_viewers: 1 },
                frame(18, br#"{"desktop_viewers":1}"#),
            ),
            (Message::ReleaseSize, frame(19, b"{}")),
            (
                Message::Deliver {
                    text: "hi".to_owned(),
                },
                frame(20, br#"{"text":"hi"}"#),
            ),
            (Message::ConfirmHandled, frame(21, b"{}")),
            (Message::Handled, frame(22, b"{}")),
            (
                Message::SessionKey {
                    digest: SessionKey::shown("abs_example").unwrap().digest(),
                },
                frame(
                    23,
                    br#"{"digest":"OSn1tVY44dZUqS8YePZeS3GlUIuJagwkeT0jUxrT3ag"}"#,
                ),
            ),
            (
                Message::SessionTag {
                    tag: Some(SessionTag::Teal),
                },
                frame(24, br#"{"tag":"teal"}"#),
            ),
            (Message::SessionTag { tag: None }, frame(24, b"{}")),
        ];

        for (message, expected) in cases {
            let mut written = Vec::new();

            write_message(&mut written, &message).await.unwrap();

            assert_eq!(written, expected, "{message:?}");
        }
    }

    #[tokio::test]
    async fn a_hello_is_written_as_json_with_kebab_case_roles() {
        let roles = [
            (Role::SessionHost, "session-host"),
            (Role::DesktopViewer, "desktop-viewer"),
            (Role::Server, "server"),
            (Role::Listing, "listing"),
            (Role::Detach, "detach"),
            (Role::SessionKey, "session-key"),
        ];

        for (role, name) in roles {
            let mut written = Vec::new();

            write_message(&mut written, &Message::Hello(Hello::new(role)))
                .await
                .unwrap();

            let json = format!(r#"{{"versions":[1],"role":"{name}"}}"#);
            assert_eq!(written, frame(1, json.as_bytes()));
        }
    }

    #[tokio::test]
    async fn the_session_information_is_written_with_all_its_fields() {
        let mut written = Vec::new();

        write_message(&mut written, &Message::SessionInfo(session_info()))
            .await
            .unwrap();

        let json = br#"{"name":"api","kind":"claude","location":"cage","directory":"/home/user/code/api","program_pid":4242,"session_host_pids":[4240,4100,4099,1],"size":{"cols":113,"rows":53},"viewers":[{"id":0,"kind":"desktop","launching":true},{"id":3,"kind":"browser","launching":false}],"size_owner":0}"#;
        assert_eq!(written, frame(9, json));
    }

    #[tokio::test]
    async fn a_session_without_a_size_owner_writes_null() {
        let info = SessionInfo {
            viewers: Vec::new(),
            size_owner: None,
            ..session_info()
        };
        let mut written = Vec::new();

        write_message(&mut written, &Message::SessionInfo(info))
            .await
            .unwrap();

        let payload = &written[LENGTH_BYTES + TYPE_BYTES..];
        assert!(payload.ends_with(br#""viewers":[],"size_owner":null}"#));
    }

    #[tokio::test]
    async fn a_session_that_takes_deliveries_says_so_and_any_other_leaves_it_out() {
        for (takes_deliveries, ending) in [
            (true, &br#""size_owner":0,"takes_deliveries":true}"#[..]),
            (false, &br#""size_owner":0}"#[..]),
        ] {
            let info = SessionInfo {
                takes_deliveries,
                ..session_info()
            };
            let mut written = Vec::new();

            write_message(&mut written, &Message::SessionInfo(info.clone()))
                .await
                .unwrap();

            assert!(written.ends_with(ending), "{takes_deliveries}");
            assert_eq!(
                read_all(&written).await.unwrap(),
                [Message::SessionInfo(info)]
            );
        }
    }

    #[tokio::test]
    async fn the_session_of_a_resumed_start_tells_its_id_and_any_other_leaves_it_out() {
        for (resumed_start, ending) in [
            (
                Some("5eed"),
                &br#""size_owner":0,"resumed_start":"5eed"}"#[..],
            ),
            (None, &br#""size_owner":0}"#[..]),
        ] {
            let info = SessionInfo {
                resumed_start: resumed_start.map(str::to_owned),
                ..session_info()
            };
            let mut written = Vec::new();

            write_message(&mut written, &Message::SessionInfo(info.clone()))
                .await
                .unwrap();

            assert!(written.ends_with(ending), "{resumed_start:?}");
            assert_eq!(
                read_all(&written).await.unwrap(),
                [Message::SessionInfo(info)]
            );
        }
    }

    #[tokio::test]
    async fn a_reader_that_does_not_know_the_id_of_a_resumed_start_reads_the_rest() {
        #[derive(Debug, PartialEq, Deserialize)]
        struct WithoutTheId {
            name: String,
            location: SessionLocation,
            program_pid: u32,
            session_host_pids: Vec<u32>,
            size_owner: Option<u64>,
            #[serde(default)]
            takes_deliveries: bool,
        }
        let info = SessionInfo {
            takes_deliveries: true,
            resumed_start: Some("5eed".to_owned()),
            ..session_info()
        };
        let mut written = Vec::new();

        write_message(&mut written, &Message::SessionInfo(info))
            .await
            .unwrap();

        let payload = &written[LENGTH_BYTES + TYPE_BYTES..];
        assert_eq!(
            serde_json::from_slice::<WithoutTheId>(payload).unwrap(),
            WithoutTheId {
                name: "api".to_owned(),
                location: SessionLocation::Cage,
                program_pid: 4242,
                session_host_pids: vec![4240, 4100, 4099, 1],
                size_owner: Some(0),
                takes_deliveries: true,
            }
        );
    }

    #[tokio::test]
    async fn an_unknown_type_between_two_known_ones_is_skipped() {
        let mut bytes = frame(4, b"before");
        bytes.extend(frame(999, b"from a later version"));
        bytes.extend(frame(0, b""));
        bytes.extend(frame(5, b"after"));

        let messages = read_all(&bytes).await.unwrap();

        assert_eq!(
            messages,
            [
                Message::Output(b"before".to_vec()),
                Message::Input(b"after".to_vec())
            ]
        );
    }

    #[tokio::test]
    async fn the_retired_types_are_skipped_as_unknown() {
        let mut bytes = frame(3, b"\x1b[?1049h");
        bytes.extend(frame(4, b"between"));
        bytes.extend(frame(7, br#"{"change":"restore"}"#));
        bytes.extend(frame(5, b"after"));

        let messages = read_all(&bytes).await.unwrap();

        assert_eq!(
            messages,
            [
                Message::Output(b"between".to_vec()),
                Message::Input(b"after".to_vec())
            ]
        );
    }

    #[tokio::test]
    async fn a_session_tag_this_build_does_not_know_reads_as_none() {
        let frames = [
            frame(24, br#"{"tag":"mauve"}"#),
            frame(24, br#"{"tag":null}"#),
            frame(24, br#"{"tag":"pink","since":4}"#),
        ];

        let messages = read_all(&frames.concat()).await.unwrap();

        assert_eq!(
            messages,
            [
                Message::SessionTag { tag: None },
                Message::SessionTag { tag: None },
                Message::SessionTag {
                    tag: Some(SessionTag::Pink)
                },
            ]
        );
    }

    #[tokio::test]
    async fn unknown_json_fields_are_ignored_in_every_json_payload() {
        let info = br#"{"name":"api","location":"host","directory":"/d","program_pid":7,"session_host_pids":[6],"size":{"cols":80,"rows":24,"pixels":1},"viewers":[{"id":0,"kind":"desktop","launching":true,"since":"now"}],"size_owner":null,"uptime":3}"#;
        let frames = [
            frame(1, br#"{"versions":[1],"role":"server","features":["x"]}"#),
            frame(2, br#"{"reason":"busy","retry_after":3}"#),
            frame(6, br#"{"cols":80,"rows":24,"pixels":[1,2]}"#),
            frame(8, br#"{"exit_code":7,"signal":null}"#),
            frame(9, info),
            frame(10, br#"{"cols":90,"rows":30,"dpi":2}"#),
            frame(12, br#"{"cols":46,"rows":30,"reason":"phone"}"#),
            frame(13, br#"{"responder":false,"since":4}"#),
            frame(14, br#"{"after":"snapshot"}"#),
            frame(15, br#"{"text":"hi","urgent":true}"#),
            frame(16, br#"{"token":"x"}"#),
            frame(17, br#"{"force":true}"#),
            frame(18, br#"{"desktop_viewers":2,"browser_viewers":1}"#),
            frame(20, br#"{"text":"yes","mark":"x"}"#),
        ];

        let messages = read_all(&frames.concat()).await.unwrap();

        assert_eq!(
            messages,
            [
                Message::Hello(Hello {
                    versions: vec![1],
                    role: Role::Server
                }),
                Message::Refused {
                    reason: "busy".to_owned()
                },
                Message::Size(size(80, 24)),
                Message::Exit { exit_code: 7 },
                Message::SessionInfo(SessionInfo {
                    name: "api".to_owned(),
                    kind: SessionKind::Claude,
                    location: SessionLocation::Host,
                    directory: "/d".to_owned(),
                    program_pid: 7,
                    session_host_pids: vec![6],
                    size: size(80, 24),
                    viewers: vec![ViewerInfo {
                        id: 0,
                        kind: ViewerKind::Desktop,
                        launching: true
                    }],
                    size_owner: None,
                    takes_deliveries: false,
                    resumed_start: None,
                }),
                Message::ViewerSize(size(90, 30)),
                Message::TakeSize(size(46, 30)),
                Message::Responder { responder: false },
                Message::Resync,
                Message::Message {
                    text: "hi".to_owned()
                },
                Message::Join,
                Message::Detach,
                Message::Detached { desktop_viewers: 2 },
                Message::Deliver {
                    text: "yes".to_owned()
                },
            ]
        );
    }

    #[tokio::test]
    async fn the_kind_of_a_session_is_one_word_and_an_unknown_one_leaves_the_rest_readable() {
        for (kind, word) in [
            (SessionKind::Claude, r#""claude""#),
            (SessionKind::Shell, r#""shell""#),
        ] {
            assert_eq!(serde_json::to_string(&kind).unwrap(), word);
            assert_eq!(serde_json::from_str::<SessionKind>(word).unwrap(), kind);
        }

        let info = br#"{"name":"api","kind":"editor","location":"cage","directory":"/home/user/code/api","program_pid":4242,"session_host_pids":[4240,4100,4099,1],"size":{"cols":113,"rows":53},"viewers":[{"id":0,"kind":"desktop","launching":true},{"id":3,"kind":"browser","launching":false}],"size_owner":0}"#;

        assert_eq!(
            read_all(&frame(9, info)).await.unwrap(),
            [Message::SessionInfo(SessionInfo {
                kind: SessionKind::Unknown,
                ..session_info()
            })]
        );
    }

    #[tokio::test]
    async fn an_unknown_role_and_extra_hello_fields_are_tolerated() {
        let bytes = frame(
            1,
            br#"{"versions":[1,2],"role":"telepath","features":["x"]}"#,
        );

        let messages = read_all(&bytes).await.unwrap();

        assert_eq!(
            messages,
            [Message::Hello(Hello {
                versions: vec![1, 2],
                role: Role::Unknown
            })]
        );
    }

    #[test]
    fn the_session_location_names_its_program_and_converts_to_and_from_text() {
        assert_eq!(SessionLocation::Host.program(), "claude");
        assert_eq!(SessionLocation::Cage.program(), "claude-cage");
        assert_eq!(SessionLocation::Host.to_string(), "host");
        assert_eq!(SessionLocation::Cage.to_string(), "cage");
        assert_eq!(
            "host".parse::<SessionLocation>().unwrap(),
            SessionLocation::Host
        );
        assert_eq!(
            "cage".parse::<SessionLocation>().unwrap(),
            SessionLocation::Cage
        );
        for value in ["", "Host", "cage ", "claude"] {
            let error = value.parse::<SessionLocation>().unwrap_err();

            assert_eq!(
                error.to_string(),
                format!("the session location is host or cage, not {value}")
            );
        }
    }

    #[tokio::test]
    async fn a_payload_that_does_not_parse_is_malformed() {
        let bytes = frame(8, br#"{"exit_code":256}"#);

        let result = read_all(&bytes).await;

        assert!(matches!(
            result,
            Err(ProtocolError::Malformed {
                message_type: 8,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn an_oversized_length_is_refused() {
        let mut bytes = u32::try_from(MAX_PAYLOAD + TYPE_BYTES + 1)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        bytes.extend_from_slice(&4u16.to_be_bytes());

        let result = read_all(&bytes).await;

        assert!(matches!(
            result,
            Err(ProtocolError::FrameTooLarge(size)) if size == MAX_PAYLOAD + 1
        ));
    }

    #[tokio::test]
    async fn an_oversized_frame_of_an_unknown_type_is_refused_too() {
        let mut bytes = u32::MAX.to_be_bytes().to_vec();
        bytes.extend_from_slice(&999u16.to_be_bytes());

        let result = read_all(&bytes).await;

        assert!(matches!(result, Err(ProtocolError::FrameTooLarge(_))));
    }

    #[tokio::test]
    async fn a_payload_of_the_largest_size_is_accepted() {
        let payload = vec![7; MAX_PAYLOAD];
        let mut written = Vec::new();

        write_message(&mut written, &Message::Snapshot(payload.clone()))
            .await
            .unwrap();
        let messages = read_all(&written).await.unwrap();

        assert_eq!(messages, [Message::Snapshot(payload)]);
    }

    #[tokio::test]
    async fn writing_an_oversized_payload_fails_and_writes_nothing() {
        let mut written = Vec::new();

        let result = write_message(&mut written, &Message::Output(vec![0; MAX_PAYLOAD + 1])).await;

        assert!(matches!(result, Err(ProtocolError::FrameTooLarge(_))));
        assert_eq!(written, Vec::<u8>::new());
    }

    #[tokio::test]
    async fn a_frame_shorter_than_its_type_is_an_error() {
        let mut bytes = 1u32.to_be_bytes().to_vec();
        bytes.extend_from_slice(&4u16.to_be_bytes());

        let result = read_all(&bytes).await;

        assert!(matches!(result, Err(ProtocolError::Io(_))));
    }

    #[tokio::test]
    async fn a_clean_end_of_stream_gives_none() {
        let mut reader: &[u8] = &[];

        let message = read_message(&mut reader).await.unwrap();

        assert_eq!(message, None);
    }

    #[tokio::test]
    async fn a_stream_ending_inside_a_frame_is_truncated() {
        let whole = frame(4, b"some output");
        let ends = [1, 3, 4, 5, 6, whole.len() - 1];

        for end in ends {
            let result = read_all(&whole[..end]).await;

            assert!(
                matches!(result, Err(ProtocolError::TruncatedFrame)),
                "ending after {end} bytes"
            );
        }
    }

    #[tokio::test]
    async fn a_stream_ending_inside_an_unknown_frame_is_truncated() {
        let whole = frame(999, b"from a later version");

        let result = read_all(&whole[..whole.len() - 1]).await;

        assert!(matches!(result, Err(ProtocolError::TruncatedFrame)));
    }

    #[test]
    fn the_highest_common_version_is_negotiated() {
        assert_eq!(negotiate(&[1], &[1, 2]), Some(1));
        assert_eq!(negotiate(&[0, 1, 2], &[1, 2, 3]), Some(2));
        assert_eq!(negotiate(&[2, 1], &[1, 2]), Some(2));
    }

    #[test]
    fn no_version_is_negotiated_without_a_common_one() {
        assert_eq!(negotiate(&[1], &[0]), None);
        assert_eq!(negotiate(&[1], &[]), None);
        assert_eq!(negotiate(&[], &[1]), None);
    }

    #[tokio::test]
    async fn open_and_accept_agree_on_version_1() {
        let (mut connecting, mut accepting) = duplex(1024);
        let viewer = Hello::new(Role::DesktopViewer);
        let host = Hello::new(Role::SessionHost);

        let (opened, accepted) = tokio::join!(
            open(&mut connecting, &viewer),
            accept(&mut accepting, &host)
        );

        let (opened, accepted) = (opened.unwrap(), accepted.unwrap());
        assert_eq!(opened.version, 1);
        assert_eq!(opened.peer, host);
        assert_eq!(accepted.version, 1);
        assert_eq!(accepted.peer, viewer);
    }

    #[tokio::test]
    async fn open_against_a_peer_that_speaks_only_version_0_fails_with_its_versions() {
        let (mut connecting, mut accepting) = duplex(1024);
        let viewer = Hello::new(Role::DesktopViewer);
        let old_host = Hello {
            versions: vec![0],
            role: Role::SessionHost,
        };

        let (opened, accepted) = tokio::join!(
            open(&mut connecting, &viewer),
            accept(&mut accepting, &old_host)
        );

        assert!(matches!(
            opened,
            Err(ProtocolError::NoCommonVersion { ours, theirs }) if ours == [1] && theirs == [0]
        ));
        assert!(matches!(
            accepted,
            Err(ProtocolError::NoCommonVersion { ours, theirs }) if ours == [0] && theirs == [1]
        ));
    }

    #[tokio::test]
    async fn accept_answers_a_peer_with_no_common_version_and_both_sides_fail() {
        let (mut connecting, mut accepting) = duplex(1024);
        let viewer = Hello {
            versions: vec![2],
            role: Role::DesktopViewer,
        };
        let host = Hello::new(Role::SessionHost);

        let (opened, accepted) = tokio::join!(
            open(&mut connecting, &viewer),
            accept(&mut accepting, &host)
        );

        assert!(matches!(
            opened,
            Err(ProtocolError::NoCommonVersion { ours, theirs }) if ours == [2] && theirs == [1]
        ));
        assert!(matches!(
            accepted,
            Err(ProtocolError::NoCommonVersion { ours, theirs }) if ours == [1] && theirs == [2]
        ));
    }

    #[tokio::test]
    async fn a_first_message_that_is_not_a_hello_is_refused() {
        let (mut connecting, mut accepting) = duplex(1024);
        write_message(&mut connecting, &Message::Output(b"output".to_vec()))
            .await
            .unwrap();
        let host = Hello::new(Role::SessionHost);

        let result = accept(&mut accepting, &host).await;

        assert!(matches!(result, Err(ProtocolError::NoHello)));
    }

    #[tokio::test]
    async fn a_stream_ending_before_the_hello_is_refused() {
        let (connecting, mut accepting) = duplex(1024);
        drop(connecting);
        let host = Hello::new(Role::SessionHost);

        let result = accept(&mut accepting, &host).await;

        assert!(matches!(result, Err(ProtocolError::NoHello)));
    }
}
