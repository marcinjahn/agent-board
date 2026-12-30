//! The page of a Control view as a test client: a blocking WebSocket client of a board server's
//! terminal endpoint, which keeps every frame it has read so that a test can look at what the page
//! was shown, in order.
//!
//! The client reads the socket only while a test waits for something, so frames it was not asked
//! for stay in the connection's buffers until then. A view told to discard is the exception.

use std::fmt;
use std::io::{self, ErrorKind, Read as _};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest;
use tungstenite::error::ProtocolError;
use tungstenite::http::HeaderValue;
use tungstenite::http::header::{HOST, ORIGIN};
use tungstenite::protocol::Role;
use tungstenite::{Error, HandshakeError, Message, WebSocket};

use super::{PATIENCE, contains};

/// How much of a long byte string a failure message shows: its end.
const SHOWN_BYTES: usize = 256;
/// How often a view that discards shows the server that its page lives.
const SIGN_OF_LIFE_EVERY: Duration = Duration::from_secs(2);

/// One frame the server sent to the page.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewFrame {
    /// Terminal bytes, a snapshot and live output alike.
    Bytes(Vec<u8>),
    /// A text frame, a JSON object with a `type`.
    Json(Value),
}

impl ViewFrame {
    /// The `type` of a text frame.
    pub fn frame_type(&self) -> Option<&str> {
        match self {
            Self::Json(value) => value["type"].as_str(),
            Self::Bytes(_) => None,
        }
    }

    /// Whether this is a text frame of the type `frame_type`.
    pub fn is(&self, frame_type: &str) -> bool {
        self.frame_type() == Some(frame_type)
    }

    /// Whether this is the `size` frame for `cols` by `rows`.
    pub fn is_size(&self, cols: u16, rows: u16) -> bool {
        matches!(self, Self::Json(value) if *value == json!({"type": "size", "cols": cols, "rows": rows}))
    }

    /// Whether this is a `sizeFact` that names `owner` as the size's owner and the size `cols` by
    /// `rows`.
    pub fn is_size_fact(&self, owner: &str, cols: u16, rows: u16) -> bool {
        self.is("sizeFact")
            && matches!(self, Self::Json(value) if value["owner"] == owner && value["cols"] == cols && value["rows"] == rows)
    }

    /// Whether this is the `responder` frame that says `responder`.
    pub fn is_responder(&self, responder: bool) -> bool {
        matches!(self, Self::Json(value) if *value == json!({"type": "responder", "responder": responder}))
    }
}

impl fmt::Display for ViewFrame {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(value) => write!(formatter, "{value}"),
            Self::Bytes(bytes) => write!(formatter, "{} bytes", bytes.len()),
        }
    }
}

/// The reply that refused the WebSocket handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub status: u16,
    pub body: String,
}

impl Refused {
    /// The reply's body as JSON.
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|error| panic!("the reply {:?} is not JSON: {error}", self.body))
    }
}

/// A connected page: one WebSocket to the terminal of one session.
pub struct ControlView {
    socket: WebSocket<TcpStream>,
    /// Every frame read so far.
    frames: Vec<ViewFrame>,
    /// How many of `frames` the test has taken.
    taken: usize,
    /// The bytes of every binary frame read so far.
    bytes: Vec<u8>,
    close_code: Option<u16>,
    closed: bool,
    reading: bool,
    /// Held while a frame is written, so that the frames of two threads do not mix.
    writing: Arc<Mutex<()>>,
    discarding: Option<Discarding>,
}

/// The connection of a view that discards. Dropping it ends the connection, and with it the
/// threads that read it and show the page's life.
struct Discarding(TcpStream);

