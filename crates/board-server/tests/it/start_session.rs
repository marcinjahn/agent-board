//! Starting a session from the page, with stand-ins for the user manager, `systemd-run` and the
//! session host.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::common::desktop::{Desktop, LAUNCHER, timings};
use crate::common::{self, Harness};
use axum::http::StatusCode;
use board_core::config::{Config, WindowManager};
use board_desktop::terminal::shell_quote;
use board_server::StartTimings;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use serde_json::{Value, json};
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

/// How long the board may take to answer while a start is under way.
const ANSWERED_WITHIN: Duration = Duration::from_secs(1);

/// A board that starts sessions through the plain integration on a desktop of stand-ins.
pub(crate) struct Desk {
    pub(crate) board: Harness,
    desktop: Desktop,
}

impl Deref for Desk {
    type Target = Desktop;

    fn deref(&self) -> &Desktop {
        &self.desktop
    }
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
        let desktop = Desktop::new();
        let on_desktop = desktop.configuration();
        let adjust = |config: &mut Config| {
            on_desktop(config);
            adjust(config);
        };
        let board = match launcher {
            Some(launcher) => Harness::with_start(adjust, launcher, timings),
            None => Harness::with_config(adjust),
        };
        Self { board, desktop }
    }

    async fn start(&self, body: &Value) -> common::Reply {
        self.board.post("/api/start", body).await
    }

    fn cage(&self) -> Value {
        json!({"directory": self.directory(), "location": "cage", "prompt": "hello"})
    }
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

    let reply = desk
        .start(&json!({"directory": desk.directory(), "location": "host", "window": "no"}))
        .await;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        reply.json(),
        json!({"error": "window must be true or false"})
    );
    assert!(!marker.exists());
}

/// A desk whose setting for the window is `open_window`, with `window_manager` configured.
fn desk_opening(open_window: bool, window_manager: Option<WindowManager>) -> Desk {
    Desk::configured(timings(Duration::from_secs(5)), Some(LAUNCHER), |config| {
        config.start.open_window = open_window;
        config.start.window_manager = window_manager;
    })
}

#[tokio::test]
async fn a_start_without_a_window_is_one_unit_and_asks_nothing_of_a_desktop() {
    for (open_window, window, window_manager) in [
        (true, json!(false), None),
        (false, Value::Null, None),
        (false, Value::Null, Some(WindowManager::Umbriel)),
    ] {
        for (location, program_words) in [
            ("host", "'--'"),
            ("cage", "'--' '--mode' 'auto' '--mount-cwd'"),
        ] {
            let desk = desk_opening(open_window, window_manager);
            desk.record_calls();
            let host = serve_session_host(&desk.sockets(), &desk.name());
            let (name, directory) = (desk.name(), desk.directory());

            let reply = desk
                .start(&json!({"directory": directory, "location": location, "window": window}))
                .await;
            let board = desk.board.get("/api/board").await.json();
            host.abort();

            assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
            assert_eq!(reply.json(), json!({"name": name.as_str()}));
            let calls = desk.calls();
            assert_eq!(calls.len(), 1, "{calls:?}");
            let (command, arguments) = calls[0].split_last().expect("a call");
            assert_eq!(
                arguments,
                [
                    "systemd-run",
                    "--user",
                    "--collect",
                    "--quiet",
                    "--expand-environment=no",
                    "--description=Agent board: session without a window",
                    "--",
                    "/bin/sh",
                    "-c",
                ]
            );
            let expected = format!(
                "'{LAUNCHER}' 'launch' '--{location}' '--name' '{name}' '--cwd' '{}' \
                 '--no-terminal' {program_words}",
                directory.display()
            );
            assert_eq!(*command, expected);
            assert_eq!(board["starting"][0]["withoutWindow"], json!(true));
            assert_eq!(board["starting"][0].get("windowNotice"), None);
        }
    }
}

#[tokio::test]
async fn a_pause_of_one_session_tag_neither_asks_nor_counts_a_starting_session() {
    let desk = Desk::new(Duration::from_secs(5));
    let answered = Arc::new(AtomicUsize::new(0));
    let host = serve_listings(
        &desk.sockets(),
        &desk.name(),
        vec![4240, 1],
        || None,
        Arc::clone(&answered),
    );
    let started = desk.start(&desk.cage()).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text());
    let asked_by_the_start = answered.load(Ordering::SeqCst);

    let tagged = json!({"force": false, "tag": "teal"});
    let reply = desk.board.post("/api/pauses", &tagged).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["leftAlone"]["starting"], 0);
    assert_eq!(answered.load(Ordering::SeqCst), asked_by_the_start);

    let reply = desk
        .board
        .post("/api/pauses", &json!({"force": false}))
        .await;
    host.abort();

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["leftAlone"]["starting"], 1);
    assert!(answered.load(Ordering::SeqCst) > asked_by_the_start);
}

#[tokio::test]
async fn a_request_for_a_window_opens_one_with_the_setting_off() {
    let desk = desk_opening(false, None);
    desk.record_calls();
    let host = serve_session_host(&desk.sockets(), &desk.name());

    let reply = desk
        .start(&json!({"directory": desk.directory(), "location": "host", "window": true}))
        .await;
    let board = desk.board.get("/api/board").await.json();
    host.abort();

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    let calls = desk.calls();
    let programs: Vec<&str> = calls.iter().map(|call| call[0].as_str()).collect();
    assert_eq!(programs, ["systemctl", "systemd-run"]);
    let command = calls[1].last().expect("a command");
    assert!(command.starts_with("alacritty "), "{command}");
    assert!(!command.contains("--no-terminal"), "{command}");
    assert_eq!(board["starting"][0].get("withoutWindow"), None);
}

#[tokio::test]
async fn without_a_desktop_only_a_start_without_a_window_is_available() {
    let desk = desk_opening(false, None);
    desk.systemctl("echo PATH=/nowhere");
    let host = serve_session_host(&desk.sockets(), &desk.name());

    let signal = desk.board.get("/api/start").await.json();
    let reply = desk.start(&desk.cage()).await;
    host.abort();

    assert_eq!(signal["available"], json!(false));
    assert_eq!(
        signal["reason"],
        json!(
            "no desktop session is reachable: the user manager's environment has neither \
             WAYLAND_DISPLAY nor DISPLAY"
        )
    );
    assert_eq!(signal["openWindow"], json!(false));
    assert_eq!(
        signal["withoutWindow"],
        json!({"available": true, "reason": null})
    );
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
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
            "openWindow": true,
            "withoutWindow": {"available": true, "reason": null},
            "sessionOutput": null,
            "locations": ["cage", "host"],
            "cageModes": CAGE_MODES,
            "defaultCageMode": "auto",
            "recentDirectories": [],
            "home": null,
        })
    );
}

#[tokio::test]
async fn without_claude_cage_the_host_alone_is_offered_and_a_cage_session_is_refused() {
    let desk = Desk::new(Duration::from_secs(5));
    desk.remove_claude_cage();

    let signal = desk.board.get("/api/start").await;
    let refused = desk.start(&desk.cage()).await;

    assert_eq!(signal.json()["locations"], json!(["host"]));
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        refused.text().contains("claude-cage of agent-cage"),
        "{}",
        refused.text()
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
    assert_eq!(
        signal["withoutWindow"],
        json!({
            "available": false,
            "reason": "the board server does not know where its launcher is",
        })
    );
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
