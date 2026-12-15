//! A fake checkout with its own board server endpoint, and the `session-board` binary run inside
//! it through the checkout's `bin/session-board` shim, as sessions run it. Every board gets a free
//! port, a state directory and a home directory of its own, so none of them can reach a board
//! that is in use.
//!
//! A board made with [`Board::serving`] runs the server itself, as the binary's `serve` command,
//! and is driven over HTTP and through the CLI, as the page and the sessions drive it.

#![allow(dead_code, reason = "each test file uses its own part of the harness")]
#![allow(
    unused_imports,
    reason = "each test file uses its own part of the harness"
)]
#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod cli;
mod fixtures;
mod http;
mod watcher;

use std::cell::RefCell;
use std::fs::{self, File, OpenOptions};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use assert_cmd::Command;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::json;
use tempfile::TempDir;
use ureq::Agent;

pub use fixtures::{pull_url, wait_until};
pub use watcher::Watcher;

pub const DEPLOY_OWNER: &str = "acmegroup";
pub const START_TIMEOUT: Duration = Duration::from_secs(5);
/// Far longer than a watcher takes to report: the server answers its held request at once.
pub const REPORT_TIMEOUT: Duration = Duration::from_secs(6);
/// Long enough for a watcher to have asked the server, and to have ended if it had a reason to.
pub const IDLE: Duration = Duration::from_secs(2);
/// What "at once" may take on a busy machine: far less than any wait, pause or poll it is told from.
pub const AT_ONCE: Duration = Duration::from_secs(2);
/// How long a session that was woken with an input has to confirm it before it is woken again,
/// unless a test sets its own: short, so that tests of repeated reports need not wait long.
pub const REDELIVER_SECONDS: &str = "1";
/// A time to confirm that no test outlasts.
pub const NEVER_REDELIVER_SECONDS: &str = "3600";

const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(20);

/// What a run of the binary left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    /// The output of a run that ended with `code`, wrote `stdout` and no error.
    pub fn of(code: i32, stdout: &str) -> Self {
        Self {
            code: Some(code),
            stdout: stdout.to_owned(),
            stderr: String::new(),
        }
    }

    /// Everything the run left, for a snapshot.
    pub fn text(&self, board: &Board) -> String {
        board.redact(&format!(
            "status: {:?}\n--- stdout\n{}--- stderr\n{}",
            self.code, self.stdout, self.stderr
        ))
    }
}

pub struct Board {
    checkout: TempDir,
    state: TempDir,
    home: TempDir,
    pub port: u16,
    /// Set on top of the defaults of every run of the binary, the server included.
    extra_env: Vec<(String, String)>,
    /// Whether the board runs its server itself, rather than leaving it to `sb start`.
    serving: bool,
    server: RefCell<Option<Child>>,
    /// Held for the rest of the test, which is what keeps the sessions running.
    lifelines: RefCell<Vec<File>>,
    agent: Agent,
}

impl Board {
    /// A checkout with the board server's entry path, `bin/board-server`.
    pub fn new() -> Self {
        let board = Self::without_board_server();
        copy_from_workspace("bin/board-server", &board.checkout.path().join("bin"));
        board
    }

    /// A checkout in which `bin/board-server` is missing.
    pub fn without_board_server() -> Self {
        let checkout = temp_dir();
        let root = checkout.path();
        fs::create_dir(root.join(".bin")).expect("the .bin directory");
        fs::create_dir(root.join("bin")).expect("the bin directory");
        let binary = assert_cmd::cargo::cargo_bin!("session-board");
        let link = root.join(".bin/session-board");
        if fs::hard_link(binary, &link).is_err() {
            fs::copy(binary, &link).expect("a copy of the binary");
        }
        copy_from_workspace("bin/session-board", &root.join("bin"));
        Self {
            checkout,
            state: temp_dir(),
            home: temp_dir(),
            port: free_port(),
            extra_env: Vec::new(),
            serving: false,
            server: RefCell::new(None),
            lifelines: RefCell::new(Vec::new()),
            agent: http::agent(),
        }
    }

    /// A board that runs its own server, with nothing to start one else: no `bin/board-server`.
    pub fn serving() -> Self {
        Self::serving_with(&[])
    }

    /// A serving board whose server and every run of the binary have `env` on top of the
    /// defaults of a deploy hub test. A later pair for the same name wins.
    pub fn serving_with(env: &[(&str, &str)]) -> Self {
        let mut board = Self::without_board_server();
        board.serving = true;
        board.extra_env = [
            ("SESSION_BOARD_DEPLOY_OWNERS", DEPLOY_OWNER),
            ("SESSION_BOARD_REDELIVER_AFTER_SECONDS", REDELIVER_SECONDS),
        ]
        .iter()
        .chain(env)
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        board.start_serving();
        board
    }

    pub fn checkout(&self) -> &Path {
        self.checkout.path()
    }

    pub fn state(&self) -> &Path {
        self.state.path()
    }

    pub fn home(&self) -> &Path {
        self.home.path()
    }

    /// The checkout's `bin/session-board`, which every run of the binary goes through.
    pub fn entry(&self) -> PathBuf {
        self.checkout().join("bin/session-board")
    }

