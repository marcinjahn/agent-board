//! The `finished` call: a session says that its work is complete, and the board keeps that until
//! the session's next turn begins.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;

use board_core::time;
use common::{Board, Output};
use pty::{HookedSession, LinkedWorld, Location, by_agent, hook_sample, hooked_world};
use serde_json::{Value, json};

const AGENT: &str = "a9ed25fbb53bda512";

fn finished(board: &Board, sid: &str, line: &[&str]) -> Output {
    board.sb(&[&["finished", "--session", sid], line].concat())
}

fn say_finished(board: &Board, sid: &str, line: &[&str]) {
    let output = finished(board, sid, line);
    assert!(output.success(), "{output:?}");
}

/// The two fields of the session as the page gets it, `null` for one it has not.
fn fields(board: &Board, sid: &str) -> (Value, Value) {
    let session = board.page_session(sid);
    (
        session["finishedAt"].clone(),
        session["finishedNote"].clone(),
    )
}

#[track_caller]
fn assert_finished(board: &Board, sid: &str, note: &str) {
    let (at, stored_note) = fields(board, sid);
    assert!(at.is_string(), "{at}");
    assert_eq!(stored_note, note);
}

#[track_caller]
fn assert_not_finished(board: &Board, sid: &str) {
    assert_eq!(fields(board, sid), (Value::Null, Value::Null));
}

fn board_with_a_session() -> Board {
    let board = Board::serving();
    board.session("s1", &json!({"title": "a session"}));
    board
}

#[test]
fn the_time_and_the_line_are_on_the_session() {
    let board = board_with_a_session();

    let output = finished(&board, "s1", &["The parser is merged"]);

    assert_eq!(
        (output.code, output.stderr.as_str(), output.stdout.as_str()),
        (
            Some(0),
            "",
            "the board has the work of this session as finished, until its next turn\n"
        )
    );
    assert_finished(&board, "s1", "The parser is merged");
    let session = board.page_session("s1");
    let at = session["finishedAt"].as_str().expect("a time");
    let at_millis = time::format_millis(time::parse(at).expect("a timestamp"));
    assert_eq!(at, at_millis);
    assert_eq!(
        session["updatedAt"].as_str().map(|at| &at[..19]),
        Some(&at[..19])
    );
}

#[test]
fn without_a_line_there_is_the_time_alone() {
    let board = board_with_a_session();

    say_finished(&board, "s1", &[]);

    let (at, note) = fields(&board, "s1");
    assert!(at.is_string(), "{at}");
    assert_eq!(note, Value::Null);
}

#[test]
fn a_later_call_takes_the_place_of_the_earlier_one() {
    let board = board_with_a_session();

    say_finished(&board, "s1", &["first"]);
    say_finished(&board, "s1", &["second\nline"]);
    assert_finished(&board, "s1", "second line");

    say_finished(&board, "s1", &[""]);
    let (at, note) = fields(&board, "s1");
    assert!(at.is_string(), "{at}");
    assert_eq!(note, Value::Null);
}

#[test]
fn a_line_that_was_not_quoted_is_refused() {
    let board = board_with_a_session();

    let output = finished(&board, "s1", &["all", "done"]);

    assert_eq!(output.code, Some(1));
    assert_eq!(
        output.stderr,
        "session-board: usage: session-board finished [<one line>] [--session <SID>]\n\
         quote the line, so that it is one argument\n"
    );
    assert_not_finished(&board, "s1");
}

#[test]
fn a_session_write_sets_neither_field() {
    let board = board_with_a_session();

    let written = json!({"finishedAt": "2026-01-01T00:00:00.000Z", "finishedNote": "made up"});
    board.sb_ok(&["session", "s1", &written.to_string()]);
    assert_not_finished(&board, "s1");

    say_finished(&board, "s1", &["the session's own"]);
    let before = fields(&board, "s1");
    let cleared = json!({"finishedAt": null, "finishedNote": "made up"});
    board.sb_ok(&["session", "s1", &cleared.to_string()]);
    assert_eq!(fields(&board, "s1"), before);
}

