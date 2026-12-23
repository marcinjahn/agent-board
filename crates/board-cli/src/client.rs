//! Blocking HTTP client to the board server.
//!
//! Failures keep the vocabulary of the shell launcher: a transport failure is reported with the
//! exit status `curl` gave for it, and an error status with the error text the server sent.

use std::io;
use std::time::Duration;

use serde_json::{Map, Value};
use ureq::http::Request;
use ureq::{Agent, Error as TransportError, http};

use crate::availability::{self, NoServer};
use crate::context::Context;

const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the server may hold a request open, and then the time left to answer it.
pub const HELD_WAIT: Duration = Duration::from_secs(25);
const SERVICE: &str = "session-board";
/// The replies are read whole, as `curl` read them, so this only guards against a runaway server.
const BODY_LIMIT: u64 = 64 * 1024 * 1024;

const CURL_HTTP_ERROR: u8 = 22;
const CURL_COULDNT_CONNECT: u8 = 7;
const CURL_TIMED_OUT: u8 = 28;
const CURL_RECV_ERROR: u8 = 56;

/// A transport failure: no reply came, or it could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the board server did not answer (curl exit {curl_exit})")]
pub struct NoAnswer {
    curl_exit: u8,
}

impl NoAnswer {
    /// The exit status `curl` gave for the same failure.
    #[must_use]
    pub fn curl_exit(self) -> u8 {
        self.curl_exit
    }

    fn of(error: &TransportError) -> Self {
        let curl_exit = match error {
            TransportError::Timeout(_) => CURL_TIMED_OUT,
            TransportError::Io(error) => match error.kind() {
                io::ErrorKind::ConnectionRefused
                | io::ErrorKind::HostUnreachable
                | io::ErrorKind::NetworkUnreachable => CURL_COULDNT_CONNECT,
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => CURL_TIMED_OUT,
                _ => CURL_RECV_ERROR,
            },
            _ => CURL_RECV_ERROR,
        };
        Self { curl_exit }
    }
}

/// Why a request to the board server failed. The text is what the user is told.
#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    /// No server answers and none could be started from here.
    #[error(transparent)]
    NoServer(#[from] NoServer),
    /// The server answered with an error status.
    #[error("{message}")]
    Rejected { status: u16, message: String },
    #[error(transparent)]
    NoAnswer(#[from] NoAnswer),
}

impl RequestError {
    /// Whether the server has no route for the request, as one older than the command has not.
    /// Its 404 for something a route did not find, such as a session, says what that was.
    #[must_use]
    pub fn is_unknown_route(&self) -> bool {
        matches!(
            self,
            Self::Rejected { status: 404, message } if message.starts_with("nothing at ")
        )
    }

    fn rejected(status: u16, body: &str) -> Self {
        let message = error_text(body).unwrap_or_else(|| {
            NoAnswer {
                curl_exit: CURL_HTTP_ERROR,
            }
            .to_string()
        });
        Self::Rejected { status, message }
    }
}

/// Why a held request failed, and whether trying again may help.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct HeldFailure {
    message: String,
    transient: bool,
}

impl HeldFailure {
    /// Whether the failure may pass by itself: no answer, a server error, or an answer that is
    /// not a JSON object. Any other failure is final.
    #[must_use]
    pub fn transient(&self) -> bool {
        self.transient
    }
}

impl From<RequestError> for HeldFailure {
    fn from(error: RequestError) -> Self {
        let transient = !matches!(
            error,
            RequestError::Rejected {
                status: 400..=499,
                ..
            }
        );
        Self {
            message: error.to_string(),
            transient,
        }
    }
}

/// A reply with a status below 400.
struct Reply {
    status: u16,
    body: String,
}

/// The board server at the endpoint of a [`Context`]. Requests make sure it answers first, and
/// start it only where the context says that is done from here.
pub struct Client<'a> {
    ctx: &'a Context,
    agent: Agent,
}

