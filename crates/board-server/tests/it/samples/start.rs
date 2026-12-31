//! The answers about starting a session, and the refusals, of which a start makes most.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{answered, check, relocate, serve_session_host, session_info, sessions};
use crate::common::{Harness, Reply};
use axum::http::StatusCode;
use board_core::config::Config;
use board_desktop::placement::Timings;
use board_desktop::terminal::shell_quote;
use board_server::StartTimings;
use board_session_host::protocol::{SessionInfo, SessionLocation};
use board_session_host::socket_dir::{SessionNaming, SocketDirectory};
use serde_json::{Value, json};
use tempfile::TempDir;

const LAUNCHER: &str = "/checkout/bin/agent-board";
const SESSION_HOST_PID: u32 = 4240;

/// A board that starts sessions through umbriel on a desktop of stand-ins whose only monitor is
/// powered off, so that a start gives a notice before and a warning after.
pub(super) struct StartDesk {
    pub(super) board: Harness,
    pub(super) sockets: SocketDirectory,
    server_bin: TempDir,
    desktop_bin: TempDir,
    /// Holds the directories that sessions are started in.
    work: TempDir,
    _runtime: TempDir,
}

impl StartDesk {
    pub(super) fn new() -> Self {
        Self::configured(|_| {})
    }

    /// As [`StartDesk::new`], with the server's configuration changed by `adjust`.
    pub(super) fn configured(adjust: impl FnOnce(&mut Config)) -> Self {
        let directory = || tempfile::tempdir().expect("a temporary directory");
        let (runtime, server_bin, desktop_bin, work) =
            (directory(), directory(), directory(), directory());
        let sockets = runtime.path().join("agent-board");
        let timings = StartTimings {
            placement: Timings {
                appear: Duration::from_secs(5),
                poll: Duration::from_millis(10),
                ..Timings::default()
            },
            settle: Duration::from_millis(100),
            ..StartTimings::default()
        };
        let board = Harness::with_start(
            |config| {
                config.control_sockets = Some(sockets.clone());
                config.search_path = Some(server_bin.path().as_os_str().to_owned());
                config.start.session_output = Some("DP-1".to_owned());
                config.start.home = Some(PathBuf::from(super::HOME));
                adjust(config);
            },
            LAUNCHER,
            timings,
        )
        .reading_titles_every(Duration::from_millis(20));
        let environment = [
            format!("PATH={}", desktop_bin.path().display()),
            "WAYLAND_DISPLAY=wayland-0".to_owned(),
            "UMBRIEL_SOCKET=/run/umbriel".to_owned(),
        ]
        .map(|line| shell_quote(&line))
        .join(" ");
        executable(
            server_bin.path(),
            "systemctl",
            &format!("printf '%s\\n' {environment}"),
        );
        executable(server_bin.path(), "systemd-run", "exit 0");
        executable(server_bin.path(), "claude-cage", "exit 99");
        executable(desktop_bin.path(), "alacritty", "exit 99");
        executable(desktop_bin.path(), "umbriel", &umbriel(desktop_bin.path()));
        Self {
            board,
            sockets: SocketDirectory::new(sockets),
            server_bin,
            desktop_bin,
            work,
            _runtime: runtime,
        }
    }

    /// Where the started sessions' directories are.
    pub(super) fn work(&self) -> PathBuf {
        fs::canonicalize(self.work.path()).expect("a canonical directory")
    }

    /// Starts a session in the new directory `name`, with a stand-in for its session host.
    pub(super) async fn start(&self, name: &str, location: SessionLocation) -> Reply {
        self.start_opening(name, location, None).await
    }

    /// As [`StartDesk::start`], where the request says that the session gets no window.
    pub(super) async fn start_without_window(
        &self,
        name: &str,
        location: SessionLocation,
    ) -> Reply {
        self.start_opening(name, location, Some(false)).await
    }

    async fn start_opening(
        &self,
        name: &str,
        location: SessionLocation,
        window: Option<bool>,
    ) -> Reply {
        let session = self.session_in(name);
        let _host = serve_session_host(
            &self.sockets,
            SessionInfo {
                session_host_pids: vec![SESSION_HOST_PID, 1],
                ..session_info(&session, location)
            },
        );
        let _ = fs::remove_file(self.desktop_bin.path().join("spawned"));
        self.request(name, location, window).await
    }

