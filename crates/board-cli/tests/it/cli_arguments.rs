//! How the `agent-board` binary reads its command line, with a temporary state directory and
//! home so that it never reaches a real board.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::process::{Command, Output};

use tempfile::TempDir;

const USAGE: &str = "agent-board: usage: agent-board <command> [arguments]

Sessions you can leave and rejoin:
  launch [--host | --cage] [--name <NAME>] [--cwd <DIR>] [--] [ARGS]...
  list
  attach <NAME>
  detach <NAME>
  kill [--force] <NAME>... | --all

Tidying up:
  cleanup [--older-than <AGE>] [--dry-run] [--yes]
See 'agent-board <command> --help' for any of these six, and for item,
show, done, finished, initiative and deployment below.

Push notifications:
  push list | status | test [<id>] | remove <id>
      the devices subscribed to them; see 'agent-board push --help'

Paired devices:
  pair [--name <name>]    devices [revoke <name>]
      see 'agent-board pair --help' and 'agent-board devices --help'

Usage of the Claude subscriptions:
  usage
      the last reading the board holds; see 'agent-board usage --help'

Callers of the board server:
  callers
      who called which route with which credential since it started; see
      'agent-board callers --help'

The widget on the Noctalia bar:
  waiting [--json]
      what waits for you on the board; see 'agent-board waiting --help'
  noctalia install | status | uninstall
      its files for Noctalia; see 'agent-board noctalia --help'

The board:
  item <id> [json]        show                      done <id> [note]
  finished [<one line>]
      say that the session's work is complete, until its next turn
  initiative <dir> | --none
      show the phases and tasks of the initiative in this directory on the
      session's tab
  deployment <verb> ...
      the deploy queue: hub, add, show, state, hold, run, note, list, find, wait
  --session <SID>, with any of these six:
      another session than the one this runs in
  serve  event  start-note
";

fn agent_board(args: &[&str], port: &str) -> Output {
    let home = TempDir::new().expect("a temporary directory");
    Command::new(assert_cmd::cargo::cargo_bin!("agent-board"))
        .args(args)
        .env_clear()
        .env("HOME", home.path())
        .env("AGENT_BOARD_STATE", home.path().join("state"))
        .env("AGENT_BOARD_PORT", port)
        .env("AGENT_BOARD_RUNTIME_DIR", home.path().join("run"))
        .env("AGENT_BOARD_PROJECTS_DIR", home.path().join("projects"))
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
        let output = agent_board(args, "47001");
        assert_eq!(stderr(&output), USAGE, "{args:?}");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn a_known_subcommand_with_any_arguments_reaches_its_command() {
    for args in [
        &["item"][..],
        &["done", ".x"],
        &["done", ".x", "a", "note", "--more"],
    ] {
        let output = agent_board(args, "47001");
        assert_eq!(
            stderr(&output),
            "agent-board: this runs outside a session; --session <SID> names one\n"
        );
        assert_eq!(output.status.code(), Some(1));
    }
}

#[test]
fn show_says_of_an_argument_it_does_not_take_that_it_is_unexpected() {
    let output = agent_board(&["show", "s"], "47001");
    assert_eq!(
        stderr(&output),
        "agent-board: show: unexpected argument 's' found\n\
         Usage: agent-board show\n\
         see 'agent-board show --help'\n"
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_bad_port_is_reported_before_the_command_runs() {
    let output = agent_board(&["show", "--session", "s"], "http");
    assert_eq!(
        stderr(&output),
        "agent-board: AGENT_BOARD_PORT must be a port number, got \"http\"\n"
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_mistake_in_a_deployment_line_names_the_verb_its_usage_and_its_help() {
    for (args, verb, reason) in [
        (&["deployment"][..], "", "requires a subcommand"),
        (&["deployment", "drop", "s1"], "", "unrecognized subcommand"),
        (
            &["deployment", "hub", "--session", "s1", "--session", "s2"],
            " hub",
            "'--session <SID>'",
        ),
        (
            &["deployment", "hub", "--session", "s1", "--all"],
            " hub",
            "'--all'",
        ),
        (
            &["deployment", "hub", "--session", "s1", "--notes", "--none"],
            " hub",
            "'--none'",
        ),
        (&["deployment", "show", "--session", "s1"], " show", "<ID>"),
        (
            &["deployment", "hold", "--session", "s1", "row"],
            " hold",
            "--before <TEXT>",
        ),
        (&["deployment", "add", "--session", "s1"], " add", "<URL>"),
        (
            &["deployment", "add", "--session", "s1", "u", "more"],
            " add",
            "'more'",
        ),
        (
            &["deployment", "state", "--session", "s1", "a/b", "queued"],
            " state",
            "'a/b'",
        ),
        (
            &["deployment", "state", "--session", "s1", "row"],
            " state",
            "<STATE>",
        ),
        (
            &["deployment", "run", "--session", "s1", "row", "u"],
            " run",
            "<STATE>",
        ),
        (
            &["deployment", "note", "--session", "s1", "row"],
            " note",
            "<TEXT>",
        ),
        (
            &["deployment", "note", "--session", "s1", "row", "a", "b"],
            " note",
            "'b'",
        ),
        (
            &["deployment", "list", "--session", "s1", "--none"],
            " list",
            "'--none'",
        ),
    ] {
        let output = agent_board(args, "47001");
        let error = stderr(&output);

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let start = format!("agent-board: deployment{verb}: ");
        assert!(error.starts_with(&start), "{args:?}: {error}");
        assert!(error.contains(reason), "{args:?}: {error}");
        let usage = format!("\nUsage: agent-board deployment{verb} ");
        assert!(error.contains(&usage), "{args:?}: {error}");
        let help = format!("see 'agent-board deployment{verb} --help'\n");
        assert!(error.ends_with(&help), "{args:?}: {error}");
    }
}

#[test]
fn a_wrong_state_is_refused_with_the_sentence_alone() {
    for (args, sentence) in [
        (
            &["deployment", "state", "--session", "s1", "row", "needs-you"][..],
            "'needs-you' is not a deployment state; use one of: queued, merging, deploying, \
             needs_you, succeeded, failed, cancelled",
        ),
        (
            &[
                "deployment",
                "run",
                "--session",
                "s1",
                "row",
                "u",
                "requested",
            ],
            "'requested' is not a run state; use one of: queued, running, waiting_approval, \
             succeeded, failed, cancelled",
        ),
    ] {
        let output = agent_board(args, "47001");

        assert_eq!(stderr(&output), format!("agent-board: {sentence}\n"));
        assert_eq!(output.status.code(), Some(1), "{args:?}");
    }
}