impl<'a> Client<'a> {
    #[must_use]
    pub fn new(ctx: &'a Context) -> Self {
        Self {
            ctx,
            agent: agent(),
        }
    }

    /// Whether a board server answers its health check.
    #[must_use]
    pub fn server_running(&self) -> bool {
        probe(&self.agent, self.ctx.endpoint.port)
    }

    /// Makes sure the board server answers, starting its service when that is done from here.
    ///
    /// # Errors
    ///
    /// Returns [`NoServer`] when no server answers and none can be started, or the service does
    /// not answer in time.
    pub fn ensure_server(&self) -> Result<(), NoServer> {
        availability::ensure_server(self.ctx, self)
    }

    /// Sends `body`, a JSON text that is `{}` by default, to `/api/<path>` and returns the
    /// server's answer.
    ///
    /// # Errors
    ///
    /// Returns [`RequestError`] when no server answers and none can be started, it does not answer, or answers
    /// with an error status.
    pub fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<String, RequestError> {
        self.ensure_server()?;
        self.api_call(method, path, body.unwrap_or("{}"), REQUEST_TIMEOUT)
    }

    /// Posts `body` to `/api/<path>`, which the server may hold open for as long as the wait
    /// it was asked for, and returns the JSON object it answers with.
    ///
    /// # Errors
    ///
    /// Returns a [`HeldFailure`] when the request fails, or the answer is not a JSON object.
    pub fn held_request(&self, path: &str, body: &str) -> Result<Map<String, Value>, HeldFailure> {
        self.ensure_server().map_err(RequestError::from)?;
        let reply = self.api_call("POST", path, body, HELD_WAIT + REQUEST_TIMEOUT)?;
        serde_json::from_str(&reply).map_err(|_| HeldFailure {
            message: "the board server gave an answer that is not a JSON object".to_owned(),
            transient: true,
        })
    }

    /// Posts `body` to `/api/<path>` of a board server that runs already and returns its answer.
    /// Unlike [`Client::request`] it does not check the server's health first and never starts
    /// its service.
    ///
    /// # Errors
    ///
    /// Returns [`RequestError`] when no server answers in `timeout` or the answer is an error
    /// status.
    pub fn post_without_starting(
        &self,
        path: &str,
        body: &str,
        timeout: Duration,
    ) -> Result<String, RequestError> {
        self.api_call("POST", path, body, timeout)
    }

    /// Asks a running board server to stop.
    ///
    /// # Errors
    ///
    /// Returns [`NoAnswer`] when the request does not succeed.
    pub fn shutdown(&self) -> Result<(), NoAnswer> {
        self.exchange("POST", "/api/shutdown", "{}", Duration::from_secs(5))
            .and_then(Reply::succeeded)
            .map(drop)
    }

    fn api_call(
        &self,
        method: &str,
        path: &str,
        body: &str,
        timeout: Duration,
    ) -> Result<String, RequestError> {
        let reply = self.exchange(method, &format!("/api/{path}"), body, timeout)?;
        if reply.status >= 400 {
            return Err(RequestError::rejected(reply.status, &reply.body));
        }
        Ok(reply.body)
    }

    /// One exchange with the server, whatever the status of its reply.
    fn exchange(
        &self,
        method: &str,
        path: &str,
        body: &str,
        timeout: Duration,
    ) -> Result<Reply, NoAnswer> {
        let request = Request::builder()
            .method(method)
            .uri(format!("http://127.0.0.1:{}{path}", self.ctx.endpoint.port))
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(body.to_owned())
            .map_err(|_| NoAnswer {
                curl_exit: CURL_RECV_ERROR,
            })?;
        let request = self
            .agent
            .configure_request(request)
            .timeout_global(Some(timeout))
            .build();
        read(self.agent.run(request)).map_err(|error| NoAnswer::of(&error))
    }
}