impl Drop for Discarding {
    fn drop(&mut self) {
        // It fails only for a connection that has already ended.
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

/// What reading one more frame came to.
enum Read {
    Frame,
    Nothing,
    Closed,
}

impl ControlView {
    /// Opens the terminal of session `sid` on the board server at `port`, as a page served by that
    /// server does: connecting to loopback, with the server's own address as `Host` and `Origin`.
    /// Panics when the server refuses.
    pub fn connect(port: u16, sid: &str) -> Self {
        let host = format!("127.0.0.1:{port}");
        Self::connect_as(port, sid, &host, Some(&format!("http://{host}")))
    }

    /// Like [`connect`](Self::connect), with chosen `Host` and `Origin` headers; no `Origin`
    /// header when `origin` is `None`.
    pub fn connect_as(port: u16, sid: &str, host: &str, origin: Option<&str>) -> Self {
        Self::try_connect(port, sid, host, origin)
            .unwrap_or_else(|refused| panic!("the terminal of {sid} is refused: {refused:?}"))
    }

    /// Tries to open the terminal, and gives the reply when the server refuses.
    pub fn try_connect(
        port: u16,
        sid: &str,
        host: &str,
        origin: Option<&str>,
    ) -> Result<Self, Refused> {
        Self::try_connect_at(port, &format!("/api/sessions/{sid}/terminal"), host, origin)
    }

    /// Tries to open the terminal at `path` as [`connect`](Self::connect) opens a session's.
    pub fn try_connect_path(port: u16, path: &str) -> Result<Self, Refused> {
        let host = format!("127.0.0.1:{port}");
        Self::try_connect_at(port, path, &host, Some(&format!("http://{host}")))
    }

    /// Like [`try_connect_path`](Self::try_connect_path), with chosen `Host` and `Origin` headers
    /// as [`connect_as`](Self::connect_as) takes them.
    pub fn try_connect_at(
        port: u16,
        path: &str,
        host: &str,
        origin: Option<&str>,
    ) -> Result<Self, Refused> {
        let mut request = format!("ws://127.0.0.1:{port}{path}")
            .into_client_request()
            .expect("a WebSocket request");
        let headers = request.headers_mut();
        headers.insert(HOST, header_value(host));
        if let Some(origin) = origin {
            headers.insert(ORIGIN, header_value(origin));
        }
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("the board answers");
        stream
            .set_read_timeout(Some(PATIENCE))
            .expect("a read timeout");
        stream
            .set_write_timeout(Some(PATIENCE))
            .expect("a write timeout");
        match tungstenite::client(request, stream) {
            Ok((socket, _)) => Ok(Self {
                socket,
                frames: Vec::new(),
                taken: 0,
                bytes: Vec::new(),
                close_code: None,
                closed: false,
                reading: true,
                writing: Arc::default(),
                discarding: None,
            }),
            Err(HandshakeError::Failure(Error::Http(reply))) => Err(Refused {
                status: reply.status().as_u16(),
                body: String::from_utf8_lossy(reply.body().as_deref().unwrap_or_default())
                    .into_owned(),
            }),
            Err(error) => panic!("the handshake failed: {error}"),
        }
    }

    /// Waits until the board has joined the session for this view: it drops what is typed before
    /// that.
    pub fn joined(mut self) -> Self {
        self.wait_for(|frame| frame.is("responder"));
        self
    }

    /// Every frame read so far, in the order they came.
    pub fn frames(&self) -> &[ViewFrame] {
        &self.frames
    }

    /// The bytes of every binary frame read so far, in order.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The next frame after the ones already taken, or `None` when none arrives within `timeout`
    /// or the server has closed the WebSocket.
    pub fn next(&mut self, timeout: Duration) -> Option<ViewFrame> {
        if self.taken == self.frames.len() {
            self.read(timeout);
        }
        let frame = self.frames.get(self.taken)?.clone();
        self.taken += 1;
        Some(frame)
    }

    /// The first frame after the ones already taken that `predicate` accepts; the frames it does
    /// not accept are passed over.
    pub fn wait_for(&mut self, mut predicate: impl FnMut(&ViewFrame) -> bool) -> ViewFrame {
        let deadline = Instant::now() + PATIENCE;
        let mut passed_over = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.next(left) {
                Some(frame) if predicate(&frame) => return frame,
                Some(frame) => passed_over.push(frame.to_string()),
                None if self.closed => {
                    panic!("the WebSocket closed with no wanted frame; got {passed_over:#?}")
                }
                None => panic!("no wanted frame within {PATIENCE:?}; got {passed_over:#?}"),
            }
        }
    }

    /// Reads until the bytes of the binary frames so far contain `needle`, and returns them.
    pub fn wait_for_bytes(&mut self, needle: &[u8]) -> Vec<u8> {
        self.wait_for_bytes_within(needle, PATIENCE)
    }

    /// Like [`wait_for_bytes`](Self::wait_for_bytes), for output that takes longer than
    /// [`PATIENCE`] to arrive.
    pub fn wait_for_bytes_within(&mut self, needle: &[u8], patience: Duration) -> Vec<u8> {
        let deadline = Instant::now() + patience;
        // Only what came since the last look is searched, which keeps a long stream cheap.
        let mut searched = 0_usize;
        loop {
            let from = searched.saturating_sub(needle.len().saturating_sub(1));
            if contains(&self.bytes[from..], needle) {
                return self.bytes.clone();
            }
            searched = self.bytes.len();
            let left = deadline.saturating_duration_since(Instant::now());
            let ended = match self.read(left) {
                Read::Frame => continue,
                Read::Nothing => "the page did not receive",
                Read::Closed => "the WebSocket closed before",
            };
            panic!(
                "{ended} \"{}\"; it received {}",
                needle.escape_ascii(),
                tail(&self.bytes)
            );
        }
    }

    /// Reads until the server has closed the WebSocket, and returns its close code.
    pub fn wait_for_close(&mut self) -> Option<u16> {
        let deadline = Instant::now() + PATIENCE;
        while !self.closed {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !matches!(self.read(left), Read::Nothing),
                "the server did not close the WebSocket"
            );
        }
        self.close_code
    }

