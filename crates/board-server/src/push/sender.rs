//! Sending a push request, and what became of it. What is told of it never holds the address,
//! which is a secret.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use axum::http::header::RETRY_AFTER;
use jiff::Timestamp;
use jiff::fmt::rfc2822::DateTimeParser;
use ureq::tls::TlsConfig;
use ureq::{Agent, Error as TransportError};

use super::message::PushRequest;
use super::tls::{self, TlsUnavailable};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const USER_AGENT: &str = "agent-board";

/// What became of a push request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The push service took the message. Whether it arrives is not known.
    Accepted,
    /// The subscription has ended and can be forgotten.
    Gone,
    /// The push service takes nothing before `until`, if it named a time.
    Wait { until: Option<Timestamp> },
    /// The push service does not take this request, now or later.
    Refused { status: u16 },
    /// Nothing is known to be wrong with the request, but it did not get through.
    Failed(Failure),
}

/// Why a request did not get through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Failure {
    #[error("the push service did not answer in time")]
    TimedOut,
    #[error("the push service's host was not found")]
    HostNotFound,
    #[error("no connection to the push service")]
    NoConnection,
    #[error("no trusted TLS connection to the push service")]
    Tls,
    #[error("the push service failed with status {0}")]
    Service(u16),
    #[error("the request to the push service broke off")]
    Other,
}

pub(crate) trait PushSender: Send + Sync {
    /// Sends `request` and waits for the answer, which can take 10 seconds. [`send`] does it
    /// without blocking an async task.
    fn send(&self, request: PushRequest) -> Outcome;
}

/// Sends `request` with `sender` on a thread that may block.
pub(crate) async fn send(sender: Arc<dyn PushSender>, request: PushRequest) -> Outcome {
    tokio::task::spawn_blocking(move || sender.send(request))
        .await
        .unwrap_or(Outcome::Failed(Failure::Other))
}

/// Sends to the push services over https.
pub(crate) struct HttpsSender {
    agent: Agent,
}

impl HttpsSender {
    pub fn new() -> Result<Self, TlsUnavailable> {
        Ok(Self::with(tls::config()?, true))
    }

    fn with(tls: TlsConfig, https_only: bool) -> Self {
        let agent = Agent::config_builder()
            .tls_config(tls)
            .https_only(https_only)
            // Otherwise it is taken from the environment.
            .proxy(None)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_global(Some(REQUEST_TIMEOUT))
            // Pushes are rare, so a kept connection would mostly be a dead one.
            .max_idle_connections(0)
            .user_agent(USER_AGENT)
            .build()
            .new_agent();
        Self { agent }
    }
}

impl PushSender for HttpsSender {
    fn send(&self, request: PushRequest) -> Outcome {
        match self.agent.run(request.into_http()) {
            Ok(response) => {
                let retry_after = response
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok());
                outcome(response.status(), retry_after, Timestamp::now())
            }
            Err(error) => Outcome::Failed(failure(&error)),
        }
    }
}

fn outcome(status: StatusCode, retry_after: Option<&str>, now: Timestamp) -> Outcome {
    let until = retry_after.and_then(|value| retry_time(value, now));
    match status {
        StatusCode::NOT_FOUND | StatusCode::GONE => Outcome::Gone,
        StatusCode::TOO_MANY_REQUESTS => Outcome::Wait { until },
        StatusCode::SERVICE_UNAVAILABLE if until.is_some() => Outcome::Wait { until },
        status if status.is_success() => Outcome::Accepted,
        status if status.is_server_error() => Outcome::Failed(Failure::Service(status.as_u16())),
        status => Outcome::Refused {
            status: status.as_u16(),
        },
    }
}

/// The time a `Retry-After` header names, as a number of seconds or as a date.
fn retry_time(value: &str, now: Timestamp) -> Option<Timestamp> {
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        let seconds = value.parse().unwrap_or(u64::MAX);
        return Some(
            now.checked_add(Duration::from_secs(seconds))
                .unwrap_or(Timestamp::MAX),
        );
    }
    DateTimeParser::new().parse_timestamp(value).ok()
}