#[test]
fn a_session_without_a_board_is_refused_and_given_none() {
    let board = board_with_a_session();

    let output = finished(&board, "nobody", &["done"]);

    assert_eq!(output.code, Some(1), "{output:?}");
    assert!(output.stderr.contains("nobody"), "{output:?}");
    assert!(!board.board_file("nobody").exists());
}

#[test]
fn the_event_log_records_the_call_without_its_line() {
    let board = board_with_a_session();

    say_finished(&board, "s1", &["a line of its own"]);

    let log = fs::read_to_string(board.state_file("events.jsonl")).expect("the event log");
    let entry: Value = log
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("a JSON entry"))
        .find(|entry| entry["event"] == "session_finished")
        .expect("an entry of the call");
    assert_eq!(entry["session"], "s1");
    assert!(!log.contains("a line of its own"), "{log}");
}

fn launched(world: &LinkedWorld) -> HookedSession<'_> {
    let session = HookedSession::launch(world, "work", Location::Host);
    session.start();
    session
}

fn turn_started_at(world: &LinkedWorld, sid: &str) -> Value {
    world.board.page_session(sid)["derivedState"]["turnStartedAt"].clone()
}

#[test]
fn a_call_is_kept_to_the_end_of_its_turn_and_forgotten_at_the_next_prompt() {
    let world = hooked_world();
    let session = launched(&world);
    let (board, sid) = (&world.board, session.sid.as_str());
    session.fire(hook_sample("UserPromptSubmit--plain"));
    let started = turn_started_at(&world, sid);

    say_finished(board, sid, &["shipped"]);

    let (at, _) = fields(board, sid);
    let parsed = |value: &Value| time::parse(value.as_str().expect("a time")).expect("a timestamp");
    assert!(parsed(&at) >= parsed(&started), "{at} {started}");
    for input in [
        hook_sample("PreToolUse--bash-description"),
        by_agent(hook_sample("PreToolUse--bash-description"), AGENT),
        hook_sample("Stop--plain"),
    ] {
        session.fire(input);
        assert_finished(board, sid, "shipped");
    }
    assert_eq!(turn_started_at(&world, sid), started);

    session.fire(hook_sample("UserPromptSubmit--plain"));

    assert_ne!(turn_started_at(&world, sid), started);
    assert_not_finished(board, sid);
    let stored: Value =
        serde_json::from_slice(&fs::read(board.board_file(sid)).expect("the board file"))
            .expect("a JSON board");
    assert!(stored["session"].get("finishedAt").is_none(), "{stored}");
    session.quit();
}

#[test]
fn a_typed_answer_that_begins_a_turn_forgets_the_call() {
    let world = hooked_world();
    let session = launched(&world);
    let (board, sid) = (&world.board, session.sid.as_str());
    session.fire(hook_sample("UserPromptSubmit--plain"));
    board.item(
        sid,
        "choice",
        &json!({"kind": "decision", "status": "open", "title": "The choice"}),
    );
    say_finished(board, sid, &["asked"]);
    session.fire(hook_sample("Stop--plain"));

    board.hand_back(sid, "choice", &json!({"answer": "A"}));
    let prompt = session.next_prompt();
    assert_finished(board, sid, "asked");
    session.submit(&prompt);

    assert_not_finished(board, sid);
    session.quit();
}

#[test]
fn a_restart_of_the_server_before_the_next_turn_changes_nothing() {
    let world = hooked_world();
    let session = launched(&world);
    let (board, sid) = (&world.board, session.sid.as_str());
    session.fire(hook_sample("UserPromptSubmit--plain"));
    say_finished(board, sid, &["shipped"]);

    board.stop_serving();
    board.start_serving();

    session.fire(hook_sample("Stop--plain"));
    assert_finished(board, sid, "shipped");
    session.fire(hook_sample("UserPromptSubmit--plain"));
    assert_not_finished(board, sid);
    session.quit();
}
