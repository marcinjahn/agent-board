//! Handing the board over to its systemd user service.

use std::thread;
use std::time::{Duration, Instant};

use super::{Action, InstallContext, InstallError};
use crate::client;
use crate::service::SystemctlError;
use crate::state_lock;

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// How long a board server the service does not run gets to stop and free the state directory.
pub(super) const STOP_LIMIT: Duration = Duration::from_secs(10);
/// How long the service's server gets to answer after the unit was (re)started.
pub(super) const START_LIMIT: Duration = Duration::from_secs(10);

/// Enables the board service and (re)starts it, after stopping any board server on the port that
/// the service does not run, then waits until the board answers.
///
/// # Errors
///
/// Fails when a `systemctl --user` call fails, when the other server does not stop or keeps the
/// state directory locked, or when the service's server does not answer in time.
pub fn start(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    start_within(ctx, STOP_LIMIT, START_LIMIT)
}

fn start_within(
    ctx: &InstallContext,
    stop_limit: Duration,
    start_limit: Duration,
) -> Result<Vec<Action>, InstallError> {
    let unit = ctx.service();
    let port = ctx.port;
    let systemctl = &ctx.systemctl;
    let mut actions = Vec::new();

    systemctl
        .daemon_reload()
        .map_err(systemctl_failed("daemon-reload".to_owned()))?;

    let enabled = systemctl
        .is_enabled(&unit)
        .map_err(systemctl_failed(format!("is-enabled --quiet {unit}")))?;
    if enabled {
        actions.push(Action::ServiceAlreadyEnabled { unit: unit.clone() });
    } else {
        systemctl
            .enable(&unit)
            .map_err(systemctl_failed(format!("enable {unit}")))?;
        actions.push(Action::ServiceEnabled { unit: unit.clone() });
    }

    let was_active = systemctl
        .is_active(&unit)
        .map_err(systemctl_failed(format!("is-active --quiet {unit}")))?;
    if !was_active {
        if client::is_board_server(port) {
            stop_foreign_server(ctx, stop_limit)?;
            actions.push(Action::ForeignServerStopped { port });
        }
        // The old server stops answering when it closes its port, which is before its process
        // has exited and released the state directory, so the new one would find it in use.
        wait_for_free_state_dir(ctx, stop_limit)?;
    }

    systemctl
        .restart(&unit)
        .map_err(systemctl_failed(format!("restart {unit}")))?;
    if !wait_until(start_limit, || client::is_board_server(port)) {
        return Err(InstallError::ServiceNotAnswering { unit, port });
    }
    actions.push(if was_active {
        Action::ServiceRestarted { unit, port }
    } else {
        Action::ServiceStarted { unit, port }
    });
    Ok(actions)
}

pub(super) fn systemctl_failed(command: String) -> impl FnOnce(SystemctlError) -> InstallError {
    move |source| InstallError::Systemctl { command, source }
}

/// Asks the board server on the port of `ctx` to stop and waits until it no longer answers.
pub(super) fn stop_foreign_server(
    ctx: &InstallContext,
    limit: Duration,
) -> Result<(), InstallError> {
    let port = ctx.port;
    client::owners_agent(ctx.socket_dir.owners_channel_path(port))
        .post(format!("http://127.0.0.1:{port}/api/shutdown"))
        .config()
        .http_status_as_error(true)
        .timeout_global(Some(SHUTDOWN_TIMEOUT))
        .build()
        .content_type("application/json")
        .send("{}")
        .map_err(|source| InstallError::Shutdown { port, source })?;
    if wait_until(limit, || !client::is_board_server(port)) {
        Ok(())
    } else {
        Err(InstallError::ServerDidNotStop { port })
    }
}

fn wait_for_free_state_dir(ctx: &InstallContext, limit: Duration) -> Result<(), InstallError> {
    let mut failure = None;
    let free = wait_until(limit, || match state_lock::is_held(&ctx.state_dir) {
        Ok(held) => !held,
        Err(error) => {
            failure = Some(error);
            true
        }
    });
    if let Some(error) = failure {
        return Err(InstallError::io("check the lock of", &ctx.state_dir)(error));
    }
    if free {
        Ok(())
    } else {
        Err(InstallError::StateDirLocked {
            state_dir: ctx.state_dir.clone(),
        })
    }
}