    /// Sends input bytes, as the keys the page's user types.
    pub fn send_input(&mut self, bytes: &[u8]) {
        self.send(Message::Binary(bytes.to_vec().into()));
    }

    /// Sends a message for the session's program.
    pub fn send_message(&mut self, text: &str) {
        self.send_json(&json!({"type": "message", "text": text}));
    }

    /// Sends a message for the session's program, if the connection still takes it, as a page
    /// that has not noticed yet that the server closed it does; says whether it did.
    pub fn send_message_if_open(&mut self, text: &str) -> bool {
        let message = json!({"type": "message", "text": text}).to_string();
        self.write(Message::Text(message.into())).is_ok()
    }

    /// Asks for the session size to be `cols` by `rows`.
    pub fn send_fit(&mut self, cols: u16, rows: u16) {
        self.send_json(&json!({"type": "fit", "cols": cols, "rows": rows}));
    }

    /// Gives the size up.
    pub fn send_release(&mut self) {
        self.send_json(&json!({"type": "release"}));
    }

    /// Says what the page wants the size to be, `take`, `keep` or `release`, at the `cols` by
    /// `rows` its terminal fits, as request number `seq` of the page.
    pub fn send_want_size(&mut self, want: &str, seq: u64, cols: u16, rows: u16) {
        self.send_json(
            &json!({"type": "wantSize", "want": want, "seq": seq, "cols": cols, "rows": rows}),
        );
    }

    /// Asks for the prompt to be kept for this page.
    pub fn send_hold_prompt(&mut self) {
        self.send_json(&json!({"type": "holdPrompt"}));
    }

    /// Gives the prompt up.
    pub fn send_release_prompt(&mut self) {
        self.send_json(&json!({"type": "releasePrompt"}));
    }

    /// Sends an unsolicited Pong, which the server counts as a sign of life.
    pub fn send_pong(&mut self) {
        self.send(Message::Pong(Vec::new().into()));
    }

    /// Closes the WebSocket in an orderly way, as a page that is closed does, and waits for the
    /// server to answer. Dropping the client instead ends the connection abruptly.
    pub fn close(&mut self) {
        self.send_close();
        self.wait_for_close();
    }

    /// Sends the close frame of a page that is closed, and waits for nothing. A view that
    /// [discards](Self::discard_from_now_on) goes on taking what the server sends until the server
    /// has closed the connection.
    pub fn send_close(&mut self) {
        let _writing = lock(&self.writing);
        self.socket
            .close(None)
            .unwrap_or_else(|error| panic!("the page cannot close: {error}"));
    }

    /// Stops reading the socket, as a page that hangs does: what the server sends piles up in the
    /// connection. Frames read before are still there to take.
    pub fn stop_reading(&mut self) {
        self.reading = false;
    }

    pub fn resume_reading(&mut self) {
        self.reading = true;
    }

