//! Reaches the board server over the owner's channel, and over its port where there is none.
//!
//! `ureq` keeps the interface for transports of one's own in a module it calls `unversioned`: any
//! release may change it, so this file has to be looked at whenever `ureq` is upgraded.

use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use socket2::{Domain, SockAddr, Socket, Type};
use ureq::config::Config;
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, TcpConnector, Transport,
};
use ureq::{Agent, Error};

/// An agent whose every connection goes to the socket at `path`, whatever address the request
/// names, and to that address when nothing listens on the socket.
pub(super) fn agent(config: Config, path: PathBuf) -> Agent {
    Agent::with_parts(
        config,
        SocketConnector { path }.chain(TcpConnector::default()),
        DefaultResolver::default(),
    )
}

#[derive(Debug)]
struct SocketConnector {
    path: PathBuf,
}

impl Connector for SocketConnector {
    type Out = SocketTransport;

    /// `None` leaves the connection to the next connector.
    fn connect(
        &self,
        details: &ConnectionDetails,
        _chained: Option<()>,
    ) -> Result<Option<Self::Out>, Error> {
        let limit = limit(details.timeout)?;
        match connect(&self.path, limit) {
            Ok(stream) => Ok(Some(SocketTransport {
                stream,
                buffers: LazyBuffers::new(
                    details.config.input_buffer_size(),
                    details.config.output_buffer_size(),
                ),
            })),
            Err(error) if is_timeout(&error) => Err(Error::Timeout(details.timeout.reason)),
            Err(_) => Ok(None),
        }
    }
}

/// Connects within `limit`: the kernel holds the wait for a place in the listener's queue to the
/// socket's write timeout.
fn connect(path: &Path, limit: Option<Duration>) -> io::Result<UnixStream> {
    let address = SockAddr::unix(path)?;
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    socket.set_write_timeout(limit)?;
    socket.connect(&address)?;
    Ok(OwnedFd::from(socket).into())
}

#[derive(Debug)]
struct SocketTransport {
    stream: UnixStream,
    buffers: LazyBuffers,
}

impl Transport for SocketTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        let timeout = timeout.for_write();
        self.stream.set_write_timeout(limit(timeout)?)?;
        self.stream
            .write_all(&self.buffers.output()[..amount])
            .map_err(|error| failure(error, timeout))
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let timeout = timeout.for_read();
        let limit = limit(timeout)?;
        let started = Instant::now();
        let mut left = limit;
        let amount = loop {
            self.stream.set_read_timeout(left)?;
            match self.stream.read(self.buffers.input_append_buf()) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    left = limit.map(|limit| limit.saturating_sub(started.elapsed()));
                    if left.is_some_and(|left| left.is_zero()) {
                        return Err(Error::Timeout(timeout.reason));
                    }
                }
                read => break read.map_err(|error| failure(error, timeout))?,
            }
        };
        self.buffers.input_appended(amount);
        Ok(amount > 0)
    }

    /// An idle connection has nothing to read. One that has something, its end included, cannot
    /// take another request.
    fn is_open(&mut self) -> bool {
        let read = self
            .stream
            .set_nonblocking(true)
            .and_then(|()| self.stream.read(&mut [0]));
        read.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
            && self.stream.set_nonblocking(false).is_ok()
    }
}

/// How long the next step may take, `None` without a limit.
fn limit(timeout: NextTimeout) -> Result<Option<Duration>, Error> {
    if timeout.after.is_zero() {
        return Err(Error::Timeout(timeout.reason));
    }
    Ok(timeout.not_zero().map(|limit| *limit))
}

fn failure(error: io::Error, timeout: NextTimeout) -> Error {
    if is_timeout(&error) {
        Error::Timeout(timeout.reason)
    } else {
        error.into()
    }
}

