//! A stand-in for the board server, for the tests of the client.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use board_core::config::Endpoint;

use crate::checkout::Checkout;
use crate::context::Context;
use crate::service::{ServerControl, Systemctl};

pub const HEALTH: &str = r#"{"service": "session-board"}"#;

pub enum Answer {
    Reply(u16, &'static str),
    /// Takes the request and never answers.
    Silence,
    /// Closes the connection without answering.
    Hangup,
}

pub struct SeenRequest {
    pub method: String,
    pub path: String,
    pub host: Option<String>,
    pub content_type: Option<String>,
    pub authorization: Option<String>,
    pub body: String,
}

/// A board server that answers `/health` and gives `answer` to every other path.
pub struct FakeServer {
    pub port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Vec<SeenRequest>>>,
}

impl FakeServer {
    pub fn start(health: &'static str, answer: Answer) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        Self::accepting(port, health, answer, move || {
            let (stream, _) = listener.accept()?;
            stream.set_nonblocking(false)?;
            Ok(stream)
        })
    }

    /// A server that listens on the socket at `path` only and says it is the one on `port`.
    pub fn on_socket(path: &Path, port: u16, answer: Answer) -> Self {
        let listener = UnixListener::bind(path).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self::accepting(port, HEALTH, answer, move || {
            let (stream, _) = listener.accept()?;
            stream.set_nonblocking(false)?;
            Ok(stream)
        })
    }

    fn accepting<S: Read + Write + Send + 'static>(
        port: u16,
        health: &'static str,
        answer: Answer,
        accept: impl Fn() -> io::Result<S> + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            let answer = Arc::new(answer);
            let mut seen = Vec::new();
            let (sender, receiver) = mpsc::channel();
            let mut handlers = Vec::new();
            while !flag.load(Ordering::Relaxed) {
                match accept() {
                    Ok(stream) => {
                        let answer = Arc::clone(&answer);
                        let sender = sender.clone();
                        handlers.push(thread::spawn(move || {
                            serve(stream, health, &answer, &sender);
                        }));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(5)),
                }
            }
            drop(sender);
            drop(handlers);
            seen.extend(receiver.try_iter());
            seen
        });
        Self {
            port,
            stop,
            thread: Some(thread),
        }
    }

    pub fn context(&self) -> Context {
        Context {
            checkout: Checkout::of_binary(Path::new("/nonexistent/.bin/agent-board")),
            endpoint: Endpoint {
                state_dir: "/nonexistent/state".into(),
                port: self.port,
            },
            control: ServerControl::Manual,
            systemctl: Systemctl::new("/nonexistent/systemctl"),
            authorization: None,
            control_sockets: None,
        }
    }

    pub fn requests(mut self) -> Vec<SeenRequest> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap()
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn serve(
    stream: impl Read + Write,
    health: &str,
    answer: &Answer,
    seen: &mpsc::Sender<SeenRequest>,
) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut words = line.split_whitespace();
    let method = words.next().unwrap().to_owned();
    let path = words.next().unwrap().to_owned();
    let mut length = 0;
    let mut host = None;
    let mut content_type = None;
    let mut authorization = None;
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        match name.to_ascii_lowercase().as_str() {
            "host" => host = Some(value.trim().to_owned()),
            "content-length" => length = value.trim().parse().unwrap(),
            "content-type" => content_type = Some(value.trim().to_owned()),
            "authorization" => authorization = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let (status, text) = if path == "/health" {
        (200, health)
    } else {
        seen.send(SeenRequest {
            method,
            path,
            host,
            content_type,
            authorization,
            body: String::from_utf8(body).unwrap(),
        })
        .unwrap();
        match answer {
            Answer::Reply(status, text) => (*status, *text),
            Answer::Silence => {
                thread::sleep(Duration::from_secs(5));
                return;
            }
            Answer::Hangup => return,
        }
    };
    write!(
        reader.get_mut(),
        "HTTP/1.1 {status} Reason\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
    .unwrap();
}

pub fn unused_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