    pub fn state_file(&self, name: &str) -> PathBuf {
        self.state().join(name)
    }

    pub fn sb(&self, args: &[&str]) -> Output {
        self.sb_with(args, "", &[])
    }

    /// Runs the binary with the given standard input and extra environment variables on top of
    /// the board's own. Nothing else of the test's environment but `PATH` reaches it.
    pub fn sb_with(&self, args: &[&str], stdin: &str, extra_env: &[(&str, &str)]) -> Output {
        let mut command = Command::from_std(self.command(args));
        command
            .envs(extra_env.iter().copied())
            .write_stdin(stdin)
            .timeout(Duration::from_secs(60));
        let output = command.output().expect("the binary runs");
        Output {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("UTF-8 on stdout"),
            stderr: String::from_utf8(output.stderr).expect("UTF-8 on stderr"),
        }
    }

    /// The binary with the board's environment, for a test that runs it in the background.
    pub fn command(&self, args: &[&str]) -> std::process::Command {
        let mut command = std::process::Command::new(self.entry());
        command
            .args(args)
            .env_clear()
            .envs(std::env::var_os("PATH").map(|path| ("PATH", path)))
            .env("HOME", self.home())
            .env("SESSION_BOARD_STATE", self.state())
            .env("SESSION_BOARD_PORT", self.port.to_string())
            .env("SESSION_BOARD_LIFELINE", "off")
            .env("SESSION_BOARD_REMIND_AFTER_SECONDS", "0")
            .envs(self.extra_env.iter().map(|(name, value)| (name, value)));
        command
    }

    /// Starts the board's own server and waits until it answers, which a restart after
    /// [`Board::stop_serving`] does with the state the first one left.
    pub fn start_serving(&self) {
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.state_file("server.log"))
            .expect("the server log");
        let child = self
            .command(&["serve"])
            .stdin(Stdio::null())
            .stdout(log.try_clone().expect("a second handle of the log"))
            .stderr(log)
            .spawn()
            .expect("the server starts");
        *self.server.borrow_mut() = Some(child);
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if self.is_healthy() {
                return;
            }
            let ended = self
                .server
                .borrow_mut()
                .as_mut()
                .and_then(|server| server.try_wait().expect("the server's status"));
            if ended.is_some() || Instant::now() >= deadline {
                self.kill_server();
                panic!("the board server did not start: {}", self.server_log());
            }
            sleep(POLL);
        }
    }

    /// Ends the board's own server with SIGTERM, as a session's machine does, and waits for it.
    pub fn stop_serving(&self) {
        let Some(mut server) = self.server.borrow_mut().take() else {
            return;
        };
        let _ = kill_process(Pid::from_child(&server), Signal::TERM);
        let deadline = Instant::now() + START_TIMEOUT;
        while server.try_wait().expect("the server's status").is_none() {
            if Instant::now() >= deadline {
                let _ = server.kill();
                let _ = server.wait();
                return;
            }
            sleep(POLL);
        }
    }

    /// Puts `bin/board-server` into the checkout, for a test of what starts the server.
    pub fn add_board_server_entry(&self) {
        copy_from_workspace("bin/board-server", &self.checkout().join("bin"));
    }

    /// What the server wrote while it ran, empty if it never did.
    pub fn server_log(&self) -> String {
        fs::read_to_string(self.state_file("server.log")).unwrap_or_default()
    }

    fn is_healthy(&self) -> bool {
        matches!(
            self.request("GET", "/health", &[], ""),
            Ok((200, text)) if serde_json::from_str(&text).ok() == Some(json!({"service": "session-board"}))
        )
    }

    fn kill_server(&self) {
        if let Some(mut server) = self.server.borrow_mut().take() {
            let _ = server.kill();
            let _ = server.wait();
        }
    }

    pub fn start_server(&self) {
        let output = self.sb(&["start"]);
        assert!(output.success(), "the server starts: {output:?}");
    }

    /// Whether anything accepts connections on the board's port.
    pub fn answers(&self) -> bool {
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok()
    }

    /// Replaces what differs from run to run with fixed placeholders.
    pub fn redact(&self, text: &str) -> String {
        text.replace(&path_text(self.checkout()), "[checkout]")
            .replace(&path_text(self.state()), "[state]")
            .replace(&path_text(self.home()), "[home]")
            .replace(&self.port.to_string(), "[port]")
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        // The server is stopped through the binary that started it. Nothing is left running
        // once the port no longer accepts connections.
        if self.serving {
            self.stop_serving();
            return;
        }
        self.sb(&["stop"]);
        let deadline = Instant::now() + STOP_TIMEOUT;
        while self.answers() && Instant::now() < deadline {
            sleep(POLL);
        }
    }
}

fn path_text(path: &Path) -> String {
    path.to_str().expect("a UTF-8 path").to_owned()
}

/// Under the target directory, so that the binary can be hard-linked into it.
fn temp_dir() -> TempDir {
    TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a temporary directory")
}

fn copy_from_workspace(relative: &str, into: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    let name = source.file_name().expect("a file name");
    fs::copy(&source, into.join(name)).expect("a copy of the workspace file");
}

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .expect("a free port")
        .local_addr()
        .expect("a bound address")
        .port()
}