fn is_timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::net::UnixListener;

    use tempfile::TempDir;
    use ureq::http::HeaderValue;

    use crate::client::test_support::{Answer, FakeServer, HEALTH, unused_port};
    use crate::client::{Client, NoAnswer, RequestError};
    use crate::context::Context;

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(10);
    const BRIEFLY: Duration = Duration::from_millis(200);

    /// A context for the port of `server`, whose runtime directory is `runtime` and which has a
    /// session key.
    fn context(server: &FakeServer, runtime: &TempDir) -> Context {
        let directory = runtime.path().join("agent-board");
        fs::create_dir_all(&directory).unwrap();
        Context {
            authorization: Some(HeaderValue::from_static("Bearer abs_example")),
            control_sockets: Some(directory),
            ..server.context()
        }
    }

    fn channel_of(ctx: &Context) -> PathBuf {
        ctx.owners_channel().unwrap()
    }

    #[test]
    fn what_the_owner_does_goes_over_the_socket_without_the_session_key() {
        let runtime = TempDir::new().unwrap();
        let on_port = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
        let ctx = context(&on_port, &runtime);
        let on_socket =
            FakeServer::on_socket(&channel_of(&ctx), on_port.port, Answer::Reply(200, "{}"));
        let port = on_port.port;
        let client = Client::of_owner(&ctx);

        assert!(client.server_running());
        for body in [r#"{"x": 1}"#, r#"{"x": 2}"#] {
            client.request("POST", "x", Some(body)).unwrap();
        }

        let requests = on_socket.requests();
        assert_eq!(requests.len(), 2);
        for (request, body) in requests.iter().zip([r#"{"x": 1}"#, r#"{"x": 2}"#]) {
            assert_eq!(request.method, "POST");
            assert_eq!(request.path, "/api/x");
            assert_eq!(request.body, body);
            assert_eq!(request.host.as_deref(), Some(&*format!("127.0.0.1:{port}")));
            assert!(request.authorization.is_none());
        }
        assert!(on_port.requests().is_empty());
    }

    #[test]
    fn what_a_session_does_stays_on_the_port() {
        let runtime = TempDir::new().unwrap();
        let on_port = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
        let ctx = context(&on_port, &runtime);
        let on_socket =
            FakeServer::on_socket(&channel_of(&ctx), on_port.port, Answer::Reply(200, "{}"));

        Client::of_session(&ctx).request("GET", "x", None).unwrap();

        assert_eq!(on_port.requests().len(), 1);
        assert!(on_socket.requests().is_empty());
    }

    #[test]
    fn without_a_socket_that_answers_the_port_is_asked_and_gets_no_session_key() {
        for left_by_a_dead_server in [false, true] {
            let runtime = TempDir::new().unwrap();
            let on_port = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
            let ctx = context(&on_port, &runtime);
            if left_by_a_dead_server {
                drop(UnixListener::bind(channel_of(&ctx)).unwrap());
                assert!(channel_of(&ctx).exists());
            }

            Client::of_owner(&ctx).request("GET", "x", None).unwrap();

            let requests = on_port.requests();
            assert_eq!(requests.len(), 1, "{left_by_a_dead_server}");
            assert!(requests[0].authorization.is_none());
        }
    }

    #[test]
    fn a_socket_that_does_not_answer_is_waited_for_as_long_as_a_port() {
        let runtime = TempDir::new().unwrap();
        let on_port = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
        let ctx = context(&on_port, &runtime);
        let _on_socket = FakeServer::on_socket(&channel_of(&ctx), on_port.port, Answer::Silence);

        let silent = Client::of_owner(&ctx).post_without_starting("x", "{}", BRIEFLY);

        assert!(matches!(
            silent,
            Err(RequestError::NoAnswer(NoAnswer { curl_exit: 28 }))
        ));
        assert!(on_port.requests().is_empty());
    }

    #[test]
    fn a_failure_over_the_socket_is_told_as_one_over_the_port() {
        let runtime = TempDir::new().unwrap();
        let on_port = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
        let mut ctx = context(&on_port, &runtime);
        let on_socket = FakeServer::on_socket(
            &channel_of(&ctx),
            on_port.port,
            Answer::Reply(403, r#"{"error": "not this one"}"#),
        );

        let refused = Client::of_owner(&ctx)
            .post_without_starting("x", "{}", PATIENCE)
            .unwrap_err();

        assert_eq!(refused.to_string(), "not this one");
        assert_eq!(on_socket.requests().len(), 1);

        ctx.endpoint.port = unused_port();
        let unreachable = Client::of_owner(&ctx).post_without_starting("x", "{}", PATIENCE);
        assert!(matches!(
            unreachable,
            Err(RequestError::NoAnswer(NoAnswer { curl_exit: 7 }))
        ));
    }

    #[test]
    fn an_answer_larger_than_the_buffers_arrives_whole() {
        const LARGE: usize = 1024 * 1024;
        let runtime = TempDir::new().unwrap();
        let text: &'static str = Box::leak("x".repeat(LARGE).into_boxed_str());
        let on_port = FakeServer::start(HEALTH, Answer::Reply(200, "{}"));
        let ctx = context(&on_port, &runtime);
        let on_socket =
            FakeServer::on_socket(&channel_of(&ctx), on_port.port, Answer::Reply(200, text));

        let reply = Client::of_owner(&ctx)
            .post_without_starting("x", text, PATIENCE)
            .unwrap();

        assert!(reply.bytes().eq(text.bytes()));
        assert!(on_socket.requests()[0].body.bytes().eq(text.bytes()));
    }
}