impl Reply {
    /// Turns a reply with an error status into the failure `curl --fail` made of it.
    fn succeeded(self) -> Result<Self, NoAnswer> {
        if self.status >= 400 {
            return Err(NoAnswer {
                curl_exit: CURL_HTTP_ERROR,
            });
        }
        Ok(self)
    }
}

/// Whether a board server answers on `port`. Anything else there, or nothing, is no board server.
#[must_use]
pub fn is_board_server(port: u16) -> bool {
    probe(&agent(), port)
}

fn probe(agent: &Agent, port: u16) -> bool {
    let request = agent
        .get(format!("http://127.0.0.1:{port}/health"))
        .config()
        .timeout_global(Some(HEALTH_TIMEOUT))
        .build();
    read(request.call()).is_ok_and(|reply| {
        reply.status < 400
            && serde_json::from_str::<Value>(&reply.body)
                .is_ok_and(|health| health.get("service").and_then(Value::as_str) == Some(SERVICE))
    })
}

/// An agent that hands back error statuses and redirects as they are, as `curl` did, so that the
/// body of an error reply can be read.
fn agent() -> Agent {
    Agent::new_with_config(
        Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .build(),
    )
}

fn read(
    response: Result<http::Response<ureq::Body>, TransportError>,
) -> Result<Reply, TransportError> {
    let mut response = response?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_string()?;
    Ok(Reply { status, body })
}

