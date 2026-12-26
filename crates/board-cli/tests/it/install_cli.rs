//! `agent-board install` as a process. It runs only against a temporary home, and in a cage or with a
//! stand-in for `systemctl` alone on its path, so it cannot touch the user's Claude setup or reach a
//! board that is in use.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::{PermissionsExt as _, symlink};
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

    let output = Command::new(assert_cmd::cargo::cargo_bin!("agent-board"))
        .arg("install")
        .env_clear()
        .env("AGENT_CAGE", "1")
        .env("HOME", home.path())
        .env("AGENT_BOARD_STATE", home.path().join("state"))
        .env("AGENT_BOARD_PORT", free_port().to_string())
        .env("AGENT_BOARD_RUNTIME_DIR", home.path().join("run"))
        .env("AGENT_BOARD_PROJECTS_DIR", home.path().join("projects"))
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

#[test]
fn the_old_path_of_the_binary_starts_an_install_that_finds_the_checkout() {
    let root = TempDir::new().expect("a temporary directory");
    let home = root.path().join("home");
    let checkout = root.path().join("checkout");
    let tools = root.path().join("tools");
    for directory in [
        home.join(".claude"),
        checkout.join(".bin"),
        checkout.join("bin"),
        checkout.join("crates/board-cli"),
        tools.clone(),
    ] {
        fs::create_dir_all(directory).expect("a directory");
    }
    fs::write(checkout.join("Cargo.toml"), "").expect("a manifest");
    fs::write(checkout.join("bin/agent-board"), "").expect("a launcher");
    fs::copy(
        assert_cmd::cargo::cargo_bin!("agent-board"),
        checkout.join(".bin/agent-board"),
    )
    .expect("the installed binary");
    let old_path = checkout.join(".bin/session-board");
    symlink("agent-board", &old_path).expect("the old path");
    // The first thing a run does once it has found its checkout is to ask systemd.
    let systemctl = tools.join("systemctl");
    fs::write(
        &systemctl,
        "#!/bin/sh\necho 'no systemd here' >&2\nexit 1\n",
    )
    .expect("a stand-in");
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).expect("a program");

    let output = Command::new(&old_path)
        .arg("install")
        .env_clear()
        .env("PATH", &tools)
        .env("HOME", &home)
        .env("AGENT_BOARD_STATE", root.path().join("state"))
        .env("AGENT_BOARD_PORT", free_port().to_string())
        .env("AGENT_BOARD_RUNTIME_DIR", root.path().join("run"))
        .env("AGENT_BOARD_PROJECTS_DIR", root.path().join("projects"))
        .output()
        .expect("the binary runs");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.starts_with("error: systemd user services are not available (no systemd here)"),
        "{stderr}"
    );
    assert_eq!(
        fs::read_dir(home.join(".claude"))
            .expect("the home is readable")
            .count(),
        0,
        "nothing appeared in the home"
    );
}
