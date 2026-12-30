//! Blocking HTTP client to the board server.
//!
//! Failures keep the vocabulary of the shell launcher: a transport failure is reported with the
//! exit status `curl` gave for it, and an error status with the error text the server sent.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use ureq::config::Config;
use ureq::http::header::{AUTHORIZATION, CONTENT_TYPE};
use ureq::http::{HeaderValue, Request};
use ureq::{Agent, Error as TransportError, http};

use crate::availability::{self, NoServer};
use crate::context::Context;

mod owners_channel;
#[cfg(test)]
mod test_support;

const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// What the health answer names the server. It keeps the name from before the board was renamed, so
/// that a binary from before the rename and one from after it recognise each other's server.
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
    /// Whether nothing took the connection.
    #[must_use]
    pub fn nothing_listened(&self) -> bool {
        self.curl_exit == CURL_COULDNT_CONNECT
    }

    /// Whether the time for the request ran out.
    #[must_use]
    pub fn timed_out(&self) -> bool {
        self.curl_exit == CURL_TIMED_OUT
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

/// A reply of the server.
struct Reply {
    status: u16,
    body: String,
}

/// The board server at the endpoint of a [`Context`]. Requests make sure it answers first, and
/// start it only where the context says that is done from here.
pub struct Client<'a> {
    ctx: &'a Context,
    agent: Agent,
    /// The `Authorization` of every request, if it has one.
    authorization: Option<&'a HeaderValue>,
}

impl<'a> Client<'a> {
    /// For what a session does, also when the user types it: over the port, with the session key
    /// when there is one.
    #[must_use]
    pub fn of_session(ctx: &'a Context) -> Self {
        Self {
            ctx,
            agent: agent(),
            authorization: ctx.authorization.as_ref(),
        }
    }

    /// For what the owner does: over the owner's channel when the server has one, over the port
    /// otherwise, and never with a session key.
    #[must_use]
    pub fn of_owner(ctx: &'a Context) -> Self {
        Self {
            ctx,
            agent: ctx.owners_channel().map_or_else(agent, owners_agent),
            authorization: None,
        }
    }

    /// Whether a board server answers its health check.
    #[must_use]
    pub fn server_running(&self) -> bool {
        probe(&self.agent, self.ctx.endpoint.port)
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
        availability::ensure_server(self.ctx, self)?;
        self.api_call(method, path, body.unwrap_or("{}"), REQUEST_TIMEOUT)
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

    /// Gets `/api/<path>` of a board server that runs already, as
    /// [`Client::post_without_starting`] posts to it.
    ///
    /// # Errors
    ///
    /// Returns [`RequestError`] when no server answers in `timeout` or the answer is an error
    /// status.
    pub fn get_without_starting(
        &self,
        path: &str,
        timeout: Duration,
    ) -> Result<String, RequestError> {
        self.api_call("GET", path, "{}", timeout)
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
        let mut request = Request::builder()
            .method(method)
            .uri(format!("http://127.0.0.1:{}{path}", self.ctx.endpoint.port))
            .header(CONTENT_TYPE, "application/json");
        if let Some(authorization) = self.authorization {
            request = request.header(AUTHORIZATION, authorization);
        }
        let request = request.body(body.to_owned()).map_err(|_| NoAnswer {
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

/// An agent that reaches the server over its port.
fn agent() -> Agent {
    Agent::new_with_config(config())
}

/// An agent that reaches the server over the owner's channel at `channel`, and over its port when
/// nothing listens there.
pub(crate) fn owners_agent(channel: PathBuf) -> Agent {
    owners_channel::agent(config(), channel)
}

/// Error statuses and redirects are handed back as they are, as `curl` did, so that the body of an
/// error reply can be read. A proxy, which `ureq` takes from the environment by default, would get
/// the session key and look for the board on its own loopback address.
fn config() -> Config {
    Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .proxy(None)
        .build()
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
    use board_core::config::Endpoint;

    use super::test_support::{Answer, FakeServer, HEALTH, unused_port};
    use super::*;

    fn api_error(answer: Answer) -> RequestError {
        let server = FakeServer::start(HEALTH, answer);
        let ctx = server.context();
        Client::of_session(&ctx)
            .request("GET", "board", None)
            .unwrap_err()
    }

    #[test]
    fn a_reply_is_returned_whole() {
        let server = FakeServer::start(HEALTH, Answer::Reply(200, r#"{"ok": true}"#));
        let ctx = server.context();

        let reply = Client::of_session(&ctx).request("PATCH", "sessions/a", Some(r#"{"x": 1}"#));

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

        let reply = Client::of_session(&ctx).post_without_starting(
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
    fn every_request_carries_the_session_key_when_there_is_one() {
        for authorization in [None, Some("Bearer abs_example")] {
            let server = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
            let ctx = Context {
                authorization: authorization.map(HeaderValue::from_static),
                ..server.context()
            };
            let client = Client::of_session(&ctx);

            client.request("GET", "board", None).unwrap();
            client
                .post_without_starting("x", "{}", REQUEST_TIMEOUT)
                .unwrap();
            client.get_without_starting("x", REQUEST_TIMEOUT).unwrap();

            let requests = server.requests();
            assert_eq!(requests.len(), 3);
            for request in requests {
                assert!(
                    request.authorization.as_deref() == authorization,
                    "{} {}",
                    request.method,
                    request.path
                );
            }
        }
    }

    #[test]
    fn a_post_without_starting_fails_on_an_error_status_and_without_a_server() {
        let server = FakeServer::start(HEALTH, Answer::Reply(404, r#"{"error": "nothing"}"#));
        let ctx = server.context();
        let rejected = Client::of_session(&ctx).post_without_starting("x", "{}", REQUEST_TIMEOUT);
        assert!(matches!(
            rejected,
            Err(RequestError::Rejected { status: 404, .. })
        ));

        let mut ctx = ctx;
        ctx.endpoint.port = unused_port();
        let unreachable =
            Client::of_session(&ctx).post_without_starting("x", "{}", REQUEST_TIMEOUT);
        assert!(matches!(unreachable, Err(RequestError::NoAnswer(_))));
    }

    #[test]
    fn a_request_without_a_body_sends_an_empty_object_even_for_get() {
        let server = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
        let ctx = server.context();

        Client::of_session(&ctx)
            .request("GET", "board", None)
            .unwrap();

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
        assert!(matches!(hangup, RequestError::NoAnswer(error) if error.curl_exit == 56));

        let server = FakeServer::start(HEALTH, Answer::Silence);
        let ctx = server.context();
        let silent = Client::of_session(&ctx)
            .exchange("POST", "/api/x", "{}", Duration::from_millis(200))
            .err();
        assert_eq!(silent.map(|error| error.curl_exit), Some(28));

        let ctx = Context {
            endpoint: Endpoint {
                port: unused_port(),
                ..server.context().endpoint
            },
            ..server.context()
        };
        let refused = Client::of_session(&ctx)
            .exchange("POST", "/api/x", "{}", REQUEST_TIMEOUT)
            .err();
        assert_eq!(refused.map(|error| error.curl_exit), Some(7));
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
}
