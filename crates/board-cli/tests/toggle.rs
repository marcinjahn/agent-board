//! The `toggle` command, run as the binary against stand-ins for everything on the desktop: the
//! window manager, the browser and the notifications. Nothing here reaches a real one.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{Board, Output};
use jiff::Timestamp;
use serde_json::{Value, json};
use tempfile::TempDir;

/// Programs the server's start and the stand-ins themselves need, and nothing else, so that a
/// real browser or window manager on the machine cannot be found.
const TOOLS: [&str; 7] = [
    "setsid", "pgrep", "dirname", "readlink", "cat", "touch", "rm",
];

const UMBRIEL: &str = "#!/bin/sh
dir=$(dirname \"$0\")
echo \"$*\" >>\"$dir/umbriel.log\"
[ \"$1 $2\" = 'msg window-set-primary-extent' ] && touch \"$dir/narrowed\"
if [ \"$1\" = windows ] && [ -f \"$dir/narrowed\" ]; then
  cat \"$dir/windows-narrowed.json\"
elif [ -f \"$dir/$1.json\" ]; then
  cat \"$dir/$1.json\"
fi
exit 0
";
const NOTIFY_SEND: &str = "#!/bin/sh
echo \"$1|$2\" >>\"$(dirname \"$0\")/notify.log\"
";
const BROWSER: &str = "#!/bin/sh
echo \"$*\" >>\"$(dirname \"$0\")/browser.log\"
";

/// A desktop of stand-ins, and a board that has no desktop but them.
struct Desktop {
    board: Board,
    stubs: TempDir,
    profiles: TempDir,
    terminal: Child,
}

impl Desktop {
    fn new() -> Self {
        let stubs = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a stub directory");
        script(stubs.path(), "umbriel", UMBRIEL);
        script(stubs.path(), "notify-send", NOTIFY_SEND);
        script(stubs.path(), "browser", BROWSER);
        for tool in TOOLS {
            symlink(on_path(tool), stubs.path().join(tool)).expect("a tool is linked");
        }
        let board = Board::new();
        symlink(board.systemctl_stand_in(), stubs.path().join("systemctl"))
            .expect("the service stand-in is linked");
        let desktop = Self {
            board,
            stubs,
            profiles: TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a profile directory"),
            terminal: Command::new("sleep")
                .arg("60")
                .spawn()
                .expect("a terminal process"),
        };
        desktop.umbriel_says(
            "workspaces",
            &json!([{"id": 1, "output": "DP-1", "focused": true}]),
        );
        desktop.umbriel_says("focused-window", &json!({"id": "w1"}));
        desktop.umbriel_says("config", &json!(8));
        desktop.umbriel_says(
            "outputs",
            &json!([{"name": "DP-1", "usable_area": {"width": 1928}}]),
        );
        desktop
    }

    fn umbriel_says(&self, subcommand: &str, reply: &Value) {
        fs::write(
            self.stubs.path().join(format!("{subcommand}.json")),
            reply.to_string(),
        )
        .expect("a reply is written");
    }

    /// The terminal of the session in view, as umbriel lists it, and the window that keeps the
    /// board's browser running, parked in a scratchpad that is never shown.
    fn terminal_window(&self, width: u32) -> Value {
        json!({
            "id": "w1", "pid": self.terminal.id(), "workspace": 1, "output": "DP-1",
            "scratchpad": "", "floating": false, "fullscreen": false, "maximized": false,
            "w": width, "app_id": "terminal", "title": "claude",
        })
    }

    fn keepalive_window() -> Value {
        json!({
            "id": "k1", "pid": 1, "workspace": null, "output": "DP-1", "scratchpad": "parked",
            "visible": false, "app_id": "session-board", "title": "Session board keep-alive - Zen",
        })
    }

    fn register_session(&self, sid: &str) {
        let at = Timestamp::from_second(Timestamp::now().as_second() + 5).expect("in range");
        let dir = self.board.state().join("sessions");
        fs::create_dir_all(&dir).expect("a sessions directory");
        let session = json!({
            "sid": sid,
            "registered_at": board_core::time::format_seconds(at),
            "terminal_pid": self.terminal.id(),
        });
        fs::write(dir.join(format!("{sid}.json")), session.to_string()).expect("a session");
    }

    fn note_path(&self, id: &str) -> PathBuf {
        self.board
            .state()
            .join("layouts")
            .join(format!("{id}.json"))
    }

    fn profile(&self) -> PathBuf {
        self.profiles.path().join("board")
    }

    fn toggle(&self, with_browser: bool) -> Output {
        let path = std::env::join_paths([self.stubs.path()]).expect("a path");
        let browser = self.stubs.path().join("browser");
        let profiles = self.profiles.path();
        let mut env = vec![
            ("PATH", path.to_str().expect("UTF-8")),
            ("SESSION_BOARD_PROFILES", profiles.to_str().expect("UTF-8")),
        ];
        if with_browser {
            env.push(("SESSION_BOARD_BROWSER", browser.to_str().expect("UTF-8")));
        }
        self.board.sb_with(&["toggle"], "", &env)
    }

    fn log(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.stubs.path().join(name))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// What was asked of the window manager, as opposed to what was looked up.
    fn umbriel_requests(&self) -> Vec<String> {
        self.log("umbriel.log")
            .into_iter()
            .filter(|call| call.starts_with("msg ") || call == "settle")
            .collect()
    }

    /// The browser is started in the background, so its calls arrive a moment later.
    fn browser_calls(&self, expected: usize) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.log("browser.log").len() < expected && Instant::now() < deadline {
            sleep(Duration::from_millis(20));
        }
        self.log("browser.log")
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.terminal.kill().ok();
        self.terminal.wait().ok();
    }
}

fn script(dir: &Path, name: &str, content: &str) {
    let path = dir.join(name);
    fs::write(&path, content).expect("a script is written");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("a script is runnable");
}

fn on_path(program: &str) -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").expect("a PATH"))
        .map(|dir| dir.join(program))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("{program} is on PATH"))
}

#[test]
fn toggle_narrows_the_terminal_and_opens_the_board_in_the_boards_own_browser() {
    let desktop = Desktop::new();
    desktop.register_session("s1");
    // The terminal is 960 pixels wide, half of the 1920 pixel strip, and 1440 once narrowed.
    desktop.umbriel_says(
        "windows",
        &json!([desktop.terminal_window(960), Desktop::keepalive_window()]),
    );
    let mut narrowed = desktop.terminal_window(1440);
    narrowed["maximized"] = json!(false);
    desktop.umbriel_says(
        "windows-narrowed",
        &json!([narrowed, Desktop::keepalive_window()]),
    );

    let output = desktop.toggle(true);

    assert!(output.success(), "{output:?}");
    assert_eq!(
        desktop.umbriel_requests(),
        [
            "msg window-focus w1",
            "msg window-set-primary-extent 0.75",
            "settle"
        ]
    );
    let note = fs::read_to_string(desktop.note_path("w1")).expect("a note");
    assert_eq!(note, "{\n  \"extent\": 0.5\n}\n");
    let profile = desktop.profile();
    let prefs = fs::read_to_string(profile.join("user.js")).expect("user.js");
    assert_eq!(prefs.lines().count(), 11);
    assert_eq!(
        fs::read_to_string(profile.join("keepalive.html")).expect("the keep-alive page"),
        "<!doctype html><meta charset=\"utf-8\"><title>Session board keep-alive</title>\n"
    );
    let launch = |url: &str| {
        format!(
            "--profile {} --name session-board --new-window {url}",
            profile.display()
        )
    };
    assert_eq!(
        desktop.browser_calls(2),
        [
            launch(&format!("file://{}/keepalive.html", profile.display())),
            launch(&format!("http://127.0.0.1:{}/#s1", desktop.board.port)),
        ]
    );
    assert_eq!(desktop.log("notify.log"), Vec::<String>::new());
    assert!(desktop.board.answers(), "the board server runs");
}

#[test]
fn toggle_closes_the_boards_and_gives_the_terminal_its_width_back() {
    let desktop = Desktop::new();
    desktop.register_session("s1");
    let board_window = json!({
        "id": "b1", "pid": 2, "workspace": 1, "output": "DP-1", "scratchpad": "",
        "maximized": false, "app_id": "session-board", "title": "Session board - Zen",
    });
    desktop.umbriel_says(
        "windows",
        &json!([
            desktop.terminal_window(1440),
            board_window,
            Desktop::keepalive_window()
        ]),
    );
    fs::create_dir_all(desktop.board.state().join("layouts")).expect("a layouts directory");
    fs::write(desktop.note_path("w1"), "{\n  \"extent\": 0.5\n}\n").expect("a note");
    fs::write(desktop.note_path("elsewhere"), "{\"extent\": 0.3}\n").expect("a note");

    let output = desktop.toggle(true);

    assert!(output.success(), "{output:?}");
    assert_eq!(
        desktop.umbriel_requests(),
        [
            "msg window-close b1",
            "msg window-focus w1",
            "msg window-set-primary-extent 0.5",
            "settle"
        ]
    );
    assert!(!desktop.note_path("w1").exists());
    assert!(desktop.note_path("elsewhere").exists());
    assert_eq!(desktop.browser_calls(0), Vec::<String>::new());
    assert!(
        !desktop.board.answers(),
        "no server is started to close a board"
    );
}

#[test]
fn toggle_without_a_session_in_view_says_so() {
    let desktop = Desktop::new();
    desktop.umbriel_says("windows", &json!([desktop.terminal_window(960)]));

    let output = desktop.toggle(true);

    assert!(output.success(), "{output:?}");
    assert_eq!(
        desktop.log("notify.log"),
        ["Session board|No Claude Code session in view has a board. Run /board in one."]
    );
    assert_eq!(desktop.umbriel_requests(), Vec::<String>::new());
    assert!(!desktop.board.answers());
}

#[test]
fn toggle_without_a_browser_says_so_and_fails() {
    let desktop = Desktop::new();
    desktop.register_session("s1");
    desktop.umbriel_says("windows", &json!([desktop.terminal_window(960)]));
    desktop.umbriel_says("windows-narrowed", &json!([desktop.terminal_window(1440)]));

    let output = desktop.toggle(false);

    assert_eq!(output.code, Some(1), "{output:?}");
    assert_eq!(output.stderr, "");
    assert_eq!(
        desktop.log("notify.log"),
        ["Session board|Zen browser not found. Set SESSION_BOARD_BROWSER."]
    );
    assert!(!desktop.profile().exists());
}

#[test]
fn toggle_fails_with_the_message_of_a_failing_window_manager() {
    let desktop = Desktop::new();
    script(desktop.stubs.path(), "umbriel", "#!/bin/sh\nexit 3\n");

    let output = desktop.toggle(true);

    assert_eq!(output.code, Some(1), "{output:?}");
    assert!(
        output.stderr.starts_with("session-board: `") && output.stderr.contains("failed"),
        "{output:?}"
    );
    assert_eq!(desktop.log("notify.log"), Vec::<String>::new());
}

#[test]
fn toggle_reports_a_board_server_that_does_not_start() {
    let desktop = Desktop::new();
    desktop.register_session("s1");
    desktop.umbriel_says("windows", &json!([desktop.terminal_window(960)]));
    desktop
        .board
        .service_fails_to_start("Job for board-test.service failed.");

    let output = desktop.toggle(true);

    assert_eq!(output.code, Some(1), "{output:?}");
    assert_eq!(
        desktop.log("notify.log"),
        [
            "Session board|The board server did not start: cannot start the board service \
          board-test.service: Job for board-test.service failed.; see `journalctl --user -u \
          board-test.service`"
        ]
    );
    assert_eq!(desktop.umbriel_requests(), Vec::<String>::new());
}
