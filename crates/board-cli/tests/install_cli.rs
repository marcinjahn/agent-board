//! `session-board install` as a process. It runs only in a cage and against a temporary home,
//! so it cannot touch the user's Claude setup or reach a board that is in use.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::process::Command;

use tempfile::TempDir;

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .expect("a free port")
        .local_addr()
        .expect("a bound address")
        .port()
}

#[test]
fn a_cage_is_refused_and_nothing_is_written() {
    let home = TempDir::new().expect("a temporary home");

    let output = Command::new(assert_cmd::cargo::cargo_bin!("session-board"))
        .arg("install")
        .env_clear()
        .env("AGENT_CAGE", "1")
        .env("HOME", home.path())
        .env("SESSION_BOARD_STATE", home.path().join("state"))
        .env("SESSION_BOARD_PORT", free_port().to_string())
        .env("SESSION_BOARD_RUNTIME_DIR", home.path().join("run"))
        .env("SESSION_BOARD_PROJECTS_DIR", home.path().join("projects"))
        .output()
        .expect("the binary runs");

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: install runs on the host, not inside a cage: it edits your Claude Code settings, \
         which a cage cannot change\n"
    );
    assert_eq!(output.stdout, b"");
    assert_eq!(
        fs::read_dir(home.path())
            .expect("the home is readable")
            .count(),
        0,
        "nothing appeared in the home"
    );
}
