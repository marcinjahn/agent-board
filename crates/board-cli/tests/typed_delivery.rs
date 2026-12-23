//! Typed delivery end to end: what the user hands back on a real board server reaches the program
//! of a real session host.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use pty::{
    ControlView, HookedSession, LINE_PROGRAM, LinkedSession, LinkedWorld, Location, PATIENCE,
    hook_sample, hooked_world, path_arg, report_dir, wait_until,
};
use serde_json::{Value, json};

/// How long a test waits to see that nothing is typed.
const QUIET: Duration = Duration::from_millis(500);

/// A board whose sessions take deliveries.
fn world() -> LinkedWorld {
    let world = LinkedWorld::new();
    world.sandbox.choose_hook_set("whole");
    world
}

fn launch(world: &LinkedWorld, reports: &Path) -> LinkedSession {
    let session = world.launch("work", LINE_PROGRAM, &[path_arg(reports)]);
    session.terminal.wait_for(b"READY");
    session
}

/// Adds the decision `item`, titled as its id, and answers it. Returns its message.
fn answer(world: &LinkedWorld, sid: &str, item: &str) -> String {
    world.board.item(
        sid,
        item,
        &json!({"kind": "decision", "status": "open", "title": item}),
    );
    world.board.hand_back(sid, item, &json!({"answer": "A"}));
    let shown: Value = world.board.page_item(sid, item);
    let reference = &shown["user"]["seq"];
    format!(
        "Board: my answer to \"{item}\": A [[board:{}-{reference}]]",
        &sid[..8]
    )
}

fn typed(reports: &Path) -> Vec<String> {
    fs::read_to_string(reports.join("input"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// `message` as [`LINE_PROGRAM`] records it, which turns bracketed paste on.
fn pasted(message: &str) -> String {
    format!("\u{1b}[200~{message}\u{1b}[201~")
}

fn until_typed(reports: &Path, expected: &[String]) {
    wait_until(
        || typed(reports).len() >= expected.len(),
        PATIENCE,
        "the messages to be typed",
    );
    assert_eq!(typed(reports), expected);
}

#[test]
fn the_answers_of_the_user_reach_the_program_in_order_before_any_session_event() {
    let world = world();
    let reports = report_dir();
    let session = launch(&world, reports.path());

    let expected: Vec<String> = ["first", "second", "third"]
        .iter()
        .map(|item| pasted(&answer(&world, &session.sid, item)))
        .collect();

    until_typed(reports.path(), &expected);
    assert_eq!(world.board.events(Some("typed_sent")).len(), 3);
    assert_eq!(world.board.events(Some("typed_failed")).len(), 0);
}

#[test]
fn an_answer_is_typed_whatever_the_session_is_doing() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "work", Location::Host);
    session.start();
    for (number, (sample, state)) in [
        (None, "your_turn"),
        (Some("UserPromptSubmit--plain"), "working"),
        (Some("PreToolUse--ask-user-question"), "blocked"),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(sample) = sample {
            session.fire(hook_sample(sample));
        }
        let shown = world.board.page_session(&session.sid);
        assert_eq!(shown["derivedState"]["state"], state);

        let line = answer(&world, &session.sid, &format!("item{number}"));

        session.wait_until_typed(&line);
    }
    session.quit();
}

#[test]
fn an_answer_left_by_a_stopped_server_is_typed_once_by_the_next() {
    let world = world();
    let reports = report_dir();
    let session = launch(&world, reports.path());
    let mut page = ControlView::connect(world.board.port, &session.sid);
    page.wait_for(|frame| frame.is("responder"));
    page.send_hold_prompt();
    page.send_input(b"draft\r");
    until_typed(reports.path(), &["draft".to_owned()]);
    let message = answer(&world, &session.sid, "pick");
    thread::sleep(QUIET);
    assert_eq!(typed(reports.path()), ["draft"]);

    world.board.stop_serving();
    assert_eq!(typed(reports.path()), ["draft"]);
    world.board.start_serving();
    let expected = ["draft".to_owned(), pasted(&message)];
    until_typed(reports.path(), &expected);

    world.board.stop_serving();
    world.board.start_serving();
    thread::sleep(QUIET);
    assert_eq!(typed(reports.path()), expected);
}