/// The kind of `error`, whose own text can hold the address.
fn failure(error: &TransportError) -> Failure {
    match error {
        TransportError::Timeout(_) => Failure::TimedOut,
        TransportError::HostNotFound => Failure::HostNotFound,
        TransportError::ConnectionFailed => Failure::NoConnection,
        error if tls::is_tls_error(error) => Failure::Tls,
        TransportError::Io(error) => match error.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Failure::TimedOut,
            io::ErrorKind::ConnectionRefused
            | io::ErrorKind::HostUnreachable
            | io::ErrorKind::NetworkUnreachable
            | io::ErrorKind::NetworkDown => Failure::NoConnection,
            // A certificate that is not trusted arrives here as well.
            io::ErrorKind::InvalidData => Failure::Tls,
            _ => Failure::Other,
        },
        _ => Failure::Other,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread::JoinHandle;

    use super::super::message::tests::request_to;
    use super::*;

    /// A push service on loopback that answers one request with `answer`, and gives back the head
    /// of that request.
    fn stand_in(answer: &'static str) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        let address = format!(
            "http://{}/secret-token",
            listener.local_addr().expect("address")
        );
        let served = std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().expect("connected");
            let request = read_request(&mut connection);
            connection.write_all(answer.as_bytes()).expect("answered");
            request
        });
        (address, served)
    }

    fn read_request(connection: &mut TcpStream) -> String {
        let mut read = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            let count = connection.read(&mut chunk).expect("read");
            read.extend_from_slice(&chunk[..count]);
            let text = String::from_utf8_lossy(&read);
            let Some((head, _)) = text.split_once("\r\n\r\n") else {
                assert_ne!(count, 0, "the request broke off");
                continue;
            };
            let head = head.to_ascii_lowercase();
            let length: usize = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .expect("a length")
                .parse()
                .expect("a number");
            if read.len() >= head.len() + 4 + length {
                return head;
            }
        }
    }

    /// The sender of the product, but for plain http to the stand-in.
    fn sender() -> HttpsSender {
        HttpsSender::with(tls::config().expect("tls"), false)
    }

    fn now() -> Timestamp {
        Timestamp::from_second(1_000_000).expect("time")
    }

    fn after(status: u16, retry_after: Option<&str>) -> Outcome {
        outcome(
            StatusCode::from_u16(status).expect("status"),
            retry_after,
            now(),
        )
    }

    #[test]
    fn each_status_has_its_outcome() {
        for (status, expected) in [
            (200, Outcome::Accepted),
            (201, Outcome::Accepted),
            (202, Outcome::Accepted),
            (307, Outcome::Refused { status: 307 }),
            (400, Outcome::Refused { status: 400 }),
            (403, Outcome::Refused { status: 403 }),
            (404, Outcome::Gone),
            (410, Outcome::Gone),
            (413, Outcome::Refused { status: 413 }),
            (429, Outcome::Wait { until: None }),
            (500, Outcome::Failed(Failure::Service(500))),
            (503, Outcome::Failed(Failure::Service(503))),
        ] {
            assert_eq!(after(status, None), expected, "{status}");
        }
    }

    #[test]
    fn the_time_to_wait_until_is_read_from_seconds_and_from_a_date() {
        let at = |second| Some(Timestamp::from_second(second).expect("time"));
        for (value, until) in [
            ("120", at(1_000_120)),
            (" 0 ", at(1_000_000)),
            ("99999999999999999999999", Some(Timestamp::MAX)),
            ("Sun, 06 Nov 1994 08:49:37 GMT", at(784_111_777)),
            ("-5", None),
            ("soon", None),
            ("", None),
        ] {
            assert_eq!(after(429, Some(value)), Outcome::Wait { until }, "{value}");
        }
    }

    #[test]
    fn a_service_that_is_down_and_names_a_time_is_waited_for() {
        assert_eq!(
            after(503, Some("1")),
            Outcome::Wait {
                until: Timestamp::from_second(1_000_001).ok()
            }
        );
        assert_eq!(
            after(503, Some("soon")),
            Outcome::Failed(Failure::Service(503))
        );
    }

    #[tokio::test]
    async fn a_request_is_sent_with_its_headers_and_nothing_of_the_user() {
        let (address, served) = stand_in("HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n");

        let outcome = send(Arc::new(sender()), request_to(&address)).await;

        assert_eq!(outcome, Outcome::Accepted);
        let head = served.join().expect("served");
        assert!(
            head.starts_with("post /secret-token http/1.1\r\n"),
            "{head}"
        );
        assert!(head.contains("\r\nauthorization: vapid t="), "{head}");
        assert!(head.contains("\r\ncontent-encoding: aes128gcm"), "{head}");
        assert!(head.contains("\r\nuser-agent: agent-board"), "{head}");
        assert!(!head.contains("cookie"), "{head}");
    }

    #[test]
    fn a_redirect_is_not_followed() {
        let elsewhere = TcpListener::bind("127.0.0.1:0").expect("bound");
        elsewhere.set_nonblocking(true).expect("nonblocking");
        let answer = format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{}/\r\nContent-Length: 0\r\n\r\n",
            elsewhere.local_addr().expect("address")
        );
        let (address, served) = stand_in(answer.leak());

        let outcome = sender().send(request_to(&address));

        served.join().expect("served");
        assert_eq!(outcome, Outcome::Refused { status: 307 });
        let visitor = elsewhere.accept().expect_err("nobody came");
        assert_eq!(visitor.kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn a_failure_is_told_without_the_address() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        let port = listener.local_addr().expect("address").port();
        drop(listener);
        let address = format!("http://127.0.0.1:{port}/secret-token");

        let outcome = sender().send(request_to(&address));

        let Outcome::Failed(failure) = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(failure, Failure::NoConnection);
        for text in [failure.to_string(), format!("{outcome:?}")] {
            assert!(
                !text.contains("127.0.0.1") && !text.contains("secret"),
                "{text}"
            );
        }
    }

    #[test]
    fn the_senders_of_the_product_speak_https_alone() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        listener.set_nonblocking(true).expect("nonblocking");
        let address = format!("http://{}/", listener.local_addr().expect("address"));

        let outcome = HttpsSender::new().expect("tls").send(request_to(&address));

        assert_eq!(outcome, Outcome::Failed(Failure::Other));
        assert!(listener.accept().is_err());
    }

    #[test]
    fn a_service_without_a_trusted_certificate_gets_no_request() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        let address = format!("https://{}/", listener.local_addr().expect("address"));
        let served = std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().expect("connected");
            let mut first = [0; 1024];
            let count = connection.read(&mut first).expect("read");
            connection
                .write_all(b"HTTP/1.1 201 Created\r\n\r\n")
                .expect("answered");
            first[..count].to_vec()
        });

        let outcome = HttpsSender::new().expect("tls").send(request_to(&address));

        assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
        let hello = served.join().expect("served");
        assert_eq!(hello[0], 0x16, "a TLS handshake");
    }
}
