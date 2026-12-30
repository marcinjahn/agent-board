//! The session a board command acts on: the one it runs in, or the one `--session` names.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;

use crate::common::{Board, Output};
use board_core::config::SESSION_KEY_VARIABLE;
use serde_json::{Value, json};
use tempfile::TempDir;

const CURRENT: &str = "3f1c2a9e-7b4d-4e2a-9c61-5d8f0a1b2c3d";
const OTHER: &str = "8a5d0c74-19be-4f63-a2d7-60e1b9c4f258";
const PULL: &str = "https://github.com/example-org/shop/pull/12";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/901";
const ROW: &str = "deploy-example-org-shop-12";
const OUTSIDE: &str = "this runs outside a session; --session <SID> names one";

/// How a line names the session it acts on.
#[derive(Clone, Copy, Debug)]
enum Naming {
    /// Not at all: it runs in the session.
    Environment,
    /// With the option, in another session.
    Option,
}

impl Naming {
    const ALL: [Self; 2] = [Self::Environment, Self::Option];

    /// Runs the line of `command` and `rest` for the session `sid`, and returns what it prints.
    fn run(self, board: &Board, sid: &str, command: &[&str], rest: &[&str]) -> String {
        let (line, environment) = self.line(sid, command, rest);
        printed(&line, run_in(board, environment, &line))
    }

    /// As [`Naming::run`], with the session key of `sid`, which runs under a stand-in host. No
    /// assertion message may hold the key.
    fn run_with_key(self, board: &Board, sid: &str, command: &[&str], rest: &[&str]) -> String {
        let (line, environment) = self.line(sid, command, rest);
        let key = board.key_of(sid);
        let variables = [
            ("CLAUDE_CODE_SESSION_ID", environment),
            (SESSION_KEY_VARIABLE, key.as_str()),
        ];
        printed(&line, board.sb_with(&line, "", &variables))
    }

    /// The line, and the session it is a command of.
    fn line<'a>(
        self,
        sid: &'a str,
        command: &[&'a str],
        rest: &[&'a str],
    ) -> (Vec<&'a str>, &'a str) {
        match self {
            Self::Environment => ([command, rest].concat(), sid),
            Self::Option => (
                [command, &["--session", sid], rest].concat(),
                other_than(sid),
            ),
        }
    }
}

/// What a line printed that must succeed without a warning.
fn printed(line: &[&str], output: Output) -> String {
    assert!(output.success(), "{line:?}: {output:?}");
    assert_eq!(output.stderr, "", "{line:?}");
    output.stdout
}

fn other_than(sid: &str) -> &'static str {
    if sid == CURRENT { OTHER } else { CURRENT }
}

/// Runs `line` as a command of the session `environment`.
fn run_in(board: &Board, environment: &str, line: &[&str]) -> Output {
    board.sb_with(line, "", &[("CLAUDE_CODE_SESSION_ID", environment)])
}

fn refused(sentence: &str) -> Output {
    Output {
        code: Some(1),
        stdout: String::new(),
        stderr: format!("agent-board: {sentence}\n"),
    }
}

fn board_with_both_sessions() -> Board {
    let board = Board::serving();
    for sid in [CURRENT, OTHER] {
        board.session(sid, &json!({"title": "a session"}));
    }
    board
}

fn initiative_directory() -> TempDir {
    let directory = tempfile::tempdir().expect("an initiative directory");
    let phases = json!({
        "initiative": "made-up",
        "phases": [{
            "id": 1, "title": "First", "dir": "phase-1", "status": "in_progress",
            "blockedBy": [],
        }],
    });
    fs::write(directory.path().join("PHASES.json"), phases.to_string()).expect("the phases");
    directory
}

