//! Framing, messages and the version handshake of the control socket.
//!
//! A frame is a 4-byte big-endian length, a 2-byte big-endian message type and the payload. The
//! length counts the message type and the payload.

use std::io;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::Size;

/// The protocol versions this build speaks.
pub const SUPPORTED_VERSIONS: &[u16] = &[0];
/// The longest payload of one frame.
pub const MAX_PAYLOAD: usize = 1 << 20;

const LENGTH_BYTES: usize = 4;
const TYPE_BYTES: usize = 2;

const HELLO: u16 = 1;
const REFUSED: u16 = 2;
const MODES: u16 = 3;
const OUTPUT: u16 = 4;
const INPUT: u16 = 5;
const SIZE: u16 = 6;
const RESIZE: u16 = 7;
const EXIT: u16 = 8;

/// What a peer is to the session host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    SessionHost,
    DesktopViewer,
    Server,
    Listing,
    Resize,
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

/// How a `Resize` message asks the session size to change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SizeChange {
    Narrower,
    Phone,
    Restore,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Hello(Hello),
    Refused {
        reason: String,
    },
    /// The mode ledger's replay for a joining viewer.
    Modes(Vec<u8>),
    /// The program's output.
    Output(Vec<u8>),
    /// Input for the program.
    Input(Vec<u8>),
    Size(Size),
    Resize(SizeChange),
    /// The launcher's exit code.
    Exit {
        exit_code: u8,
    },
}

#[derive(Serialize, Deserialize)]
struct RefusedBody {
    reason: String,
}

#[derive(Serialize, Deserialize)]
struct ResizeBody {
    change: SizeChange,
}

#[derive(Serialize, Deserialize)]
struct ExitBody {
    exit_code: u8,
}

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
    let malformed = |source| ProtocolError::Malformed {
        message_type,
        source,
    };
    Ok(Some(match message_type {
        HELLO => Message::Hello(serde_json::from_slice(&payload).map_err(malformed)?),
        REFUSED => Message::Refused {
            reason: serde_json::from_slice::<RefusedBody>(&payload)
                .map_err(malformed)?
                .reason,
        },
        MODES => Message::Modes(payload),
        OUTPUT => Message::Output(payload),
        INPUT => Message::Input(payload),
        SIZE => Message::Size(serde_json::from_slice(&payload).map_err(malformed)?),
        RESIZE => Message::Resize(
            serde_json::from_slice::<ResizeBody>(&payload)
                .map_err(malformed)?
                .change,
        ),
        EXIT => Message::Exit {
            exit_code: serde_json::from_slice::<ExitBody>(&payload)
                .map_err(malformed)?
                .exit_code,
        },
        _ => return Ok(None),
    }))
}

