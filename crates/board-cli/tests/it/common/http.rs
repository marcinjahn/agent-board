//! The board server over HTTP, as the page and the userscript talk to it.

use std::io::{ErrorKind, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::http::Request;
use ureq::{Agent, Error};

use super::Board;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Longer than the server's longest wait of its own, which is 15 seconds for a window.
const SLOW_REQUEST_TIMEOUT: Duration = Duration::from_secs(40);

/// Why a request got no answer.
#[derive(Debug)]
pub enum Unanswered {
    /// Nothing listens on the port.
    Refused,
    /// The server took the request and closed the connection, or the answer never came whole.
    Dropped,
}

/// An agent for which an error status is an answer like any other.
pub fn agent() -> Agent {
    Agent::new_with_config(
        Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build(),
    )
}

impl Board {
    /// The server's answer to a request with a JSON body, whatever its status; `None` if it
    /// dropped the request. A server that is gone is a bug of the test, and fails it.
    pub fn http(&self, method: &str, path: &str, body: Option<&Value>) -> Option<(u16, Value)> {
        let text = body.map_or_default(Value::to_string);
        self.http_raw(method, path, &[("Content-Type", "application/json")], &text)
    }

    /// Like [`Board::http`], with exactly the headers given and the body as it is.
    pub fn http_raw(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Option<(u16, Value)> {
        match self.request(method, path, headers, body) {
            Ok((status, text)) => {
                let reply = if text.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_str(&text)
                        .unwrap_or_else(|error| panic!("a JSON answer ({error}): {text}"))
                };
                Some((status, reply))
            }
            Err(Unanswered::Dropped) => None,
            Err(Unanswered::Refused) => panic!("the board server is gone: {method} {path}"),
        }
    }

    /// A request to the board's API that must be answered with status 200.
    pub fn api(&self, method: &str, path: &str, body: Option<&Value>) -> Value {
        let empty = json!({});
        let body = body.or_else(|| (method != "GET").then_some(&empty));
        let (status, reply) = self
            .http(method, &format!("/api/{path}"), body)
            .unwrap_or_else(|| panic!("the server dropped {method} {path}"));
        assert_eq!(status, 200, "{method} {path}: {reply}");
        reply
    }

    /// A POST to the board's API over the owner's channel that must be answered with status 200.
    pub fn post_over_the_owners_channel(&self, path: &str, body: &Value) -> Value {
        let (status, reply) = self.send_over_the_owners_channel(path, body);
        assert_eq!(status, 200, "POST {path}: {reply}");
        reply
    }

    /// As [`Board::post_over_the_owners_channel`], for a request that may be refused or fail: the
    /// status with the answer.
    pub fn send_over_the_owners_channel(&self, path: &str, body: &Value) -> (u16, Value) {
        self.ask_over_the_owners_channel(path, body, REQUEST_TIMEOUT)
            .answer()
    }

    /// Like [`Board::send_over_the_owners_channel`], for a request that may wait for one of the
    /// server's own timeouts before it is answered. It returns once the request is sent.
    pub fn send_slowly_over_the_owners_channel(&self, path: &str, body: &Value) -> Asked {
        self.ask_over_the_owners_channel(path, body, SLOW_REQUEST_TIMEOUT)
    }

    fn ask_over_the_owners_channel(&self, path: &str, body: &Value, limit: Duration) -> Asked {
        let body = body.to_string();
        let mut stream = UnixStream::connect(self.owners_channel()).expect("the owner's channel");
        stream
            .set_read_timeout(Some(limit))
            .expect("a read timeout");
        write!(
            stream,
            "POST /api/{path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .expect("the request is sent");
        Asked { stream }
    }

    /// What the user hands back of an item, as the page does.
    pub fn hand_back(&self, sid: &str, item_id: &str, input: &Value) -> Value {
        self.api(
            "POST",
            &format!("sessions/{sid}/items/{item_id}/user"),
            Some(input),
        )
    }

    pub fn request_deploy(&self, url: &str) -> Option<(u16, Value)> {
        self.http("POST", "/api/deploy-requests", Some(&json!({"url": url})))
    }

    /// The session as the page gets it, which unlike `sb show` tells the server nothing about
    /// what the session has read.
    pub fn page_session(&self, sid: &str) -> Value {
        self.on_page(sid)
            .unwrap_or_else(|| panic!("session {sid} is not on the page"))
    }

    pub fn page_item(&self, sid: &str, item_id: &str) -> Value {
        self.page_session(sid)["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["id"] == item_id)
            .unwrap_or_else(|| panic!("item {item_id} is not on the page of {sid}"))
            .clone()
    }

    /// The session as the page gets it, if it is there.
    fn on_page(&self, sid: &str) -> Option<Value> {
        self.api("GET", "board", None)["sessions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|session| session["id"] == sid)
            .cloned()
    }

    /// The status and the text of the answer, or why there is none.
    pub(super) fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Result<(u16, String), Unanswered> {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("http://127.0.0.1:{}{path}", self.port));
        for &(name, value) in headers {
            request = request.header(name, value);
        }
        let request = request.body(body.to_owned()).expect("a request");
        let mut response = self.agent.run(request).map_err(unanswered)?;
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|_| Unanswered::Dropped)?;
        Ok((response.status().as_u16(), text))
    }
}

/// A request that was sent and whose answer was not read yet.
pub struct Asked {
    stream: UnixStream,
}

impl Asked {
    /// Waits for the answer: the status with the reply.
    pub fn answer(mut self) -> (u16, Value) {
        let mut answer = String::new();
        self.stream.read_to_string(&mut answer).expect("the answer");
        let status = answer
            .split(' ')
            .nth(1)
            .and_then(|status| status.parse().ok())
            .expect("a status");
        let (_, reply) = answer.split_once("\r\n\r\n").expect("a body");
        (status, serde_json::from_str(reply).expect("a JSON answer"))
    }
}

fn unanswered(error: Error) -> Unanswered {
    match error {
        Error::Io(error) if error.kind() == ErrorKind::ConnectionRefused => Unanswered::Refused,
        _ => Unanswered::Dropped,
    }
}
