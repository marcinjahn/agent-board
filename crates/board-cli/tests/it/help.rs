//! What `agent-board` prints for `--help`, and how it reports a mistake in a launcher command.
//! Nothing here starts a session or a server, and the binary gets no terminal.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

const COMMANDS_WITH_HELP: [&str; 19] = [
    "launch",
    "list",
    "attach",
    "detach",
    "kill",
    "cleanup",
    "item",
    "show",
    "done",
    "finished",
    "initiative",
    "deployment",
    "push",
    "pair",
    "devices",
    "usage",
    "callers",
    "waiting",
    "noctalia",
];
const NOCTALIA_VERBS: [&str; 3] = ["install", "status", "uninstall"];
const VERBS: [&str; 10] = [
    "hub", "add", "show", "state", "hold", "run", "note", "list", "find", "wait",
];
const PUSH_VERBS: [&str; 4] = ["list", "remove", "test", "status"];

fn agent_board(args: &[&str], in_cage: bool) -> Output {
    let home = TempDir::new().expect("a temporary directory");
    let mut command = Command::new(assert_cmd::cargo::cargo_bin!("agent-board"));
    command
        .args(args)
        .env_clear()
        .env("HOME", home.path())
        .env("AGENT_BOARD_STATE", home.path().join("state"))
        .env("AGENT_BOARD_PORT", "47001")
        .env("AGENT_BOARD_RUNTIME_DIR", home.path().join("run"))
        .env("AGENT_BOARD_PROJECTS_DIR", home.path().join("projects"))
        .stdin(Stdio::null());
    if in_cage {
        command.env("AGENT_CAGE", "1");
    }
    command.output().expect("the binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The help `args` asks for, after checking that it is a success with nothing on standard error.
fn help_of(args: &[&str], in_cage: bool) -> String {
    let output = agent_board(args, in_cage);
    assert_eq!(output.status.code(), Some(0), "{args:?}");
    assert_eq!(stderr(&output), "", "{args:?}");
    stdout(&output)
}

#[test]
fn the_help_of_launch_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["launch", "--help"], false));
}

#[test]
fn the_help_of_list_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["list", "--help"], false));
}

#[test]
fn the_help_of_attach_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["attach", "--help"], false));
}

#[test]
fn the_help_of_detach_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["detach", "--help"], false));
}

#[test]
fn the_help_of_kill_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["kill", "--help"], false));
}

#[test]
fn the_help_of_cleanup_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["cleanup", "--help"], false));
}

#[test]
fn the_help_of_item_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["item", "--help"], false));
}

#[test]
fn the_help_of_show_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["show", "--help"], false));
}

#[test]
fn the_help_of_done_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["done", "--help"], false));
}

#[test]
fn the_help_of_finished_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["finished", "--help"], false));
}

#[test]
fn the_help_of_initiative_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["initiative", "--help"], false));
}

#[test]
fn the_help_of_deployment_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["deployment", "--help"], false));
}

#[test]
fn the_help_of_each_deployment_verb_is_what_was_decided() {
    let texts: Vec<String> = VERBS
        .iter()
        .map(|verb| help_of(&["deployment", verb, "--help"], false))
        .collect();
    insta::assert_snapshot!(texts.join("----\n"));
}

#[test]
fn the_help_of_deployment_fits_on_one_screen_and_names_every_verb() {
    let help = help_of(&["deployment", "--help"], false);

    assert!(help.lines().count() <= 45, "{help}");
    for verb in VERBS {
        let start = format!("  {verb} ");
        assert!(help.lines().any(|line| line.starts_with(&start)), "{verb}");
    }
}

#[test]
fn the_help_of_push_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["push", "--help"], false));
}

#[test]
fn the_help_of_each_push_verb_is_what_was_decided() {
    let texts: Vec<String> = PUSH_VERBS
        .iter()
        .map(|verb| help_of(&["push", verb, "--help"], false))
        .collect();
    insta::assert_snapshot!(texts.join("----\n"));
}

#[test]
fn the_help_of_pair_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["pair", "--help"], false));
}

#[test]
fn the_help_of_devices_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["devices", "--help"], false));
}

#[test]
fn the_help_of_revoking_a_paired_device_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["devices", "revoke", "--help"], false));
}

#[test]
fn the_help_of_usage_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["usage", "--help"], false));
}

#[test]
fn the_help_of_callers_is_what_was_decided_callers_record() {
    insta::assert_snapshot!(help_of(&["callers", "--help"], false));
}

#[test]
fn the_help_of_waiting_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["waiting", "--help"], false));
}

#[test]
fn the_help_of_noctalia_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["noctalia", "--help"], false));
}

#[test]
fn the_help_of_each_noctalia_verb_is_what_was_decided() {
    let texts: Vec<String> = NOCTALIA_VERBS
        .iter()
        .map(|verb| help_of(&["noctalia", verb, "--help"], false))
        .collect();
    insta::assert_snapshot!(texts.join("----\n"));
}

#[test]
fn the_top_level_help_is_what_was_decided() {
    insta::assert_snapshot!(help_of(&["--help"], false));
}

