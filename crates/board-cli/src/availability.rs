//! Making sure a board server answers, without ever running one: the host's systemd user service
//! is started on the host, and everywhere else the user is told who runs the server.

use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::client::Client;
use crate::context::Context;
use crate::service::{ServerControl, Service};

const START_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// Why no board server answers. The text is the whole message the user is told.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoServer {
    #[error(
        "no board server answers on port {port}; it runs on the host as the systemd user service \
         {unit}, which a cage cannot start: run `systemctl --user start {unit}` on the host"
    )]
    Cage { unit: String, port: u16 },
    #[error("cannot start the board service {unit}: {detail}; see `journalctl --user -u {unit}`")]
    ServiceFailed { unit: String, detail: String },
    #[error(
        "the board service {unit} did not answer on port {port} within 5 s; see `journalctl \
         --user -u {unit}`"
    )]
    ServiceSilent { unit: String, port: u16 },
    #[error(
        "no board server answers on port {port}, and nothing starts one for this endpoint \
         (AGENT_BOARD_STATE or AGENT_BOARD_PORT is set without AGENT_BOARD_SERVICE); run \
         `agent-board serve` with the same settings"
    )]
    Manual { port: u16 },
}

/// Makes sure a board server answers on the configured port, starting the board service through
/// `systemctl --user` when the process is on the host and the server is the service's.
///
/// # Errors
///
/// Returns [`NoServer`] when no server answers and none can be started from here, or the service
/// does not answer within the start timeout.
pub fn ensure_server(ctx: &Context, client: &Client<'_>) -> Result<(), NoServer> {
    let deadline = Instant::now() + START_TIMEOUT;
    if client.server_running() {
        return Ok(());
    }
    let port = ctx.endpoint.port;
    match &ctx.control {
        ServerControl::Manual => Err(NoServer::Manual { port }),
        ServerControl::Cage(service) => Err(NoServer::Cage {
            unit: service.to_string(),
            port,
        }),
        ServerControl::Unit(service) => start_service(ctx, client, service, deadline),
    }
}

