//! Starting a session from the page, with stand-ins for the user manager, `systemd-run` and the
//! session host.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::common::{self, Harness};
use axum::http::StatusCode;
use board_core::config::Config;
use board_desktop::placement::Timings;
use board_desktop::terminal::shell_quote;
use board_server::StartTimings;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{SessionName, SessionNaming, SocketDirectory};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

pub(crate) const LAUNCHER: &str = "/checkout/bin/agent-board";
/// How long the board may take to answer while a start is under way.
const ANSWERED_WITHIN: Duration = Duration::from_secs(1);

pub(crate) fn timings(appear: Duration) -> StartTimings {
    StartTimings {
        placement: Timings {
            appear,
            poll: Duration::from_millis(10),
            ..Timings::default()
        },
        settle: Duration::from_millis(100),
        ..StartTimings::default()
    }
}

/// A board that starts sessions through the plain integration on a desktop of stand-ins.
pub(crate) struct Desk {
    pub(crate) board: Harness,
    pub(crate) runtime: TempDir,
    server_bin: TempDir,
    _desktop_bin: TempDir,
    pub(crate) work: TempDir,
}

impl Desk {
    fn new(appear: Duration) -> Self {
        Self::build(timings(appear), Some(LAUNCHER))
    }

    pub(crate) fn build(timings: StartTimings, launcher: Option<&str>) -> Self {
        Self::configured(timings, launcher, |_| {})
    }

    /// As [`Desk::build`], with the server's configuration changed by `adjust`.
    pub(crate) fn configured(
        timings: StartTimings,
        launcher: Option<&str>,
        adjust: impl FnOnce(&mut Config),
    ) -> Self {
        let runtime = tempfile::tempdir().expect("a runtime directory");
        let server_bin = tempfile::tempdir().expect("a directory for the server's programs");
        let desktop_bin = tempfile::tempdir().expect("a directory for the desktop's programs");
        let work = tempfile::Builder::new()
            .prefix("app")
            .tempdir()
            .expect("a directory to start in");
        let sockets = runtime.path().join("agent-board");
        let search_path = server_bin.path().as_os_str().to_owned();
        let adjust = |config: &mut Config| {
            config.control_sockets = Some(sockets);
            config.search_path = Some(search_path);
            adjust(config);
        };
        let board = match launcher {
            Some(launcher) => Harness::with_start(adjust, launcher, timings),
            None => Harness::with_config(adjust),
        };
        let environment = [
            format!("PATH={}", desktop_bin.path().display()),
            "WAYLAND_DISPLAY=wayland-0".to_owned(),
        ]
        .map(|line| shell_quote(&line))
        .join(" ");
        executable(
            server_bin.path(),
            "systemctl",
            &format!("printf '%s\\n' {environment}"),
        );
        executable(server_bin.path(), "systemd-run", "exit 0");
        executable(desktop_bin.path(), "alacritty", "exit 99");
        Self {
            board,
            runtime,
            server_bin,
            _desktop_bin: desktop_bin,
            work,
        }
    }

    pub(crate) fn sockets(&self) -> SocketDirectory {
        SocketDirectory::new(self.runtime.path().join("agent-board"))
    }

    pub(crate) fn directory(&self) -> PathBuf {
        fs::canonicalize(self.work.path()).expect("a canonical directory")
    }

    pub(crate) fn name(&self) -> SessionName {
        SessionNaming::from_directory(&self.directory())
            .candidates()
            .next()
            .expect("a name")
    }

    /// A `systemd-run` that runs `body` in place of the terminal command.
    pub(crate) fn systemd_run(&self, body: &str) {
        executable(self.server_bin.path(), "systemd-run", body);
    }

    async fn start(&self, body: &Value) -> common::Reply {
        self.board.post("/api/start", body).await
    }

    fn cage(&self) -> Value {
        json!({"directory": self.directory(), "location": "cage", "prompt": "hello"})
    }
}

fn executable(directory: &Path, name: &str, body: &str) {
    let path = directory.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("a script");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("an executable");
}

/// Stands in for the session host of `name`, answering every listing with its information.
fn serve_session_host(directory: &SocketDirectory, name: &SessionName) -> JoinHandle<()> {
    serve_listings(directory, name, vec![4240, 1], || None, Arc::default())
}

