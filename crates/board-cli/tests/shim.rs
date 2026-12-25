//! `bin/agent-board`, the shell shim that runs the installed binary. Each test runs a copy of the
//! shim inside a fake checkout, so none of them depends on a build.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

/// Prints the PID of the process it runs as and a colon, then each argument in brackets.
const STAND_IN: &str =
    "#!/bin/sh\nprintf '%s:' \"$$\"\nfor arg in \"$@\"; do printf ' [%s]' \"$arg\"; done\necho\n";

const SHIM_NAME: &str = "agent-board";
/// The command's name from before the board was renamed.
const OLD_SHIM_NAME: &str = "session-board";

/// What the stand-in binary prints after its PID when the shim is run with `args`.
fn printed_arguments(args: &[&str]) -> String {
    let bracketed: String = args.iter().map(|arg| [" [", arg, "]"].concat()).collect();
    format!("{bracketed}\n")
}

struct FakeCheckout {
    dir: TempDir,
}

impl FakeCheckout {
    fn new() -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        fs::create_dir(dir.path().join("bin")).expect("the bin directory");
        let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin");
        for name in [SHIM_NAME, OLD_SHIM_NAME] {
            fs::copy(sources.join(name), dir.path().join("bin").join(name))
                .expect("a copy of a shim");
        }
        Self { dir }
    }

    fn with_binary(self) -> Self {
        let binary = self.binary();
        fs::create_dir(binary.parent().expect("the .bin directory")).expect("the .bin directory");
        fs::write(&binary, STAND_IN).expect("the stand-in binary");
        fs::set_permissions(&binary, Permissions::from_mode(0o755)).expect("an executable file");
        self
    }

    fn binary(&self) -> PathBuf {
        self.dir.path().join(".bin/agent-board")
    }

    fn shim(&self) -> PathBuf {
        self.dir.path().join("bin").join(SHIM_NAME)
    }

    fn old_shim(&self) -> PathBuf {
        self.dir.path().join("bin").join(OLD_SHIM_NAME)
    }
}

fn run(shim: &Path, args: &[&str]) -> Output {
    Command::new(shim)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("the shim runs")
}

/// The PID the stand-in binary printed and what followed it.
fn printed_by_stand_in(output: &Output) -> (String, String) {
    let text = String::from_utf8_lossy(&output.stdout);
    let (pid, rest) = text.split_once(':').expect("a PID and a colon");
    (pid.to_owned(), rest.to_owned())
}

#[test]
fn a_missing_binary_is_reported_on_stderr() {
    let checkout = FakeCheckout::new();

    let output = run(&checkout.shim(), &[]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    let root = checkout
        .dir
        .path()
        .canonicalize()
        .expect("the checkout path");
    let expected = format!(
        "agent-board: {root}/.bin/agent-board is missing; run the install step described in {root}/README.md\n",
        root = root.display(),
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
}

#[test]
fn a_binary_that_is_not_executable_counts_as_missing() {
    let checkout = FakeCheckout::new().with_binary();
    fs::set_permissions(checkout.binary(), Permissions::from_mode(0o644)).expect("a plain file");

    let output = run(&checkout.shim(), &[]);

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("is missing"));
}

#[test]
fn the_binary_is_executed_in_place_of_the_shim_with_the_arguments() {
    let args = ["", "--flag", "two words", "*", "-"];
    let checkout = FakeCheckout::new().with_binary();
    let child = Command::new(checkout.shim())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the shim runs");
    let shim_pid = child.id();

    let output = child.wait_with_output().expect("the shim exits");

    assert!(output.status.success());
    let (pid, printed) = printed_by_stand_in(&output);
    assert_eq!(pid, shim_pid.to_string());
    assert_eq!(printed, printed_arguments(&args));
}

#[test]
fn no_arguments_are_added_or_dropped() {
    let checkout = FakeCheckout::new().with_binary();

    let without = run(&checkout.shim(), &[]);
    let empty = run(&checkout.shim(), &[""]);

    assert_eq!(printed_by_stand_in(&without).1, printed_arguments(&[]));
    assert_eq!(printed_by_stand_in(&empty).1, printed_arguments(&[""]));
}

#[test]
fn the_binary_is_found_through_a_symlinked_directory() {
    let checkout = FakeCheckout::new().with_binary();
    let links = TempDir::new().expect("a temporary directory");
    let link = links.path().join("link");
    symlink(checkout.dir.path(), &link).expect("a symlink to the checkout");

    let output = run(&link.join("bin").join(SHIM_NAME), &["arg"]);

    assert!(output.status.success());
    assert_eq!(printed_by_stand_in(&output).1, printed_arguments(&["arg"]));
}

#[test]
fn the_binary_is_found_through_a_symlinked_shim() {
    let checkout = FakeCheckout::new().with_binary();
    let links = TempDir::new().expect("a temporary directory");
    let link = links.path().join(SHIM_NAME);
    symlink(checkout.shim(), &link).expect("a symlink to the shim");

    let output = run(&link, &["arg"]);

    assert!(output.status.success());
    assert_eq!(printed_by_stand_in(&output).1, printed_arguments(&["arg"]));
}

#[test]
fn the_old_shim_runs_the_new_program_with_the_arguments_and_its_exit_code() {
    let checkout = FakeCheckout::new().with_binary();
    fs::write(checkout.binary(), format!("{STAND_IN}exit 7\n")).expect("a failing stand-in");
    let args = ["", "two words", "*"];

    let output = run(&checkout.old_shim(), &args);

    assert_eq!(output.status.code(), Some(7), "{output:?}");
    assert_eq!(printed_by_stand_in(&output).1, printed_arguments(&args));
}

#[test]
fn the_old_shim_works_through_a_link_and_from_another_directory() {
    let checkout = FakeCheckout::new().with_binary();
    let elsewhere = TempDir::new().expect("a temporary directory");
    let link = elsewhere.path().join(OLD_SHIM_NAME);
    symlink(checkout.old_shim(), &link).expect("a symlink to the old shim");

    let output = Command::new(Path::new("./").join(OLD_SHIM_NAME))
        .arg("arg")
        .current_dir(elsewhere.path())
        .stdin(Stdio::null())
        .output()
        .expect("the shim runs");

    assert!(output.status.success(), "{output:?}");
    assert_eq!(printed_by_stand_in(&output).1, printed_arguments(&["arg"]));
}