    /// Takes everything the server sends from now on off the connection and drops it, whatever the
    /// test does meanwhile, as a page does that keeps up with a program that never stops printing.
    /// The server goes on seeing a live page until the view is dropped. The view can only send
    /// from then on.
    pub fn discard_from_now_on(&mut self) {
        self.reading = false;
        let mut incoming = self.second_handle();
        let mut pongs = WebSocket::from_raw_socket(self.second_handle(), Role::Client, None);
        let writing = Arc::clone(&self.writing);
        self.discarding = Some(Discarding(self.second_handle()));
        // Nothing is sent over it: the reading thread drops its end when the connection has ended.
        let (open, ended) = mpsc::channel::<()>();
        thread::spawn(move || {
            let _open = open;
            let mut buffer = vec![0; 64 * 1024];
            loop {
                match incoming.read(&mut buffer) {
                    Ok(0) => return,
                    Ok(_) => {}
                    Err(error) if error.kind() == ErrorKind::Interrupted || is_timeout(&error) => {}
                    Err(_) => return,
                }
            }
        });
        // The frames the server pings with are dropped unread, so the Pongs are unsolicited ones.
        // A thread of their own: the reading must go on while another frame is being written.
        thread::spawn(move || {
            while ended.recv_timeout(SIGN_OF_LIFE_EVERY) == Err(RecvTimeoutError::Timeout) {
                let _writing = lock(&writing);
                if pongs.send(Message::Pong(Vec::new().into())).is_err() {
                    return;
                }
            }
        });
    }

    fn second_handle(&self) -> TcpStream {
        self.socket.get_ref().try_clone().expect("a second handle")
    }

    fn send_json(&mut self, value: &Value) {
        self.send(Message::Text(value.to_string().into()));
    }

    fn send(&mut self, message: Message) {
        self.write(message)
            .unwrap_or_else(|error| panic!("the page cannot send: {error}"));
    }

    fn write(&mut self, message: Message) -> Result<(), Error> {
        let _writing = lock(&self.writing);
        self.socket.send(message)
    }

    /// Reads frames for up to `timeout` until one is kept; control frames are handled by the
    /// WebSocket and are not kept.
    fn read(&mut self, timeout: Duration) -> Read {
        if !self.reading || self.closed {
            return if self.closed {
                Read::Closed
            } else {
                Read::Nothing
            };
        }
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1));
            self.socket
                .get_ref()
                .set_read_timeout(Some(left))
                .expect("a read timeout");
            match self.socket.read() {
                Ok(Message::Binary(bytes)) => {
                    self.bytes.extend_from_slice(&bytes);
                    self.frames.push(ViewFrame::Bytes(bytes.to_vec()));
                    return Read::Frame;
                }
                Ok(Message::Text(text)) => {
                    let frame = serde_json::from_str(text.as_str()).unwrap_or_else(|error| {
                        panic!("the text frame {text:?} is not JSON: {error}")
                    });
                    self.frames.push(ViewFrame::Json(frame));
                    return Read::Frame;
                }
                Ok(Message::Close(frame)) => {
                    self.close_code = frame.map(|frame| u16::from(frame.code));
                    self.closed = true;
                    return Read::Closed;
                }
                Ok(_) => {}
                Err(Error::Io(error)) if error.kind() == ErrorKind::Interrupted => {}
                Err(Error::Io(error)) if is_timeout(&error) => return Read::Nothing,
                // Answering a Ping of a server that has already gone fails to write.
                Err(Error::Io(error))
                    if matches!(
                        error.kind(),
                        ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
                    ) =>
                {
                    self.closed = true;
                    return Read::Closed;
                }
                Err(
                    Error::ConnectionClosed
                    | Error::AlreadyClosed
                    | Error::Protocol(ProtocolError::ResetWithoutClosingHandshake),
                ) => {
                    self.closed = true;
                    return Read::Closed;
                }
                Err(error) => panic!("the page cannot read: {error}"),
            }
        }
    }
}

fn lock(writing: &Mutex<()>) -> MutexGuard<'_, ()> {
    writing.lock().unwrap_or_else(PoisonError::into_inner)
}

fn header_value(text: &str) -> HeaderValue {
    HeaderValue::from_str(text).expect("a header value")
}

fn is_timeout(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

fn tail(bytes: &[u8]) -> String {
    let shown = &bytes[bytes.len().saturating_sub(SHOWN_BYTES)..];
    format!("{} bytes, ending \"{}\"", bytes.len(), shown.escape_ascii())
}