/// As [`serve_session_host`], with the processes the session host reports of itself and the id of a
/// resumed start it tells, and counting the answers in `answered`.
pub(crate) fn serve_listings(
    directory: &SocketDirectory,
    name: &SessionName,
    session_host_pids: Vec<u32>,
    resumed_start: impl Fn() -> Option<String> + Send + 'static,
    answered: Arc<AtomicUsize>,
) -> JoinHandle<()> {
    directory.ensure().expect("a control-socket directory");
    let listener =
        UnixListener::bind(directory.socket_path(name)).expect("a control socket is bound");
    let name = name.to_string();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            if protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                .await
                .is_err()
            {
                continue;
            }
            let info = SessionInfo {
                name: name.clone(),
                kind: SessionKind::Claude,
                location: SessionLocation::Cage,
                directory: "/work".to_owned(),
                program_pid: 4242,
                session_host_pids: session_host_pids.clone(),
                size: Size { cols: 80, rows: 24 },
                viewers: Vec::new(),
                size_owner: None,
                takes_deliveries: false,
                resumed_start: resumed_start(),
            };
            let _ = protocol::write_message(&mut stream, &Message::SessionInfo(info)).await;
            answered.fetch_add(1, Ordering::SeqCst);
        }
    })
}

#[tokio::test]
async fn a_started_session_is_named_and_recorded() {
    let desk = Desk::new(Duration::from_secs(5));
    let host = serve_session_host(&desk.sockets(), &desk.name());

    let reply = desk.start(&desk.cage()).await;
    host.abort();

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json(), json!({"name": desk.name().as_str()}));
    let events = desk.board.events();
    assert_eq!(events.len(), 1, "{events:?}");
    let mut event = events[0].clone();
    event.as_object_mut().expect("an event object").remove("at");
    assert_eq!(
        event,
        json!({
            "event": "session_started",
            "name": desk.name().as_str(),
            "location": "cage",
            "directory": desk.directory(),
            "mode": "auto",
            "prompt": "hello",
            "remote": "127.0.0.1",
        })
    );
}

#[tokio::test]
async fn a_session_that_ends_at_once_is_answered_with_its_output() {
    let desk = Desk::new(Duration::from_secs(5));
    let error_file = desk.sockets().error_path(&desk.name());
    let report = json!({
        "name": desk.name().as_str(),
        "time": "2026-12-19T10:00:00.000Z",
        "exit_code": 0,
        "output": "usage: claude-cage\n",
    });
    desk.systemd_run(&format!(
        "printf '%s' {} > {}",
        shell_quote(&report.to_string()),
        shell_quote(&error_file.to_string_lossy())
    ));

    let reply = desk.start(&desk.cage()).await;

    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        reply.json(),
        json!({
            "error": "the session ended at once with exit status 0",
            "output": "usage: claude-cage\n",
        })
    );
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn the_terminal_that_cannot_be_started_is_the_explanation() {
    let desk = Desk::new(Duration::from_secs(5));
    desk.systemd_run("echo 'Failed to start transient service unit' >&2\nexit 1");

    let reply = desk.start(&desk.cage()).await;

    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        reply.json(),
        json!({
            "error": "the terminal could not be started: Failed to start transient service unit",
        })
    );
}

#[tokio::test]
async fn a_server_without_a_launcher_cannot_start_sessions() {
    let desk = Desk::build(timings(Duration::from_secs(5)), None);

    let reply = desk.start(&desk.cage()).await;

    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        reply.error(),
        "the board server does not know where its launcher is"
    );
}