fn text_of(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

fn items_of(board: &Board, sid: &str) -> Value {
    board.show(sid)["items"].clone()
}

#[test]
fn item_show_and_done_act_on_the_session_however_it_is_named() {
    for naming in Naming::ALL {
        let board = board_with_both_sessions();

        let written = naming.run(
            &board,
            CURRENT,
            &["item"],
            &["a", r#"{"kind": "action", "title": "A"}"#],
        );
        let done = naming.run(&board, CURRENT, &["done"], &["a", "--did it"]);
        let shown = naming.run(&board, CURRENT, &["show"], &[]);

        assert_eq!(written, "", "{naming:?}");
        assert!(done.starts_with("a is marked done"), "{naming:?}: {done}");
        let shown: Value = serde_json::from_str(&shown).expect("a board");
        let item = &shown["items"][0];
        assert_eq!(
            (&item["title"], &item["user"]["note"]),
            (&json!("A"), &json!("--did it")),
            "{naming:?}: {shown}"
        );
        assert_eq!(items_of(&board, OTHER), json!([]), "{naming:?}");
    }
}

#[test]
fn finished_acts_on_the_session_it_runs_in_or_the_named_one() {
    for naming in Naming::ALL {
        let board = board_with_both_sessions();

        naming.run(&board, CURRENT, &["finished"], &["shipped"]);

        let note = |sid: &str| board.page_session(sid)["finishedNote"].clone();
        assert_eq!(note(CURRENT), "shipped", "{naming:?}");
        assert_eq!(note(OTHER), Value::Null, "{naming:?}");
    }
}

#[test]
fn initiative_acts_on_the_session_however_it_is_named() {
    let directory = initiative_directory();
    for naming in Naming::ALL {
        let board = board_with_both_sessions();
        let slug = |sid: &str| board.show(sid)["initiative"]["slug"].clone();

        naming.run(
            &board,
            CURRENT,
            &["initiative"],
            &[text_of(directory.path())],
        );
        assert_eq!(slug(CURRENT), "made-up", "{naming:?}");
        assert_eq!(slug(OTHER), Value::Null, "{naming:?}");

        naming.run(&board, CURRENT, &["initiative"], &["--none"]);
        assert_eq!(slug(CURRENT), Value::Null, "{naming:?}");
    }
}

#[test]
fn every_verb_of_deployment_acts_on_the_session_however_it_is_named() {
    for naming in Naming::ALL {
        let board = board_with_both_sessions();
        board.run_session(CURRENT);
        let verb = |verb: &str, rest: &[&str]| {
            naming.run_with_key(&board, CURRENT, &["deployment", verb], rest)
        };

        assert_eq!(verb("hub", &[]), "", "{naming:?}");
        board.accept_hub(CURRENT);
        assert_eq!(verb("add", &[PULL]), format!("{ROW}\n"), "{naming:?}");
        assert_eq!(
            verb("hold", &[ROW, "--before", "production"]),
            "",
            "{naming:?}"
        );
        assert_eq!(verb("state", &[ROW, "deploying"]), "", "{naming:?}");
        assert_eq!(verb("run", &[ROW, RUN, "running"]), "", "{naming:?}");
        assert_eq!(verb("note", &[ROW, "-- waits"]), "", "{naming:?}");
        let shown = verb("show", &[ROW]);
        assert!(
            shown.starts_with(&format!("deployment {ROW}\n")),
            "{naming:?}: {shown}"
        );
        assert_eq!(
            verb("list", &[]),
            format!("{ROW}\tdeploying\t0/1\tshop#12\t-- waits\n"),
            "{naming:?}"
        );
        let views = |sid: &str| board.page_session(sid)["declaredViews"].clone();
        assert_eq!(views(CURRENT), json!(["deployments"]), "{naming:?}");
        assert_ne!(views(OTHER), json!(["deployments"]), "{naming:?}");
        assert_eq!(items_of(&board, OTHER), json!([]), "{naming:?}");
    }
}

/// One line of every command and verb, without a session.
const LINES: [&[&str]; 13] = [
    &["item", "a", "{}"],
    &["show"],
    &["done", "a"],
    &["finished", "shipped"],
    &["initiative", "/plan"],
    &["deployment", "hub"],
    &["deployment", "add", PULL],
    &["deployment", "show", ROW],
    &["deployment", "state", ROW, "queued"],
    &["deployment", "hold", ROW, "--before", "production"],
    &["deployment", "run", ROW, RUN, "queued"],
    &["deployment", "note", ROW, "text"],
    &["deployment", "list"],
];

#[test]
fn outside_a_session_every_command_says_so_and_sends_nothing() {
    let board = Board::new();

    for line in LINES {
        for environment in [&[][..], &[("CLAUDE_CODE_SESSION_ID", "../not-an-id")]] {
            let output = board.sb_with(line, "", environment);

            assert_eq!(output, refused(OUTSIDE), "{line:?} {environment:?}");
        }
    }
    assert!(!board.answers(), "no server was started");
}

#[test]
fn a_named_session_that_is_no_id_is_refused_and_nothing_is_sent_for_the_current_one() {
    let board = Board::new();

    for sid in ["", "..", "a/b", "../s1", "s1?x=1", "s1#x", "s1%2F.."] {
        for line in LINES {
            let output = run_in(&board, CURRENT, &[line, &["--session", sid]].concat());

            let expected = format!("--session: {sid:?} is not the id of a session");
            assert_eq!(output, refused(&expected), "{line:?} {sid:?}");
        }
    }
    assert!(!board.answers(), "no server was started");
}
