//! The page of a Control view, end to end: a real board server, real session hosts linked to
//! sessions of the board and running stand-in programs, and a client of the terminal WebSocket in
//! the place of the page.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::num::NonZeroU16;
use std::path::Path;

use pty::{
    ControlView, LAUNCH_SIZE, LINE_PROGRAM, LINE_PROGRAM_EXIT, LinkedSession, LinkedWorld,
    PATIENCE, RAW_RECORDER, SCREEN_DRAWN, SCREEN_WORDS, ViewFrame, contains, path_arg, report_dir,
    screen_stand_in, size_stand_in, wait_for_line, wait_until,
};
use serde_json::{Value, json};

/// The size the page asks for, which differs from the launching terminal's.
const ASKED: (u16, u16) = (100, 30);

/// Launches a session whose program draws the screen stand-in's screen and records the input it is
/// sent in `report`, and waits until it has drawn.
fn launch_screen(world: &LinkedWorld, name: &str, report: &Path) -> LinkedSession {
    let session = world.launch(name, &screen_stand_in(report), &[]);
    session.terminal.wait_for(SCREEN_DRAWN.as_bytes());
    session
}

/// Opens the terminal of `session` and takes the catch-up, up to the frame that tells whether the
/// page is the responder.
fn open(world: &LinkedWorld, session: &LinkedSession) -> ControlView {
    let mut view = ControlView::connect(world.board.port, &session.sid);
    view.wait_for(|frame| frame.is("responder"));
    view
}

/// Waits until the program's input in `report` ends with `end`, and returns it.
fn wait_for_input_ending(report: &Path, end: &[u8]) -> Vec<u8> {
    let mut input = Vec::new();
    wait_until(
        || {
            input = fs::read(report).unwrap_or_default();
            input.ends_with(end)
        },
        PATIENCE,
        "the program to be sent the input",
    );
    input
}

/// Tells the program of the screen stand-in to end, and checks that it did.
fn end_screen(view: &mut ControlView, session: &mut LinkedSession) {
    view.send_input(b"quit");
    assert_eq!(session.launcher.wait().code(), Some(0));
}

/// Sends `text` as a message to a program that records its input in `report`, and returns what
/// the program was sent for it.
fn message_as_input(
    world: &LinkedWorld,
    session: &mut LinkedSession,
    report: &Path,
    text: &str,
) -> Vec<u8> {
    let mut view = open(world, session);

    view.send_message(text);

    wait_for_input_ending(report, b"\r");
    view.send_input(b"quit");
    assert_eq!(session.launcher.wait().code(), Some(0));
    let input = fs::read(report).expect("the program's input");
    input[..input.len() - b"quit".len()].to_vec()
}

fn assert_words_drawn(bytes: &[u8]) {
    let count = |count| NonZeroU16::new(count).expect("a terminal has rows and columns");
    let mut emulator = vt100::Parser::new(count(LAUNCH_SIZE.rows), count(LAUNCH_SIZE.cols), 0);
    emulator.process(bytes);
    for (row, column, text) in SCREEN_WORDS {
        let width = u16::try_from(text.len()).expect("a short word");
        let at_place = emulator
            .screen()
            .rows(column - 1, width)
            .nth(usize::from(row - 1))
            .expect("the row is on the screen");
        assert_eq!(at_place, text, "{}", emulator.screen().contents());
    }
}

/// The event with its time left out, which is what differs from run to run.
fn without_time(event: &Value) -> Value {
    let mut event = event.clone();
    event
        .as_object_mut()
        .expect("an event is an object")
        .remove("at");
    event
}

#[test]
fn a_joining_page_is_sent_a_reset_the_size_the_snapshot_and_that_it_is_not_the_responder() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let mut session = launch_screen(&world, "joined", &reports.path().join("input"));

    let mut view = ControlView::connect(world.board.port, &session.sid);
    view.wait_for(|frame| frame.is("responder"));

    let frames = view.frames();
    assert_eq!(frames[0], ViewFrame::Json(json!({"type": "reset"})));
    assert!(
        frames[1].is_size(LAUNCH_SIZE.cols, LAUNCH_SIZE.rows),
        "{}",
        frames[1]
    );
    let (snapshot, responder) = frames[2..].split_at(frames.len() - 3);
    assert!(
        snapshot
            .iter()
            .all(|frame| matches!(frame, ViewFrame::Bytes(_)))
    );
    assert!(responder[0].is_responder(false), "{}", responder[0]);
    assert_words_drawn(view.bytes());
    end_screen(&mut view, &mut session);
}

