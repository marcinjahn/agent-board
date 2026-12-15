//! `bin/board-server`, the shell shim that starts the installed binary's `serve` subcommand. Each
//! test runs a copy of the shim inside a fake checkout, so none of them depends on a build.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

/// Prints the PID of the process it runs as, then its arguments.
const STAND_IN: &str = "#!/bin/sh\necho \"$$ $*\"\n";

struct FakeCheckout {
    dir: TempDir,
}

impl FakeCheckout {
    fn new() -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        fs::create_dir(dir.path().join("bin")).expect("the bin directory");
        let shim = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/board-server");
        fs::copy(shim, dir.path().join("bin/board-server")).expect("a copy of the shim");
        Self { dir }
    }

    fn with_binary(self) -> Self {
        let binary = self.dir.path().join(".bin/session-board");
        fs::create_dir(binary.parent().expect("the .bin directory")).expect("the .bin directory");
        fs::write(&binary, STAND_IN).expect("the stand-in binary");
        fs::set_permissions(&binary, Permissions::from_mode(0o755)).expect("an executable file");
        self
    }

    fn shim(&self) -> PathBuf {
        self.dir.path().join("bin/board-server")
    }
}

fn run(shim: &Path, args: &[&str]) -> Output {
    Command::new(shim)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("the shim runs")
}

#[test]
fn a_missing_binary_is_reported_on_stderr() {
    let checkout = FakeCheckout::new();

    let output = run(&checkout.shim(), &[]);

    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    let root = checkout
        .dir
        .path()
        .canonicalize()
        .expect("the checkout path");
    let expected = format!(
        "board-server: {root}/.bin/session-board is missing; run the install step described in {root}/README.md\n",
        root = root.display(),
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
}

#[test]
fn a_binary_that_is_not_executable_counts_as_missing() {
    let checkout = FakeCheckout::new().with_binary();
    let binary = checkout.dir.path().join(".bin/session-board");
    fs::set_permissions(binary, Permissions::from_mode(0o644)).expect("a plain file");

    let output = run(&checkout.shim(), &[]);

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("is missing"));
}

#[test]
fn the_binary_is_executed_in_place_of_the_shim_with_serve_and_the_arguments() {
    let checkout = FakeCheckout::new().with_binary();
    let child = Command::new(checkout.shim())
        .args(["--flag", "value"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the shim runs");
    let shim_pid = child.id();

    let output = child.wait_with_output().expect("the shim exits");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{shim_pid} serve --flag value\n"),
    );
}

#[test]
fn the_binary_is_found_through_a_symlinked_directory() {
    let checkout = FakeCheckout::new().with_binary();
    let links = TempDir::new().expect("a temporary directory");
    let link = links.path().join("link");
    symlink(checkout.dir.path(), &link).expect("a symlink to the checkout");

    let output = run(&link.join("bin/board-server"), &[]);

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).ends_with(" serve\n"));
}

#[test]
fn the_binary_is_found_through_a_symlinked_shim() {
    let checkout = FakeCheckout::new().with_binary();
    let links = TempDir::new().expect("a temporary directory");
    let link = links.path().join("board-server");
    symlink(checkout.shim(), &link).expect("a symlink to the shim");

    let output = run(&link, &[]);

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).ends_with(" serve\n"));
}
