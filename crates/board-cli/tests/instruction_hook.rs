//! The command line the install step writes for the instruction hook, run the way Claude Code runs
//! it: through `sh -c`, with `~` expanding to the home directory the checkout is in.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

/// The command the install step writes, with `{subcommand}` where the subcommand goes.
const HOOK_COMMAND: &str = "~/board/bin/session-board {subcommand} 2>/dev/null || true";

struct Home {
    dir: TempDir,
}

impl Home {
    /// A home directory holding a checkout of the board with the repository's shim.
    fn with_checkout() -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        let bin = dir.path().join("board/bin");
        fs::create_dir_all(&bin).expect("the bin directory");
        let shim = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/session-board");
        fs::copy(shim, bin.join("session-board")).expect("a copy of the shim");
        Self { dir }
    }

    fn with_binary(self) -> Self {
        let binary = self.dir.path().join("board/.bin");
        fs::create_dir(&binary).expect("the .bin directory");
        symlink(
            env!("CARGO_BIN_EXE_session-board"),
            binary.join("session-board"),
        )
        .expect("a link to the binary");
        self
    }

    fn run_hook(&self, subcommand: &str) -> Output {
        let scratch = self.dir.path().join("scratch");
        let line = HOOK_COMMAND.replace("{subcommand}", subcommand);
        Command::new("sh")
            .arg("-c")
            .arg(line)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", self.dir.path())
            .env("SESSION_BOARD_STATE", scratch.join("state"))
            .env("SESSION_BOARD_PORT", "1")
            .env("SESSION_BOARD_RUNTIME_DIR", scratch.join("runtime"))
            .env("SESSION_BOARD_PROJECTS_DIR", scratch.join("projects"))
            .stdin(Stdio::null())
            .output()
            .expect("the hook command runs")
    }
}

fn assert_quiet_success(output: &Output) {
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

#[test]
fn a_checkout_without_its_binary_ends_quietly_and_successfully() {
    let home = Home::with_checkout();

    assert_quiet_success(&home.run_hook("instruction"));
}

#[test]
fn a_binary_that_does_not_know_the_subcommand_ends_quietly_and_successfully() {
    let home = Home::with_checkout().with_binary();

    assert_quiet_success(&home.run_hook("instruction-from-a-later-release"));
}

#[test]
fn the_subcommand_on_an_empty_stdin_prints_nothing_and_succeeds() {
    let home = Home::with_checkout().with_binary();

    let output = home.run_hook("instruction");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
}