    /// Makes the directory `name` and returns the name of a session that starts there.
    fn session_in(&self, name: &str) -> String {
        let directory = self.work().join(name);
        fs::create_dir(&directory).expect("a directory to start in");
        let naming = SessionNaming::from_directory(&directory);
        naming.candidates().next().expect("a name").to_string()
    }

    async fn request(&self, name: &str, location: SessionLocation, window: Option<bool>) -> Reply {
        let body = json!({
            "directory": self.work().join(name),
            "location": location,
            "prompt": "hello",
            "window": window,
        });
        self.board.post("/api/start", &body).await
    }
}

fn executable(directory: &Path, name: &str, body: &str) {
    let path = directory.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("a script");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("an executable");
}

/// A umbriel whose only monitor is powered off: the window of what it spawns gets no workspace.
fn umbriel(directory: &Path) -> String {
    let spawned = shell_quote(&directory.join("spawned").to_string_lossy());
    let output = json!([{
        "name": "DP-1",
        "config_name": "Example Monitor",
        "enabled": true,
        "powered": false,
        "focused": true,
        "active_workspace": "1",
    }]);
    let window = json!([{"id": "w1", "pid": SESSION_HOST_PID}]);
    format!(
        "case \"$1\" in\n\
         outputs) echo '{output}' ;;\n\
         windows) if [ -e {spawned} ]; then echo '{window}'; else echo '[]'; fi ;;\n\
         workspaces) echo '[]' ;;\n\
         msg) : > {spawned} ;;\n\
         *) echo 'error: no focused window' >&2; exit 1 ;;\n\
         esac"
    )
}

#[tokio::test]
async fn start() {
    let desk = StartDesk::new();
    let started = answered(&desk.start("app", SessionLocation::Cage).await);
    check("started.ts", "StartedReply", &started);

    let mut sample = answered(&desk.board.get("/api/start").await);
    relocate(&mut sample, "/recentDirectories/0", &desk.work());
    check("start.ts", "StartReply", &sample);
}

#[tokio::test]
async fn start_with_the_window_switched_off() {
    let desk = StartDesk::configured(|config| config.start.open_window = false);
    let sample = answered(&desk.board.get("/api/start").await);
    check("start-without-window.ts", "StartReply", &sample);
}

#[tokio::test]
async fn start_unavailable() {
    let sample = answered(&Harness::new().get("/api/start").await);
    check("start-unavailable.ts", "StartReply", &sample);
}

#[tokio::test]
async fn directories() {
    let desk = StartDesk::new();
    let app = desk.work().join("app");
    for name in ["api", "web"] {
        fs::create_dir_all(app.join(name)).expect("a directory");
    }

    let path = format!("/api/directories?path={}", app.display());
    let mut sample = answered(&desk.board.get(&path).await);

    relocate(&mut sample, "/path", &desk.work());
    relocate(&mut sample, "/parent", &desk.work());
    check("directories.ts", "DirectoriesReply", &sample);
}

/// No refusal has both what a session had printed and the session that registered, so the file
/// lists one of each kind.
#[tokio::test]
async fn refusals() {
    let desk = StartDesk::new();
    let plain = desk.board.post("/api/start", &json!({})).await;
    assert_eq!(plain.status, StatusCode::BAD_REQUEST, "{}", plain.text());

    let session = desk.session_in("app");
    desk.sockets.ensure().expect("a control-socket directory");
    let error_file = desk
        .sockets
        .error_path(&session.parse().expect("a session name"));
    let report = json!({
        "name": session,
        "time": "2026-12-19T10:00:00.000Z",
        "exit_code": 0,
        "output": "usage: claude-cage\n",
    });
    let report = shell_quote(&report.to_string());
    let error_file = shell_quote(&error_file.to_string_lossy());
    let print = format!("printf '%s' {report} > {error_file}");
    executable(desk.server_bin.path(), "systemd-run", &print);
    let umbriel = format!(
        "[ \"$1\" = msg ] && {print}\n{}",
        umbriel(desk.desktop_bin.path())
    );
    executable(desk.desktop_bin.path(), "umbriel", &umbriel);
    let ended = desk.request("app", SessionLocation::Cage, None).await;
    assert_eq!(
        ended.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        ended.text()
    );

    let sample = Value::from(vec![
        plain.json(),
        ended.json(),
        sessions::registered().await,
    ]);
    check("refusal.ts", "Refusal[]", &sample);
}