#[test]
fn a_joined_page_is_sent_the_programs_output_as_it_is_written() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let mut session = world.launch("lively", LINE_PROGRAM, &[path_arg(reports.path())]);
    session.terminal.wait_for(b"READY");
    let mut view = open(&world, &session);
    let joined = view.frames().len();

    session.terminal.write(b"typed here\r");

    view.wait_for_bytes(b"heard:typed here");
    let live: Vec<u8> = view.frames()[joined..]
        .iter()
        .filter_map(|frame| match frame {
            ViewFrame::Bytes(bytes) => Some(bytes.as_slice()),
            ViewFrame::Json(_) => None,
        })
        .flatten()
        .copied()
        .collect();
    assert!(contains(&live, b"heard:typed here\r\n"));
    view.send_input(b"quit\r");
    assert_eq!(
        session.launcher.wait().code(),
        Some(LINE_PROGRAM_EXIT.into())
    );
}

#[test]
fn a_message_reaches_a_program_in_bracketed_paste_as_one_paste_and_enter() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "pasted", &report);

    let input = message_as_input(
        &world,
        &mut session,
        &report,
        "first line\n\tsecond ✓ line\n",
    );

    assert_eq!(
        input,
        "\x1b[200~first line\n\tsecond ✓ line\n\x1b[201~\r".as_bytes()
    );
}

#[test]
fn a_message_reaches_a_program_without_bracketed_paste_as_its_text_and_enter() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = world.launch("typed-out", RAW_RECORDER, &[path_arg(&report)]);
    session.terminal.wait_for(b"READY");

    let input = message_as_input(
        &world,
        &mut session,
        &report,
        "first line\n\tsecond ✓ line\n",
    );

    assert_eq!(input, "first line\n\tsecond ✓ line\n\r".as_bytes());
}

#[test]
fn input_bytes_reach_the_program_unchanged() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "keys", &report);
    let mut view = open(&world, &session);
    let keys = "\x1b[1;5C\x1b[A żółw \u{1}\u{7f}".as_bytes();

    view.send_input(keys);

    wait_for_input_ending(&report, keys);
    end_screen(&mut view, &mut session);
    assert_eq!(
        fs::read(&report).expect("the program's input"),
        [keys, b"quit"].concat()
    );
}

#[test]
fn a_fit_gives_the_page_the_size_it_asks_for_until_the_launching_terminal_types() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = world.launch("fitted", &size_stand_in(&sizes), &[]);
    session.terminal.wait_for(b"READY");
    let mut view = open(&world, &session);
    let (cols, rows) = ASKED;

    view.send_fit(cols, rows);

    view.wait_for(|frame| frame.is_responder(true));
    view.wait_for(|frame| frame.is_size(cols, rows));
    wait_for_line(&sizes, &format!("{rows} {cols}"));

    session.terminal.write(b"x");

    view.wait_for(|frame| frame.is_responder(false));
    view.wait_for(|frame| frame.is_size(LAUNCH_SIZE.cols, LAUNCH_SIZE.rows));
    wait_for_line(
        &sizes,
        &format!("{} {}", LAUNCH_SIZE.rows, LAUNCH_SIZE.cols),
    );
}

#[test]
fn a_configured_host_name_opens_the_terminal() {
    let world = LinkedWorld::with_env(&[("SESSION_BOARD_HOST_NAMES", "board.test")]);
    let reports = report_dir();
    let mut session = launch_screen(&world, "named", &reports.path().join("input"));
    let host = format!("board.test:{}", world.board.port);

    let mut view = ControlView::connect_as(
        world.board.port,
        &session.sid,
        &host,
        Some(&format!("http://{host}")),
    );

    view.wait_for(|frame| frame.is("responder"));
    assert_words_drawn(view.bytes());
    end_screen(&mut view, &mut session);
}

#[test]
fn messages_and_the_first_input_are_logged_and_the_input_bytes_are_not() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "logged", &report);
    let mut view = open(&world, &session);
    let text = "run the tests\nand report";

    for typed in [b"zebra".as_slice(), b"-quartz", b"-marmalade"] {
        view.send_input(typed);
    }
    view.send_message(text);
    wait_for_input_ending(&report, b"\r");
    end_screen(&mut view, &mut session);

    let [message] = world
        .board
        .wait_for_events("message", 1, PATIENCE)
        .try_into()
        .expect("one message event");
    assert_eq!(
        without_time(&message),
        json!({
            "event": "message",
            "session": session.sid,
            "name": session.name,
            "remote": "127.0.0.1",
            "text": text,
        })
    );
    let [key_input] = world
        .board
        .wait_for_events("key_input", 1, PATIENCE)
        .try_into()
        .expect("one key_input event");
    assert_eq!(
        without_time(&key_input),
        json!({
            "event": "key_input",
            "session": session.sid,
            "name": session.name,
            "remote": "127.0.0.1",
        })
    );
    let log = fs::read_to_string(world.board.state_file("events.jsonl")).expect("the event log");
    for typed in ["zebra", "quartz", "marmalade", "7a6562", "quit"] {
        assert!(!log.contains(typed), "{typed} is in {log}");
    }
}
