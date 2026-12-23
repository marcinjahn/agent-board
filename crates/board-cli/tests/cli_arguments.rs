//! How the `session-board` binary reads its command line, with a temporary state directory and
//! home so that it never reaches a real board.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::process::{Command, Output};

use tempfile::TempDir;

const USAGE: &str = "session-board: usage: session-board <command> [arguments]

Sessions you can leave and rejoin:
  launch [--host | --cage] [--name <NAME>] [--cwd <DIR>] [--] [ARGS]...
  list
  attach <NAME>
  detach <NAME>
  kill <NAME>... | kill --all

Tidying up:
  cleanup [--older-than <AGE>] [--dry-run] [--yes]
See 'session-board <command> --help' for any of these six.

The board:
  session <sid> [json]    item <sid> <id> [json]    show <sid>
  initiative <sid> <dir> | --none
      show the phases and tasks of the initiative in this directory on the
      session's tab
  done <sid> <id> [note]  watch <sid>               stats [sid]
  start  stop  serve  toggle  relink  ended  register  instruction  event
";

fn session_board(args: &[&str], port: &str) -> Output {
    let home = TempDir::new().expect("a temporary directory");
    Command::new(assert_cmd::cargo::cargo_bin!("session-board"))
        .args(args)
        .env_clear()
        .env("HOME", home.path())
        .env("SESSION_BOARD_STATE", home.path().join("state"))
        .env("SESSION_BOARD_PORT", port)
        .env("SESSION_BOARD_RUNTIME_DIR", home.path().join("run"))
        .env("SESSION_BOARD_PROJECTS_DIR", home.path().join("projects"))
        .output()
        .expect("the binary runs")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn an_unknown_subcommand_prints_the_usage_and_fails() {
    for args in [
        &["nope"][..],
        &[],
        &["--help", "x"],
        &["help"],
        &["--version"],
    ] {
        let output = session_board(args, "47001");
        assert_eq!(stderr(&output), USAGE, "{args:?}");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn a_known_subcommand_with_any_arguments_reaches_its_command() {
    for args in [
        &["show"][..],
        &["show", ".x"],
        &["show", ".x", "more", "--help"],
    ] {
        let output = session_board(args, "47001");
        assert_eq!(
            stderr(&output),
            "session-board: usage: session-board show <session-id>\n"
        );
        assert_eq!(output.status.code(), Some(1));
    }
}

#[test]
fn a_bad_port_is_reported_before_the_command_runs() {
    let output = session_board(&["show", "s"], "http");
    assert_eq!(
        stderr(&output),
        "session-board: SESSION_BOARD_PORT must be a port number, got \"http\"\n"
    );
    assert_eq!(output.status.code(), Some(1));
}