fn start_service(
    ctx: &Context,
    client: &Client<'_>,
    service: &Service,
    deadline: Instant,
) -> Result<(), NoServer> {
    ctx.systemctl
        .start(service)
        .map_err(|error| NoServer::ServiceFailed {
            unit: service.to_string(),
            detail: error.to_string(),
        })?;
    while !client.server_running() {
        if Instant::now() >= deadline {
            return Err(NoServer::ServiceSilent {
                unit: service.to_string(),
                port: ctx.endpoint.port,
            });
        }
        sleep(POLL_INTERVAL);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{Ipv4Addr, SocketAddr, TcpListener};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, JoinHandle};

    use board_core::config::Endpoint;
    use socket2::{Domain, Socket, Type};

    use super::*;
    use crate::checkout::Checkout;
    use crate::service::Systemctl;

    const HEALTH: &str = r#"{"service": "session-board"}"#;

    /// A board server that answers every health check until it is dropped.
    struct HealthServer {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl HealthServer {
        fn start() -> (Self, u16) {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let thread = thread::spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    stream.set_nonblocking(false).unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
                        line.clear();
                    }
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{HEALTH}",
                        HEALTH.len()
                    );
                }
            });
            (
                Self {
                    stop,
                    thread: Some(thread),
                },
                port,
            )
        }
    }

    impl Drop for HealthServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// A port on which every connection is refused until it is dropped. The socket is bound but
    /// never listens, and without `SO_REUSEADDR`, which `TcpListener::bind` sets, nothing else can
    /// bind the port meanwhile.
    struct RefusingPort {
        number: u16,
        _socket: Socket,
    }

    impl RefusingPort {
        fn hold() -> Self {
            let socket = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
            let any_port = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
            socket.bind(&any_port.into()).unwrap();
            let address = socket.local_addr().unwrap().as_socket().unwrap();
            Self {
                number: address.port(),
                _socket: socket,
            }
        }
    }

    /// A `systemctl` that appends its arguments to `calls.log`, writes `stderr` and exits with
    /// `status`.
    struct StandIn {
        dir: tempfile::TempDir,
    }

    impl StandIn {
        fn new(status: i32, stderr: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("stderr.txt"), stderr).unwrap();
            let script = format!(
                "#!/bin/sh\n\
                 here=$(dirname \"$0\")\n\
                 echo \"$*\" >> \"$here/calls.log\"\n\
                 cat \"$here/stderr.txt\" >&2\n\
                 exit {status}\n"
            );
            let program = dir.path().join("systemctl");
            fs::write(&program, script).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            Self { dir }
        }

        fn context(&self, port: u16, control: ServerControl) -> Context {
            Context {
                checkout: Checkout::of_binary(Path::new("/nonexistent/.bin/agent-board")),
                endpoint: Endpoint {
                    state_dir: "/nonexistent/state".into(),
                    port,
                },
                control,
                systemctl: Systemctl::new(self.dir.path().join("systemctl")),
                authorization: None,
                control_sockets: None,
            }
        }

        fn ran(&self) -> bool {
            self.dir.path().join("calls.log").exists()
        }
    }

    fn unit() -> Service {
        Service::parse("x.service").unwrap()
    }

    fn ensure(ctx: &Context) -> Result<(), NoServer> {
        ensure_server(ctx, &Client::of_session(ctx))
    }

    #[test]
    fn a_manual_endpoint_without_a_server_fails_at_once() {
        let stand_in = StandIn::new(0, "");
        let held = RefusingPort::hold();
        let port = held.number;
        let ctx = stand_in.context(port, ServerControl::Manual);
        let begun = Instant::now();

        let error = ensure(&ctx).unwrap_err();

        assert_eq!(error, NoServer::Manual { port });
        assert_eq!(
            error.to_string(),
            format!(
                "no board server answers on port {port}, and nothing starts one for this \
                 endpoint (AGENT_BOARD_STATE or AGENT_BOARD_PORT is set without \
                 AGENT_BOARD_SERVICE); run `agent-board serve` with the same settings"
            )
        );
        assert!(begun.elapsed() < Duration::from_secs(2));
        assert!(!stand_in.ran());
    }

    #[test]
    fn a_cage_without_a_server_fails_at_once_and_starts_nothing() {
        let stand_in = StandIn::new(0, "");
        let held = RefusingPort::hold();
        let port = held.number;
        let ctx = stand_in.context(port, ServerControl::Cage(unit()));
        let begun = Instant::now();

        let error = ensure(&ctx).unwrap_err();

        assert_eq!(
            error.to_string(),
            format!(
                "no board server answers on port {port}; it runs on the host as the systemd \
                 user service x.service, which a cage cannot start: run `systemctl --user \
                 start x.service` on the host"
            )
        );
        assert!(begun.elapsed() < Duration::from_secs(2));
        assert!(!stand_in.ran());
    }

    #[test]
    fn a_server_that_answers_is_never_started_again() {
        let (_server, port) = HealthServer::start();
        let stand_in = StandIn::new(0, "");
        for control in [
            ServerControl::Unit(unit()),
            ServerControl::Cage(unit()),
            ServerControl::Manual,
        ] {
            let ctx = stand_in.context(port, control);

            assert_eq!(ensure(&ctx), Ok(()));
        }
        assert!(!stand_in.ran());
    }

    #[test]
    fn a_service_that_fails_to_start_is_reported_with_systemctls_words() {
        let stand_in = StandIn::new(1, "Failed to start x.service: Unit x.service not found.\n");
        let held = RefusingPort::hold();
        let ctx = stand_in.context(held.number, ServerControl::Unit(unit()));
        let begun = Instant::now();

        let error = ensure(&ctx).unwrap_err();

        assert_eq!(
            error.to_string(),
            "cannot start the board service x.service: Failed to start x.service: Unit \
             x.service not found.; see `journalctl --user -u x.service`"
        );
        assert!(begun.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_service_that_starts_but_never_answers_is_reported_after_five_seconds() {
        let stand_in = StandIn::new(0, "");
        let held = RefusingPort::hold();
        let port = held.number;
        let ctx = stand_in.context(port, ServerControl::Unit(unit()));
        let begun = Instant::now();

        let error = ensure(&ctx).unwrap_err();

        let waited = begun.elapsed();
        assert!(
            waited >= START_TIMEOUT && waited < Duration::from_secs(8),
            "{waited:?}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "the board service x.service did not answer on port {port} within 5 s; see \
                 `journalctl --user -u x.service`"
            )
        );
        assert_eq!(
            fs::read_to_string(stand_in.dir.path().join("calls.log")).unwrap(),
            "--user start x.service\n"
        );
    }
}
