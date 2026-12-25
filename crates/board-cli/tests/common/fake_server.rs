use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};

/// A server on a board's port that answers the health check as a board server does, every other
/// request with the next of the replies it was given, and keeps what was asked.
pub struct FakeServer {
    requests: Arc<Mutex<Vec<(String, String)>>>,
}

impl FakeServer {
    pub fn start(port: u16, replies: Vec<(u16, Value)>) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("the port is free");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        thread::spawn(move || {
            let mut replies = replies.into_iter();
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.expect("a connection"));
                let mut request_line = String::new();
                reader.read_line(&mut request_line).expect("the request");
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).expect("a header");
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        length = value.trim().parse().expect("a length");
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("the body");
                let path = request_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                let (status, reply) = if path == "/health" {
                    (200, json!({"service": "session-board"}))
                } else {
                    seen.lock()
                        .expect("the requests")
                        .push((path, String::from_utf8(body).expect("UTF-8")));
                    replies
                        .next()
                        .unwrap_or_else(|| (500, json!({"error": "not expected"})))
                };
                let reply = reply.to_string();
                let _ = write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });
        Self { requests }
    }

    /// The paths and bodies of the requests other than health checks.
    pub fn requests(&self) -> Vec<(String, Value)> {
        self.requests
            .lock()
            .expect("the requests")
            .iter()
            .map(|(path, body)| (path.clone(), serde_json::from_str(body).expect("JSON")))
            .collect()
    }
}
