//! A fake checkout with its own board server endpoint, and the `session-board` binary run inside
//! it through the checkout's `bin/session-board` shim, as sessions run it. Every board gets a free port, a state directory and a home directory of its own, so none of
//! them can reach a board that is in use.

#![allow(dead_code, reason = "each test file uses its own part of the harness")]
#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use assert_cmd::Command;
use tempfile::TempDir;

const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// What a run of the binary left behind.
#[derive(Debug)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

pub struct Board {
    checkout: TempDir,
    state: TempDir,
    home: TempDir,
    pub port: u16,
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
        }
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
            .env("SESSION_BOARD_REMIND_AFTER_SECONDS", "0");
        command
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
        self.sb(&["stop"]);
        let deadline = Instant::now() + STOP_TIMEOUT;
        while self.answers() && Instant::now() < deadline {
            sleep(Duration::from_millis(20));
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