/// The `error` member of a reply, as `jq -r '.error? // empty'` prints it: a string as it is,
/// null, false and a missing member as nothing, anything else as JSON. An empty text is nothing,
/// too.
fn error_text(body: &str) -> Option<String> {
    let error = match serde_json::from_str::<Value>(body).ok()?.get("error")? {
        Value::Null | Value::Bool(false) => return None,
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    (!error.is_empty()).then_some(error)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, JoinHandle};

    use board_core::config::Endpoint;

    use super::*;
    use crate::checkout::Checkout;
    use crate::service::{ServerControl, Systemctl};

    const HEALTH: &str = r#"{"service": "session-board"}"#;

    enum Answer {
        Reply(u16, &'static str),
        /// Takes the request and never answers.
        Silence,
        /// Closes the connection without answering.
        Hangup,
    }

    struct SeenRequest {
        method: String,
        path: String,
        content_type: Option<String>,
        body: String,
    }

    /// A board server that answers `/health` and gives `answer` to every other path.
    struct FakeServer {
        port: u16,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<Vec<SeenRequest>>>,
    }

    impl FakeServer {
        fn start(health: &'static str, answer: Answer) -> Self {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let thread = thread::spawn(move || {
                let answer = Arc::new(answer);
                let mut seen = Vec::new();
                let (sender, receiver) = std::sync::mpsc::channel();
                let mut handlers = Vec::new();
                while !flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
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

        fn context(&self) -> Context {
            Context {
                checkout: Checkout::of_binary(Path::new("/nonexistent/.bin/session-board")),
                endpoint: Endpoint {
                    state_dir: "/nonexistent/state".into(),
                    port: self.port,
                },
                control: ServerControl::Manual,
                systemctl: Systemctl::new("/nonexistent/systemctl"),
            }
        }

        fn requests(mut self) -> Vec<SeenRequest> {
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
        mut stream: TcpStream,
        health: &str,
        answer: &Answer,
        seen: &std::sync::mpsc::Sender<SeenRequest>,
    ) {
        stream.set_nonblocking(false).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut words = line.split_whitespace();
        let method = words.next().unwrap().to_owned();
        let path = words.next().unwrap().to_owned();
        let mut length = 0;
        let mut content_type = None;
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            let Some((name, value)) = line.trim_end().split_once(':') else {
                break;
            };
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap(),
                "content-type" => content_type = Some(value.trim().to_owned()),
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
                content_type,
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
            stream,
            "HTTP/1.1 {status} Reason\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        )
        .unwrap();
    }

    fn unused_port() -> u16 {
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn api_error(answer: Answer) -> RequestError {
        let server = FakeServer::start(HEALTH, answer);
        let ctx = server.context();
        Client::new(&ctx).request("GET", "stats", None).unwrap_err()
    }

    #[test]
    fn a_reply_is_returned_whole() {
        let server = FakeServer::start(HEALTH, Answer::Reply(200, r#"{"ok": true}"#));
        let ctx = server.context();

        let reply = Client::new(&ctx).request("PATCH", "sessions/a", Some(r#"{"x": 1}"#));

        assert_eq!(reply.unwrap(), r#"{"ok": true}"#);
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "PATCH");
        assert_eq!(requests[0].path, "/api/sessions/a");
        assert_eq!(
            requests[0].content_type.as_deref(),
            Some("application/json")
        );
        assert_eq!(requests[0].body, r#"{"x": 1}"#);
    }

    #[test]
    fn a_post_without_starting_sends_the_body_and_returns_the_reply() {
        let server = FakeServer::start(HEALTH, Answer::Reply(200, r#"{"ok": true}"#));
        let ctx = server.context();

        let reply = Client::new(&ctx).post_without_starting(
            "sessions/a/registration",
            r#"{"x": 1}"#,
            REQUEST_TIMEOUT,
        );

        assert_eq!(reply.unwrap(), r#"{"ok": true}"#);
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "POST");
        assert_eq!(requests[0].path, "/api/sessions/a/registration");
        assert_eq!(requests[0].body, r#"{"x": 1}"#);
    }

    #[test]
    fn a_post_without_starting_fails_on_an_error_status_and_without_a_server() {
        let server = FakeServer::start(HEALTH, Answer::Reply(404, r#"{"error": "nothing"}"#));
        let ctx = server.context();
        let rejected = Client::new(&ctx).post_without_starting("x", "{}", REQUEST_TIMEOUT);
        assert!(matches!(
            rejected,
            Err(RequestError::Rejected { status: 404, .. })
        ));

        let mut ctx = ctx;
        ctx.endpoint.port = unused_port();
        let unreachable = Client::new(&ctx).post_without_starting("x", "{}", REQUEST_TIMEOUT);
        assert!(matches!(unreachable, Err(RequestError::NoAnswer(_))));
    }

    #[test]
    fn a_request_without_a_body_sends_an_empty_object_even_for_get() {
        let server = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
        let ctx = server.context();

        Client::new(&ctx).request("GET", "stats", None).unwrap();

        let requests = server.requests();
        assert_eq!(
            (requests[0].method.as_str(), requests[0].body.as_str()),
            ("GET", "{}")
        );
    }

    #[test]
    fn the_error_the_server_gave_is_the_text_of_the_failure() {
        let error = api_error(Answer::Reply(404, r#"{"error": "no such session"}"#));

        assert!(matches!(error, RequestError::Rejected { status: 404, .. }));
        assert_eq!(error.to_string(), "no such session");
    }

    #[test]
    fn the_error_member_is_rendered_as_jq_prints_it() {
        for (body, text) in [
            (r#"{"error": "a \"b\""}"#, r#"a "b""#),
            (r#"{"error": 7}"#, "7"),
            (r#"{"error": true}"#, "true"),
            (
                r#"{"error": {"b": 1, "a": [null]}}"#,
                r#"{"b":1,"a":[null]}"#,
            ),
            (
                r#"{"error": null}"#,
                "the board server did not answer (curl exit 22)",
            ),
            (
                r#"{"error": false}"#,
                "the board server did not answer (curl exit 22)",
            ),
            (
                r#"{"error": ""}"#,
                "the board server did not answer (curl exit 22)",
            ),
            (
                r#"{"message": "x"}"#,
                "the board server did not answer (curl exit 22)",
            ),
            (
                r#"["error"]"#,
                "the board server did not answer (curl exit 22)",
            ),
            ("<html>", "the board server did not answer (curl exit 22)"),
            ("", "the board server did not answer (curl exit 22)"),
        ] {
            assert_eq!(
                api_error(Answer::Reply(500, body)).to_string(),
                text,
                "{body}"
            );
        }
    }

    #[test]
    fn curl_exit_codes_follow_the_kind_of_failure() {
        let hangup = api_error(Answer::Hangup);
        assert!(matches!(hangup, RequestError::NoAnswer(error) if error.curl_exit() == 56));

        let server = FakeServer::start(HEALTH, Answer::Silence);
        let ctx = server.context();
        let silent = Client::new(&ctx)
            .exchange("POST", "/api/x", "{}", Duration::from_millis(200))
            .err();
        assert_eq!(silent.map(NoAnswer::curl_exit), Some(28));

        let ctx = Context {
            endpoint: Endpoint {
                port: unused_port(),
                ..server.context().endpoint
            },
            ..server.context()
        };
        let refused = Client::new(&ctx)
            .exchange("POST", "/api/x", "{}", REQUEST_TIMEOUT)
            .err();
        assert_eq!(refused.map(NoAnswer::curl_exit), Some(7));
    }

    #[test]
    fn a_shutdown_that_is_refused_fails_as_curl_does() {
        let server = FakeServer::start(HEALTH, Answer::Reply(500, "{}"));
        let ctx = server.context();

        let failure = Client::new(&ctx).shutdown().unwrap_err();

        assert_eq!(failure.curl_exit(), 22);
        assert_eq!(
            failure.to_string(),
            "the board server did not answer (curl exit 22)"
        );
    }

    #[test]
    fn only_a_board_server_counts_as_running() {
        for (health, running) in [
            (HEALTH, true),
            (r#"{"service": "session-board", "more": 1}"#, true),
            (r#"{"service": "other"}"#, false),
            (r#"{"service": 1}"#, false),
            (r#"["session-board"]"#, false),
            ("session-board", false),
            ("", false),
        ] {
            let server = FakeServer::start(health, Answer::Reply(200, "{}"));
            assert_eq!(is_board_server(server.port), running, "{health}");
        }
        assert!(!is_board_server(unused_port()));
    }

    fn held(answer: Answer) -> Result<Map<String, Value>, HeldFailure> {
        let server = FakeServer::start(HEALTH, answer);
        let ctx = server.context();
        Client::new(&ctx).held_request("sessions/a/watch", "{}")
    }

    #[test]
    fn a_held_request_returns_the_object_it_is_answered_with() {
        let reply = held(Answer::Reply(200, r#"{"event": "item"}"#)).unwrap();

        assert_eq!(reply["event"], "item");
    }

    #[test]
    fn a_held_request_fails_for_good_on_a_client_error() {
        let failure = held(Answer::Reply(409, r#"{"error": "taken"}"#)).unwrap_err();

        assert_eq!(failure.to_string(), "taken");
        assert!(!failure.transient());
    }

    #[test]
    fn a_missing_server_is_a_transient_failure() {
        let error = RequestError::from(NoServer::Manual { port: 7433 });
        let text = error.to_string();

        let failure = HeldFailure::from(error);

        assert_eq!(failure.to_string(), text);
        assert!(failure.transient());
    }

    #[test]
    fn a_held_request_may_pass_after_a_server_error_or_no_answer() {
        for answer in [
            Answer::Reply(500, r#"{"error": "busy"}"#),
            Answer::Reply(503, ""),
            Answer::Hangup,
        ] {
            assert!(held(answer).unwrap_err().transient());
        }
    }

    #[test]
    fn an_answer_that_is_no_object_is_a_transient_failure() {
        for body in ["[]", "7", "text", ""] {
            let failure = held(Answer::Reply(200, body)).unwrap_err();

            assert_eq!(
                failure.to_string(),
                "the board server gave an answer that is not a JSON object"
            );
            assert!(failure.transient());
        }
    }
}