#[test]
fn the_short_flag_is_the_same_help() {
    for args in [
        &["launch"][..],
        &["list"],
        &["attach"],
        &["detach"],
        &["kill"],
        &["cleanup"],
        &["item"],
        &["show"],
        &["done"],
        &["finished"],
        &["initiative"],
        &["deployment"],
        &["deployment", "add"],
        &["push"],
        &["push", "remove"],
        &["pair"],
        &["devices"],
        &["devices", "revoke"],
        &["usage"],
        &["callers"],
        &["waiting"],
        &["noctalia"],
        &["noctalia", "install"],
        &[],
    ] {
        let mut long = args.to_vec();
        long.push("--help");
        let mut short = args.to_vec();
        short.push("-h");
        assert_eq!(help_of(&short, false), help_of(&long, false), "{args:?}");
    }
}

#[test]
fn help_needs_no_terminal_no_server_and_works_inside_a_cage() {
    for args in [
        &["--help"][..],
        &["launch", "--help"],
        &["list", "--help"],
        &["attach", "--help"],
        &["detach", "--help"],
        &["kill", "--help"],
        &["cleanup", "--help"],
        &["item", "--help"],
        &["show", "--help"],
        &["done", "--help"],
        &["finished", "--help"],
        &["initiative", "--help"],
        &["deployment", "--help"],
        &["deployment", "state", "--help"],
        &["push", "--help"],
        &["push", "status", "--help"],
        &["pair", "--help"],
        &["devices", "--help"],
        &["devices", "revoke", "--help"],
        &["usage", "--help"],
        &["callers", "--help"],
        &["waiting", "--help"],
        &["noctalia", "--help"],
        &["noctalia", "install", "--help"],
    ] {
        let outside = help_of(args, false);
        assert!(!outside.is_empty(), "{args:?}");
        assert_eq!(help_of(args, true), outside, "{args:?}");
    }
}

#[test]
fn the_flag_is_help_wherever_the_launcher_reads_its_options() {
    let help = help_of(&["launch", "--help"], false);
    for args in [
        &["launch", "--host", "--help"][..],
        &["launch", "--name", "x", "-h"],
        &["launch", "--help", "--bogus"],
    ] {
        assert_eq!(help_of(args, false), help, "{args:?}");
    }
    assert_eq!(
        help_of(&["attach", "--help", "name"], false),
        help_of(&["attach", "--help"], false)
    );
}

#[test]
fn no_line_of_any_help_is_longer_than_80_columns() {
    let mut texts = vec![help_of(&["--help"], false)];
    texts.extend(
        COMMANDS_WITH_HELP
            .iter()
            .map(|name| help_of(&[name, "--help"], false)),
    );
    texts.extend(
        VERBS
            .iter()
            .map(|verb| help_of(&["deployment", verb, "--help"], false)),
    );
    texts.extend(
        PUSH_VERBS
            .iter()
            .map(|verb| help_of(&["push", verb, "--help"], false)),
    );
    texts.extend(
        NOCTALIA_VERBS
            .iter()
            .map(|verb| help_of(&["noctalia", verb, "--help"], false)),
    );
    texts.push(help_of(&["devices", "revoke", "--help"], false));
    for text in texts {
        for line in text.lines() {
            assert!(line.chars().count() <= 80, "{line}");
        }
    }
}

#[test]
fn the_help_has_no_colour() {
    for name in COMMANDS_WITH_HELP {
        assert!(
            !help_of(&[name, "--help"], false).contains('\u{1b}'),
            "{name}"
        );
    }
}

#[test]
fn a_mistake_in_a_launcher_command_names_the_command_its_usage_and_its_help() {
    for (args, expected) in [
        (
            &["launch", "--host", "--cage"][..],
            "agent-board: launch: the argument '--host' cannot be used with '--cage'\n\
             Usage: agent-board launch [OPTIONS] [--] [ARGS]...\n\
             see 'agent-board launch --help'\n",
        ),
        (
            &["attach"],
            "agent-board: attach: the following required arguments were not provided: <NAME>\n\
             Usage: agent-board attach <NAME>\n\
             see 'agent-board attach --help'\n",
        ),
        (
            &["kill"],
            "agent-board: kill: the following required arguments were not provided: <NAME>...\n\
             Usage: agent-board kill [--force] <NAME>...\n       \
             agent-board kill [--force] --all\n\
             see 'agent-board kill --help'\n",
        ),
        (
            &["kill", "--all", "api"],
            "agent-board: kill: the argument '--all' cannot be used with '[NAME]...'\n\
             Usage: agent-board kill [--force] <NAME>...\n       \
             agent-board kill [--force] --all\n\
             see 'agent-board kill --help'\n",
        ),
        (
            &["list", "--bogus"],
            "agent-board: list: unexpected argument '--bogus' found\n\
             Usage: agent-board list\n\
             see 'agent-board list --help'\n",
        ),
        (
            &["cleanup", "--older-than", "-1d"],
            "agent-board: cleanup: invalid value '-1d' for '--older-than <AGE>': \
             an age is a whole number of days or hours, such as 7d or 36h\n\
             Usage: agent-board cleanup [--older-than <AGE>] [--dry-run] [--yes]\n\
             see 'agent-board cleanup --help'\n",
        ),
        (
            &["cleanup", "--older-than", ""],
            "agent-board: cleanup: invalid value '' for '--older-than <AGE>': \
             an age is a whole number of days or hours, such as 7d or 36h\n\
             Usage: agent-board cleanup [--older-than <AGE>] [--dry-run] [--yes]\n\
             see 'agent-board cleanup --help'\n",
        ),
    ] {
        let output = agent_board(args, false);
        assert_eq!(stderr(&output), expected, "{args:?}");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
}