/// Checks `done` every [`POLL_INTERVAL`] until it holds or `limit` has passed, and tells whether
/// it held.
pub(super) fn wait_until(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if done() {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        thread::sleep(POLL_INTERVAL.min(deadline - now));
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::io::ErrorKind;
    use std::net::{Ipv4Addr, TcpListener};
    use std::os::unix::net::UnixListener;
    use std::process::Command;
    use std::time::UNIX_EPOCH;

    use board_session_host::socket_dir::SocketDirectory;

    use super::*;
    use crate::install::test_support::{
        Fixture, OnShutdown, Request, StubServer, Way, unused_port,
    };

    const STOP_LIMIT: Duration = Duration::from_secs(10);
    const SHORT_LIMIT: Duration = Duration::from_millis(300);
    const UNIT: &str = "agent-board.service";

    fn start_briefly(fixture: &Fixture) -> Result<Vec<Action>, InstallError> {
        start_within(&fixture.ctx, SHORT_LIMIT, SHORT_LIMIT)
    }

    fn lines(actions: &[Action]) -> Vec<String> {
        actions.iter().map(ToString::to_string).collect()
    }

    fn shutdown_request(server: &StubServer) -> Request {
        let mut requests = server.requests().into_iter();
        requests
            .find(|request| request.path == "/api/shutdown")
            .expect("a shutdown request")
    }

    fn restart_called(fixture: &Fixture) -> bool {
        fixture
            .systemctl_calls()
            .iter()
            .any(|call| call.starts_with("--user restart"))
    }

    #[test]
    fn a_fresh_machine_gets_the_service_enabled_and_started() {
        let port = unused_port();
        let fixture = Fixture::bare(port);
        let _unit_server = StubServer::start_when(fixture.active_marker(), port, OnShutdown::Exit);

        let actions = start(&fixture.ctx).unwrap();

        assert_eq!(
            fixture.systemctl_calls(),
            [
                "--user daemon-reload".to_owned(),
                format!("--user is-enabled --quiet {UNIT}"),
                format!("--user enable {UNIT}"),
                format!("--user is-active --quiet {UNIT}"),
                format!("--user restart {UNIT}"),
            ]
        );
        assert_eq!(
            lines(&actions),
            [
                format!("enabled {UNIT}, so it starts with your user session"),
                format!("started {UNIT}; the board answers at http://127.0.0.1:{port}/"),
            ]
        );
    }

    #[test]
    fn a_board_server_the_service_does_not_run_is_stopped_before_the_service_starts() {
        let foreign = StubServer::start(OnShutdown::Exit);
        let port = foreign.port;
        let fixture = Fixture::bare(port);
        let _unit_server = StubServer::start_when(fixture.active_marker(), port, OnShutdown::Exit);

        let actions = start(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [
                format!("enabled {UNIT}, so it starts with your user session"),
                format!("stopped the board server on port {port}, which the service does not run"),
                format!("started {UNIT}; the board answers at http://127.0.0.1:{port}/"),
            ]
        );
        let requests = foreign.requests();
        let shutdown = requests
            .iter()
            .find(|request| request.method == "POST")
            .expect("a shutdown request");
        assert_eq!(shutdown.path, "/api/shutdown");
        assert_eq!(shutdown.header("content-type"), Some("application/json"));
        assert_eq!(shutdown.body, "{}");
        let shutdown_at = shutdown.received_at.duration_since(UNIX_EPOCH).unwrap();
        let restarted_at = fixture.restarted_at().duration_since(UNIX_EPOCH).unwrap();
        assert!(
            shutdown_at < restarted_at,
            "shutdown at {shutdown_at:?}, restart at {restarted_at:?}"
        );
        assert!(restart_called(&fixture));
    }

    #[test]
    fn a_server_with_an_owners_channel_is_asked_to_stop_over_it() {
        let sockets = tempfile::tempdir().unwrap();
        let directory = SocketDirectory::new(sockets.path().join("agent-board"));
        let foreign = StubServer::start_with_owners_channel(OnShutdown::Exit, &directory);
        let mut fixture = Fixture::bare(foreign.port);
        fixture.ctx.socket_dir = directory;

        stop_foreign_server(&fixture.ctx, STOP_LIMIT).unwrap();

        let shutdown = shutdown_request(&foreign);
        assert_eq!(shutdown.way, Way::OwnersChannel);
        assert_eq!(shutdown.header("content-type"), Some("application/json"));
        assert_eq!(shutdown.body, "{}");
    }

    #[test]
    fn a_server_without_an_owners_channel_is_asked_to_stop_over_the_port() {
        for left_by_a_dead_server in [false, true] {
            let foreign = StubServer::start(OnShutdown::Exit);
            let fixture = Fixture::bare(foreign.port);
            if left_by_a_dead_server {
                let directory = &fixture.ctx.socket_dir;
                directory.ensure().unwrap();
                let path = directory.owners_channel_path(foreign.port);
                drop(UnixListener::bind(path).unwrap());
            }

            stop_foreign_server(&fixture.ctx, STOP_LIMIT).unwrap();

            assert_eq!(shutdown_request(&foreign).way, Way::Port);
        }
    }

    /// The two tests above, run once more in a process whose environment names a proxy: a client
    /// takes one from there, and a test cannot change its own environment.
    #[test]
    fn a_server_is_asked_to_stop_past_a_proxy_of_the_environment() {
        let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        proxy.set_nonblocking(true).unwrap();
        let address = format!("http://{}", proxy.local_addr().unwrap());

        let run = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "install::service::tests::a_server_with_an_owners_channel_is_asked_to_stop_over_it",
                "install::service::tests::a_server_without_an_owners_channel_is_asked_to_stop_over_the_port",
            ])
            .env_clear()
            .envs(
                [
                    "ALL_PROXY",
                    "all_proxy",
                    "HTTPS_PROXY",
                    "https_proxy",
                    "HTTP_PROXY",
                    "http_proxy",
                ]
                .map(|name| (name, &address)),
            )
            .output()
            .unwrap();

        let printed = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success(), "{printed}");
        assert!(printed.contains("2 passed"), "{printed}");
        let connection = proxy.accept().map_err(|error| error.kind());
        assert!(
            matches!(connection, Err(ErrorKind::WouldBlock)),
            "the proxy was asked: {connection:?}"
        );
    }

    #[test]
    fn a_running_service_is_restarted_without_a_shutdown_request() {
        let server = StubServer::start(OnShutdown::Exit);
        let port = server.port;
        let fixture = Fixture::bare(port);
        fixture.mark_enabled();
        fixture.mark_active();

        let actions = start(&fixture.ctx).unwrap();

        assert_eq!(
            lines(&actions),
            [
                format!("{UNIT} is already enabled"),
                format!("restarted {UNIT}; the board answers at http://127.0.0.1:{port}/"),
            ]
        );
        assert!(
            server
                .requests()
                .iter()
                .all(|request| request.path == "/health"),
            "{:?}",
            server.requests()
        );
        assert_eq!(
            fixture.systemctl_calls(),
            [
                "--user daemon-reload".to_owned(),
                format!("--user is-enabled --quiet {UNIT}"),
                format!("--user is-active --quiet {UNIT}"),
                format!("--user restart {UNIT}"),
            ]
        );
    }

    #[test]
    fn a_server_that_keeps_answering_after_the_shutdown_stops_the_run() {
        let stubborn = StubServer::start(OnShutdown::Ignore);
        let port = stubborn.port;
        let fixture = Fixture::bare(port);

        let error = start_briefly(&fixture).unwrap_err();

        assert!(
            matches!(error, InstallError::ServerDidNotStop { port: p } if p == port),
            "{error}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "the board server on port {port} still answers 10 s after it was asked to stop; \
                 stop it, then run install again"
            )
        );
        assert!(
            stubborn
                .requests()
                .iter()
                .any(|request| request.path == "/api/shutdown")
        );
        assert!(!restart_called(&fixture));
    }

    #[test]
    fn a_locked_state_directory_stops_the_run() {
        let fixture = Fixture::bare(unused_port());
        let _lock = state_lock::acquire(&fixture.ctx.state_dir).unwrap();

        let error = start_briefly(&fixture).unwrap_err();

        assert!(
            matches!(error, InstallError::StateDirLocked { .. }),
            "{error}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "a board server still holds the state directory {}; stop it, then run install \
                 again",
                fixture.ctx.state_dir.display()
            )
        );
        assert!(!restart_called(&fixture));
    }

    #[test]
    fn a_failing_restart_names_the_command_and_its_error() {
        let fixture = Fixture::bare(unused_port());
        fixture.fail_systemctl_command("restart", "Unit agent-board.service has a bad setting.");

        let error = start_briefly(&fixture).unwrap_err();

        assert!(matches!(error, InstallError::Systemctl { .. }), "{error}");
        assert_eq!(
            error.to_string(),
            format!(
                "`systemctl --user restart {UNIT}` failed: Unit agent-board.service has a bad \
                 setting."
            )
        );
    }

    #[test]
    fn a_service_whose_server_never_answers_is_reported() {
        let port = unused_port();
        let fixture = Fixture::bare(port);

        let error = start_briefly(&fixture).unwrap_err();

        assert!(
            matches!(error, InstallError::ServiceNotAnswering { .. }),
            "{error}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "{UNIT} was started, but no board server answers on port {port} after 10 s; see \
                 `journalctl --user -u {UNIT}`"
            )
        );
        assert!(restart_called(&fixture));
    }
}