#[tokio::test]
async fn an_invalid_request_is_refused_before_anything_is_started() {
    let desk = Desk::new(Duration::from_secs(5));
    let marker = desk.runtime.path().join("spawned");
    desk.systemd_run(&format!("touch {}", shell_quote(&marker.to_string_lossy())));

    let reply = desk
        .start(&json!({"directory": desk.directory(), "location": "host", "mode": "auto"}))
        .await;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(reply.json(), json!({"error": "mode is only for a cage"}));
    assert!(!marker.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_board_is_answered_while_a_start_waits() {
    let desk = std::sync::Arc::new(Desk::new(Duration::from_millis(1500)));
    let starting = {
        let desk = std::sync::Arc::clone(&desk);
        tokio::spawn(async move { desk.start(&desk.cage()).await })
    };
    // The start waits for a session host that never comes.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let asked = Instant::now();
    let board = desk.board.get("/api/board").await;
    let answered = asked.elapsed();
    let started = starting.await.expect("the start finishes");

    assert_eq!(board.status, StatusCode::OK);
    assert!(answered < ANSWERED_WITHIN, "answered after {answered:?}");
    assert_eq!(started.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        started.error(),
        "the session's control socket did not appear within 1.5 seconds"
    );
}

const CAGE_MODES: [&str; 6] = [
    "auto",
    "default",
    "accept-edits",
    "plan",
    "dont-ask",
    "bypass",
];

#[tokio::test]
async fn the_start_signal_says_what_the_page_may_offer() {
    let desk = Desk::new(Duration::from_secs(5));

    let reply = desk.board.get("/api/start").await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({
            "available": true,
            "reason": null,
            "windowManager": "plain",
            "startNotice": null,
            "sessionOutput": null,
            "cageModes": CAGE_MODES,
            "defaultCageMode": "auto",
            "recentDirectories": [],
            "home": null,
        })
    );
}

#[tokio::test]
async fn the_start_signal_gives_the_reason_a_start_is_not_available() {
    let desk = Desk::build(timings(Duration::from_secs(5)), None);

    let reply = desk.board.get("/api/start").await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    let signal = reply.json();
    assert_eq!(signal["available"], json!(false));
    assert_eq!(
        signal["reason"],
        json!("the board server does not know where its launcher is")
    );
    assert_eq!(signal["windowManager"], Value::Null);
    assert_eq!(signal["startNotice"], Value::Null);
    assert_eq!(signal["cageModes"], json!(CAGE_MODES));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_start_signal_is_answered_while_a_start_waits() {
    let desk = std::sync::Arc::new(Desk::new(Duration::from_millis(1500)));
    let starting = {
        let desk = std::sync::Arc::clone(&desk);
        tokio::spawn(async move { desk.start(&desk.cage()).await })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;

    let asked = Instant::now();
    let signal = desk.board.get("/api/start").await;
    let answered = asked.elapsed();
    starting.await.expect("the start finishes");

    assert_eq!(signal.json()["available"], json!(true));
    assert!(answered < ANSWERED_WITHIN, "answered after {answered:?}");
}

#[tokio::test]
async fn a_started_session_is_remembered_as_a_recent_directory() {
    let desk = Desk::new(Duration::from_secs(5));
    let host = serve_session_host(&desk.sockets(), &desk.name());

    let reply = desk.start(&desk.cage()).await;
    host.abort();

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    let recent = json!([desk.directory()]);
    assert_eq!(
        desk.board.get("/api/start").await.json()["recentDirectories"],
        recent
    );
    let stored: Value = serde_json::from_str(
        &fs::read_to_string(desk.board.path("recent-directories.json")).expect("the file"),
    )
    .expect("JSON");
    assert_eq!(stored, json!({"directories": recent}));
}

#[tokio::test]
async fn a_start_that_failed_remembers_nothing() {
    let desk = Desk::new(Duration::from_secs(5));
    desk.systemd_run("exit 1");

    let reply = desk.start(&desk.cage()).await;

    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(!desk.board.path("recent-directories.json").exists());
}

#[tokio::test]
async fn a_start_is_not_failed_by_a_recent_directory_that_cannot_be_written() {
    common::capture_logs();
    let desk = Desk::new(Duration::from_secs(5));
    let host = serve_session_host(&desk.sockets(), &desk.name());
    fs::create_dir(desk.board.path("recent-directories.json")).expect("an obstacle");

    let reply = desk.start(&desk.cage()).await;
    host.abort();

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json(), json!({"name": desk.name().as_str()}));
    assert!(
        common::logged().contains(&format!(
            "cannot remember {} as a recent directory",
            desk.directory().display()
        )),
        "{}",
        common::logged()
    );
}
