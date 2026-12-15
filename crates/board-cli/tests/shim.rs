//! `bin/board-server` and `bin/session-board`, the shell shims that run the installed binary. Each
//! test runs a copy of the shim inside a fake checkout, so none of them depends on a build.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

/// Prints the PID of the process it runs as and a colon, then each argument in brackets.
const STAND_IN: &str =
    "#!/bin/sh\nprintf '%s:' \"$$\"\nfor arg in \"$@\"; do printf ' [%s]' \"$arg\"; done\necho\n";

/// A shim and the arguments it puts in front of the ones it is given.
#[derive(Clone, Copy)]
struct Shim {
    name: &'static str,
    leading_args: &'static [&'static str],
}

const BOARD_SERVER: Shim = Shim {
    name: "board-server",
    leading_args: &["serve"],
};
const SESSION_BOARD: Shim = Shim {
    name: "session-board",
    leading_args: &[],
};

impl Shim {
    /// What the stand-in binary prints after its PID when the shim is run with `args`.
    fn printed_arguments(self, args: &[&str]) -> String {
        let bracketed: String = self
            .leading_args
            .iter()
            .chain(args)
            .map(|arg| [" [", arg, "]"].concat())
            .collect();
        format!("{bracketed}\n")
    }
}

struct FakeCheckout {
    dir: TempDir,
    shim: Shim,
}

impl FakeCheckout {
    fn new(shim: Shim) -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        fs::create_dir(dir.path().join("bin")).expect("the bin directory");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bin")
            .join(shim.name);
        fs::copy(source, dir.path().join("bin").join(shim.name)).expect("a copy of the shim");
        Self { dir, shim }
    }

    fn with_binary(self) -> Self {
        let binary = self.binary();
        fs::create_dir(binary.parent().expect("the .bin directory")).expect("the .bin directory");
        fs::write(&binary, STAND_IN).expect("the stand-in binary");
        fs::set_permissions(&binary, Permissions::from_mode(0o755)).expect("an executable file");
        self
    }

    fn binary(&self) -> PathBuf {
        self.dir.path().join(".bin/session-board")
    }

    fn shim(&self) -> PathBuf {
        self.dir.path().join("bin").join(self.shim.name)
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

fn missing_binary(shim: Shim) {
    let checkout = FakeCheckout::new(shim);

    let output = run(&checkout.shim(), &[]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    let root = checkout
        .dir
        .path()
        .canonicalize()
        .expect("the checkout path");
    let expected = format!(
        "{name}: {root}/.bin/session-board is missing; run the install step described in {root}/README.md\n",
        name = shim.name,
        root = root.display(),
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
}

fn binary_not_executable(shim: Shim) {
    let checkout = FakeCheckout::new(shim).with_binary();
    fs::set_permissions(checkout.binary(), Permissions::from_mode(0o644)).expect("a plain file");

    let output = run(&checkout.shim(), &[]);

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("is missing"));
}

fn binary_executed_in_place(shim: Shim) {
    let args = ["", "--flag", "two words", "*", "-"];
    let checkout = FakeCheckout::new(shim).with_binary();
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
    assert_eq!(printed, shim.printed_arguments(&args));
}

fn arguments_kept(shim: Shim) {
    let checkout = FakeCheckout::new(shim).with_binary();

    let without = run(&checkout.shim(), &[]);
    let empty = run(&checkout.shim(), &[""]);

    assert_eq!(printed_by_stand_in(&without).1, shim.printed_arguments(&[]));
    assert_eq!(printed_by_stand_in(&empty).1, shim.printed_arguments(&[""]));
}

fn found_through_directory_link(shim: Shim) {
    let checkout = FakeCheckout::new(shim).with_binary();
    let links = TempDir::new().expect("a temporary directory");
    let link = links.path().join("link");
    symlink(checkout.dir.path(), &link).expect("a symlink to the checkout");

    let output = run(&link.join("bin").join(shim.name), &["arg"]);

    assert!(output.status.success());
    assert_eq!(
        printed_by_stand_in(&output).1,
        shim.printed_arguments(&["arg"])
    );
}

fn found_through_shim_link(shim: Shim) {
    let checkout = FakeCheckout::new(shim).with_binary();
    let links = TempDir::new().expect("a temporary directory");
    let link = links.path().join(shim.name);
    symlink(checkout.shim(), &link).expect("a symlink to the shim");

    let output = run(&link, &["arg"]);

    assert!(output.status.success());
    assert_eq!(
        printed_by_stand_in(&output).1,
        shim.printed_arguments(&["arg"])
    );
}

macro_rules! shim_tests {
    ($module:ident, $shim:expr) => {
        mod $module {
            use super::*;

            #[test]
            fn a_missing_binary_is_reported_on_stderr() {
                missing_binary($shim);
            }

            #[test]
            fn a_binary_that_is_not_executable_counts_as_missing() {
                binary_not_executable($shim);
            }

            #[test]
            fn the_binary_is_executed_in_place_of_the_shim_with_the_arguments() {
                binary_executed_in_place($shim);
            }

            #[test]
            fn no_arguments_are_added_or_dropped() {
                arguments_kept($shim);
            }

            #[test]
            fn the_binary_is_found_through_a_symlinked_directory() {
                found_through_directory_link($shim);
            }

            #[test]
            fn the_binary_is_found_through_a_symlinked_shim() {
                found_through_shim_link($shim);
            }
        }
    };
}

shim_tests!(board_server, BOARD_SERVER);
shim_tests!(session_board, SESSION_BOARD);