fn encode(message: &Message) -> Result<(u16, Vec<u8>), ProtocolError> {
    let json = |message_type, result: serde_json::Result<Vec<u8>>| {
        result
            .map(|payload| (message_type, payload))
            .map_err(|source| ProtocolError::Malformed {
                message_type,
                source,
            })
    };
    match message {
        Message::Hello(hello) => json(HELLO, serde_json::to_vec(hello)),
        Message::Refused { reason } => json(
            REFUSED,
            serde_json::to_vec(&RefusedBody {
                reason: reason.clone(),
            }),
        ),
        Message::Modes(bytes) => Ok((MODES, bytes.clone())),
        Message::Output(bytes) => Ok((OUTPUT, bytes.clone())),
        Message::Input(bytes) => Ok((INPUT, bytes.clone())),
        Message::Size(size) => json(SIZE, serde_json::to_vec(size)),
        Message::Resize(change) => {
            json(RESIZE, serde_json::to_vec(&ResizeBody { change: *change }))
        }
        Message::Exit { exit_code } => json(
            EXIT,
            serde_json::to_vec(&ExitBody {
                exit_code: *exit_code,
            }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::duplex;

    use super::*;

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

    #[tokio::test]
    async fn every_message_round_trips() {
        let messages = [
            Message::Hello(Hello::new(Role::DesktopViewer)),
            Message::Refused {
                reason: "another viewer is attached".to_owned(),
            },
            Message::Modes(b"\x1b[?1049h".to_vec()),
            Message::Output(vec![0, 1, 2, 255]),
            Message::Input(b"ls\r".to_vec()),
            Message::Size(Size {
                cols: 120,
                rows: 40,
            }),
            Message::Resize(SizeChange::Narrower),
            Message::Resize(SizeChange::Phone),
            Message::Resize(SizeChange::Restore),
            Message::Exit { exit_code: 0 },
            Message::Exit { exit_code: 255 },
            Message::Output(Vec::new()),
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
    async fn a_hello_is_written_as_json_with_kebab_case_roles() {
        let mut written = Vec::new();

        write_message(
            &mut written,
            &Message::Hello(Hello::new(Role::DesktopViewer)),
        )
        .await
        .unwrap();

        assert_eq!(
            written,
            frame(1, br#"{"versions":[0],"role":"desktop-viewer"}"#)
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
    async fn unknown_json_fields_are_ignored() {
        let mut bytes = frame(6, br#"{"cols":80,"rows":24,"pixels":[1,2]}"#);
        bytes.extend(frame(8, br#"{"exit_code":7,"signal":null}"#));
        bytes.extend(frame(7, br#"{"change":"restore","animated":true}"#));
        bytes.extend(frame(2, br#"{"reason":"busy","retry_after":3}"#));

        let messages = read_all(&bytes).await.unwrap();

        assert_eq!(
            messages,
            [
                Message::Size(Size { cols: 80, rows: 24 }),
                Message::Exit { exit_code: 7 },
                Message::Resize(SizeChange::Restore),
                Message::Refused {
                    reason: "busy".to_owned()
                },
            ]
        );
    }

    #[tokio::test]
    async fn an_unknown_role_and_extra_hello_fields_are_tolerated() {
        let bytes = frame(
            1,
            br#"{"versions":[0,1],"role":"telepath","features":["x"]}"#,
        );

        let messages = read_all(&bytes).await.unwrap();

        assert_eq!(
            messages,
            [Message::Hello(Hello {
                versions: vec![0, 1],
                role: Role::Unknown
            })]
        );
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

        write_message(&mut written, &Message::Output(payload.clone()))
            .await
            .unwrap();
        let messages = read_all(&written).await.unwrap();

        assert_eq!(messages, [Message::Output(payload)]);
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
        assert_eq!(negotiate(&[0, 1, 2], &[1, 2, 3]), Some(2));
        assert_eq!(negotiate(&[0], &[0]), Some(0));
        assert_eq!(negotiate(&[2, 0], &[0, 2]), Some(2));
    }

    #[test]
    fn no_version_is_negotiated_without_a_common_one() {
        assert_eq!(negotiate(&[0], &[1]), None);
        assert_eq!(negotiate(&[0], &[]), None);
        assert_eq!(negotiate(&[], &[0]), None);
    }

    #[tokio::test]
    async fn open_and_accept_agree_on_version_0() {
        let (mut connecting, mut accepting) = duplex(1024);
        let viewer = Hello::new(Role::DesktopViewer);
        let host = Hello::new(Role::SessionHost);

        let (opened, accepted) = tokio::join!(
            open(&mut connecting, &viewer),
            accept(&mut accepting, &host)
        );

        let (opened, accepted) = (opened.unwrap(), accepted.unwrap());
        assert_eq!(opened.version, 0);
        assert_eq!(opened.peer, host);
        assert_eq!(accepted.version, 0);
        assert_eq!(accepted.peer, viewer);
    }

    #[tokio::test]
    async fn accept_answers_a_peer_with_no_common_version_and_both_sides_fail() {
        let (mut connecting, mut accepting) = duplex(1024);
        let viewer = Hello {
            versions: vec![1],
            role: Role::DesktopViewer,
        };
        let host = Hello::new(Role::SessionHost);

        let (opened, accepted) = tokio::join!(
            open(&mut connecting, &viewer),
            accept(&mut accepting, &host)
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
