//! The `instruction` hook: it prints the board instruction for a valid session that is not a
//! headless run, and otherwise prints nothing, exits successfully and never starts the board
//! server. The test board hands the binary no environment of the test run, so a
//! `CLAUDE_CODE_ENTRYPOINT` of the run that runs the tests never reaches it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use common::*;
use serde_json::{Value, json};

const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
const CAGE: [(&str, &str); 2] = [("AGENT_CAGE", "1"), ("AGENT_CAGE_HOST_PID", "4242")];
const HEADLESS: [(&str, &str); 1] = [("CLAUDE_CODE_ENTRYPOINT", "sdk-cli")];

/// The instruction with `{sid}` and `{sb}` in place of the session id and the launcher.
const INSTRUCTION: &str = r#"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.

- At this session's first task, before other work, create its tab with `sb session {sid}`: a JSON object on stdin, in a quoted heredoc, with `title` (short name of the work), `goal` (one sentence: what this session delivers), `state` (`working`) and `now` (what it is doing right now, one short line). Example:
  {sb} session {sid} <<'JSON'
  {"title": "...", "goal": "...", "state": "working", "now": "..."}
  JSON
  No need to mention this to the user.
- Keep `now` current at each new stage of work. Set `state` to `waiting_for_you` while blocked on the user, and to `done` (with `now` as a one-line outcome) when the work is finished; a new task sets it back to `working`.
- When the user owes this session something (a decision, an action only they can do, a PR to merge), load the `board` skill first and follow it: it adds the item and keeps a watcher for their answer on the page.
- Only this main session writes to the board. Subagents, forks included, never write to it.
- The board has no authentication: never put secrets, tokens or passwords on it."#;

fn input(source: &str) -> String {
    json!({"session_id": SID, "source": source, "cwd": "/tmp/x", "hook_event_name": "SessionStart"})
        .to_string()
}

fn expected_context(board: &Board) -> String {
    INSTRUCTION
        .replace("{sid}", SID)
        .replace("{sb}", &board.entry().display().to_string())
}

/// Runs `instruction` and checks what no run starts: the board server or its service.
fn instruction(board: &Board, stdin: &str, env: &[(&str, &str)]) -> Output {
    let output = board.sb_with(&["instruction"], stdin, env);
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
    assert!(!board.answers());
    output
}

fn assert_instructed(board: &Board, output: &Output) {
    assert!(output.success(), "{output:?}");
    assert_eq!(output.stderr, "");
    assert!(output.stdout.ends_with("}\n"), "{:?}", output.stdout);
    let printed: Value = serde_json::from_str(&output.stdout).expect("JSON on stdout");
    assert_eq!(
        printed,
        json!({"hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": expected_context(board),
        }})
    );
}

#[test]
fn a_session_is_given_the_instruction_whatever_the_start_reason() {
    let board = Board::without_service();

    for source in ["startup", "resume", "clear", "compact"] {
        let output = instruction(&board, &input(source), &[]);

        assert_instructed(&board, &output);
    }
}

#[test]
fn the_instruction_is_the_same_in_a_cage() {
    let board = Board::without_service();

    let on_the_host = instruction(&board, &input("startup"), &[]);
    let in_a_cage = instruction(&board, &input("startup"), &CAGE);

    assert_instructed(&board, &in_a_cage);
    assert_eq!(in_a_cage, on_the_host);
}

#[test]
fn a_hook_input_without_a_start_reason_or_directory_is_enough() {
    let board = Board::without_service();

    let output = instruction(&board, &json!({"session_id": SID}).to_string(), &[]);

    assert_instructed(&board, &output);
}

#[test]
fn bad_input_prints_nothing() {
    let board = Board::without_service();
    let too_long = json!({"session_id": SID, "pad": "x".repeat(1 << 20)}).to_string();
    let invalid_ids = ["a/b", "a b", ".hidden", "../etc", ""]
        .map(|sid| json!({"session_id": sid, "source": "startup"}).to_string());
    let not_text = [json!(42), json!(null), json!(["s1"]), json!(true)]
        .map(|sid| json!({"session_id": sid, "source": "startup"}).to_string());

    for stdin in [
        "",
        " \n",
        "not json",
        "{",
        "[]",
        r#"[{"session_id": "s1"}"#,
        r#""s1""#,
        "null",
        r#"{"source": "startup", "cwd": "/tmp/x"}"#,
        &too_long,
    ]
    .into_iter()
    .chain(invalid_ids.iter().map(String::as_str))
    .chain(not_text.iter().map(String::as_str))
    {
        for env in [&[][..], &CAGE] {
            let output = instruction(&board, stdin, env);

            assert_eq!(output, Output::of(0, ""), "{stdin:.60}");
        }
    }
}

#[test]
fn arguments_are_ignored() {
    let board = Board::without_service();

    let output = board.sb_with(&["instruction", "--help", "x"], &input("startup"), &[]);

    assert_instructed(&board, &output);
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
    assert!(!board.answers());
}

#[test]
fn a_headless_run_is_given_nothing() {
    let board = Board::without_service();

    for source in ["startup", "resume", "clear", "compact"] {
        let output = instruction(&board, &input(source), &HEADLESS);

        assert_eq!(output, Output::of(0, ""), "{source}");
    }
}

#[test]
fn an_interactive_run_is_given_the_instruction() {
    let board = Board::without_service();

    let output = instruction(
        &board,
        &input("startup"),
        &[("CLAUDE_CODE_ENTRYPOINT", "cli")],
    );

    assert_instructed(&board, &output);
}

#[test]
fn a_run_of_an_unknown_kind_is_given_the_instruction() {
    let board = Board::without_service();

    for entrypoint in ["", "SDK-CLI", "sdk-cli ", "sdk-ts", "mcp"] {
        let output = instruction(
            &board,
            &input("startup"),
            &[("CLAUDE_CODE_ENTRYPOINT", entrypoint)],
        );

        assert_instructed(&board, &output);
    }
}

#[test]
fn a_run_without_the_variable_is_given_the_instruction() {
    let board = Board::without_service();

    let output = instruction(&board, &input("startup"), &[]);

    assert_instructed(&board, &output);
}

#[test]
fn a_headless_run_in_a_cage_is_given_nothing() {
    let board = Board::without_service();

    let output = instruction(&board, &input("startup"), &[CAGE[0], CAGE[1], HEADLESS[0]]);

    assert_eq!(output, Output::of(0, ""));
}
