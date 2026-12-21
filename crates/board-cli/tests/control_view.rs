//! The page of a Control view, end to end: a real board server, real session hosts linked to
//! sessions of the board and running stand-in programs, and a client of the terminal WebSocket in
//! the place of the page.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::num::NonZeroU16;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use common::AT_ONCE;
use pty::{
    ControlView, LAUNCH_SIZE, LINE_PROGRAM, LINE_PROGRAM_EXIT, LinkedSession, LinkedWorld,
    PATIENCE, RAW_RECORDER, SCREEN_DRAWN, SCREEN_WORDS, ViewFrame, contains, path_arg, report_dir,
    screen_stand_in, size_stand_in, wait_for_line, wait_until,
};
use serde_json::{Value, json};

/// The size the page asks for, which differs from the launching terminal's.
const ASKED: (u16, u16) = (100, 30);

/// What the program of [`size_stand_in`] reports once the session has [`ASKED`] for its size.
const ASKED_LINE: &str = "30 100";

/// How long a test waits to see that something did not happen.
const QUIET: Duration = Duration::from_millis(500);

/// A time within the wait before a gone page's size is handed over, which is 5 seconds.
const BEFORE_THE_WAIT_ENDS: Duration = Duration::from_secs(3);

/// A time that reaches past that wait.
const AFTER_THE_WAIT_ENDS: Duration = Duration::from_secs(8);

/// How long the board waits for a sign of life from a page before it ends the page's connection.
const SILENCE_LIMIT: Duration = Duration::from_secs(6);

/// How long the session host waits after the page that owns the size has gone before it hands the
/// size to the launching terminal.
const HAND_OVER_WAIT: Duration = Duration::from_secs(5);

/// The time a loaded machine may add to the limit and the wait together.
const MARGIN: Duration = Duration::from_secs(3);

/// How long a test watches a page that keeps reading, which is longer than the limit and the wait
/// together, with a margin; the board sends it a frame about every 2 seconds meanwhile.
const WATCHED: Duration = Duration::from_secs(16);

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

/// Launches a session whose program reports its terminal's size to `sizes` each time it changes,
/// and waits until it is ready.
fn launch_size_stand_in(world: &LinkedWorld, name: &str, sizes: &Path) -> LinkedSession {
    let session = world.launch(name, &size_stand_in(sizes), &[]);
    session.terminal.wait_for(b"READY");
    session
}

/// What the program of [`size_stand_in`] reports for the launching terminal's size.
fn launch_line() -> String {
    format!("{} {}", LAUNCH_SIZE.rows, LAUNCH_SIZE.cols)
}

/// The lines the program of [`size_stand_in`] has reported so far.
fn reported(sizes: &Path) -> Vec<String> {
    fs::read_to_string(sizes)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Makes the page take the size [`ASKED`] and waits until it has it and the program is told.
fn take_the_size(view: &mut ControlView, sizes: &Path) {
    let (cols, rows) = ASKED;
    view.send_fit(cols, rows);
    view.wait_for(|frame| frame.is_responder(true));
    view.wait_for(|frame| frame.is_size(cols, rows));
    wait_for_line(sizes, ASKED_LINE);
}

/// Every frame the page is sent within `duration`.
fn frames_within(view: &mut ControlView, duration: Duration) -> Vec<ViewFrame> {
    let deadline = Instant::now() + duration;
    let mut frames = Vec::new();
    while let Some(frame) = view.next(deadline.saturating_duration_since(Instant::now())) {
        frames.push(frame);
    }
    frames
}

/// Asserts that `frames` change neither who is the responder nor the session size from `cols` by
/// `rows`.
fn assert_size_kept(frames: &[ViewFrame], cols: u16, rows: u16) {
    for frame in frames {
        assert!(
            !frame.is("responder") && (!frame.is("size") || frame.is_size(cols, rows)),
            "{frame} in {frames:#?}"
        );
    }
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

/// The event with its time and its page connection left out, which is what differs from run to
/// run, and the page connection's number, which must be a positive integer.
fn without_connection(event: &Value) -> (u64, Value) {
    let mut event = without_time(event);
    let connection = event
        .as_object_mut()
        .expect("an event is an object")
        .remove("connection")
        .and_then(|connection| connection.as_u64())
        .filter(|connection| *connection > 0)
        .expect("the page connection is a positive integer");
    (connection, event)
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
fn a_page_takes_the_size_it_asks_for_and_gives_it_back_to_the_launching_terminal_with_release() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "released", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    view.send_release();

    view.wait_for(|frame| frame.is_responder(false));
    view.wait_for(|frame| frame.is_size(LAUNCH_SIZE.cols, LAUNCH_SIZE.rows));
    wait_for_line(&sizes, &launch_line());
    thread::sleep(QUIET);
    assert_eq!(reported(&sizes), [ASKED_LINE, &launch_line()]);
}

#[test]
fn typing_at_the_launching_terminal_still_takes_the_size_from_the_page() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "typed-over", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    session.terminal.write(b"x");

    view.wait_for(|frame| frame.is_responder(false));
    view.wait_for(|frame| frame.is_size(LAUNCH_SIZE.cols, LAUNCH_SIZE.rows));
    wait_for_line(&sizes, &launch_line());
}

#[test]
fn a_page_closing_its_connection_gives_the_size_back_after_the_wait() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "closed", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    view.close();

    thread::sleep(BEFORE_THE_WAIT_ENDS);
    assert_eq!(reported(&sizes), [ASKED_LINE]);
    wait_for_line(&sizes, &launch_line());
    thread::sleep(QUIET);
    assert_eq!(reported(&sizes), [ASKED_LINE, &launch_line()]);
}

#[test]
fn a_page_owning_the_size_that_goes_silent_loses_its_connection_and_the_size_goes_back() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "frozen", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    view.stop_reading();
    let silent_since = Instant::now();
    let gives_up = SILENCE_LIMIT + HAND_OVER_WAIT + MARGIN;
    wait_until(
        || reported(&sizes).contains(&launch_line()),
        gives_up,
        &format!("the program to be told the launching terminal's size within {gives_up:?}"),
    );
    let handed_over_after = silent_since.elapsed();

    assert!(
        handed_over_after >= HAND_OVER_WAIT,
        "the size went back after {handed_over_after:?}, before the wait of {HAND_OVER_WAIT:?}"
    );
    assert_eq!(reported(&sizes), [ASKED_LINE, &launch_line()]);
    view.resume_reading();
    view.wait_for_close();
}

#[test]
fn a_page_owning_the_size_that_keeps_reading_keeps_its_connection_and_the_size() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "reading", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);
    let (cols, rows) = ASKED;

    let frames = frames_within(&mut view, WATCHED);

    assert_size_kept(&frames, cols, rows);
    let alive = frames.iter().filter(|frame| frame.is("alive")).count();
    assert!(alive >= 6, "{alive} alive frames in {frames:#?}");
    assert_eq!(reported(&sizes), [ASKED_LINE]);
}

#[test]
fn a_release_sent_just_before_closing_gives_the_size_back_at_once() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "released-and-closed", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    view.send_release();
    view.close();

    wait_until(
        || reported(&sizes).contains(&launch_line()),
        BEFORE_THE_WAIT_ENDS,
        "the program to be told the launching terminal's size",
    );
    thread::sleep(QUIET);
    assert_eq!(reported(&sizes), [ASKED_LINE, &launch_line()]);
}

#[test]
fn a_page_reconnecting_within_the_wait_takes_the_size_back_and_the_program_is_told_nothing() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "reconnected", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    let dropped = Instant::now();
    drop(view);
    let mut view = open(&world, &session);
    let (cols, rows) = ASKED;
    view.send_fit(cols, rows);
    assert!(
        dropped.elapsed() < AT_ONCE,
        "the page took too long to return"
    );

    view.wait_for(|frame| frame.is_responder(true));
    let frames = frames_within(&mut view, AFTER_THE_WAIT_ENDS);
    assert_size_kept(&frames, cols, rows);
    assert_eq!(reported(&sizes), [ASKED_LINE]);
}

#[test]
fn the_page_used_last_owns_the_size_and_the_other_is_told_it_is_not_the_responder() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "shared", &sizes);
    let mut first = open(&world, &session);
    let mut second = open(&world, &session);
    take_the_size(&mut first, &sizes);
    let (cols, rows) = (90, 28);

    second.send_fit(cols, rows);

    second.wait_for(|frame| frame.is_responder(true));
    second.wait_for(|frame| frame.is_size(cols, rows));
    first.wait_for(|frame| frame.is_responder(false));
    first.wait_for(|frame| frame.is_size(cols, rows));
    let second_frames = frames_within(&mut second, AT_ONCE);
    let first_frames = frames_within(&mut first, QUIET);
    assert_size_kept(&second_frames, cols, rows);
    assert_size_kept(&first_frames, cols, rows);
    assert_eq!(reported(&sizes), [ASKED_LINE, "28 90"]);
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
    let (message_connection, message) = without_connection(&message);
    assert_eq!(
        message,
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
    let (key_input_connection, key_input) = without_connection(&key_input);
    assert_eq!(
        key_input,
        json!({
            "event": "key_input",
            "session": session.sid,
            "name": session.name,
            "remote": "127.0.0.1",
        })
    );
    assert_eq!(message_connection, key_input_connection);
    let log = fs::read_to_string(world.board.state_file("events.jsonl")).expect("the event log");
    for typed in ["zebra", "quartz", "marmalade", "7a6562", "quit"] {
        assert!(!log.contains(typed), "{typed} is in {log}");
    }
}

#[test]
fn focus_and_mouse_reports_alone_are_not_logged_as_typing_and_do_not_use_up_the_allowance() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "reports", &report);
    let mut view = open(&world, &session);
    let focus = b"\x1b[I\x1b[O";
    let mouse = b"\x1b[<0;10;5M\x1b[<0;10;5m";

    view.send_input(focus);
    view.send_input(mouse);

    wait_for_input_ending(&report, mouse);
    thread::sleep(QUIET);
    assert_eq!(world.board.events(Some("key_input")), Vec::<Value>::new());
    assert_eq!(
        fs::read(&report).expect("the program's input"),
        [focus.as_slice(), mouse].concat()
    );
    // The reports did not use up the once-a-minute allowance.
    view.send_input(b"k");
    wait_for_input_ending(&report, b"k");
    world.board.wait_for_events("key_input", 1, PATIENCE);
    end_screen(&mut view, &mut session);
    assert_eq!(world.board.events(Some("key_input")).len(), 1);
}

#[test]
fn a_key_is_logged_as_typing_with_the_number_of_its_page_connection() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "typed", &report);
    let mut view = open(&world, &session);

    view.send_input(b"k");

    wait_for_input_ending(&report, b"k");
    end_screen(&mut view, &mut session);
    let [key_input] = world
        .board
        .wait_for_events("key_input", 1, PATIENCE)
        .try_into()
        .expect("one key_input event");
    let (_, key_input) = without_connection(&key_input);
    assert_eq!(
        key_input,
        json!({
            "event": "key_input",
            "session": session.sid,
            "name": session.name,
            "remote": "127.0.0.1",
        })
    );
}

#[test]
fn reports_sent_in_one_frame_with_a_key_are_logged_as_typing() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "mixed", &report);
    let mut view = open(&world, &session);
    let mixed = b"\x1b[I\x1b[<0;10;5Mk\x1b[<0;10;5m\x1b[O";

    view.send_input(mixed);

    wait_for_input_ending(&report, mixed);
    world.board.wait_for_events("key_input", 1, PATIENCE);
    thread::sleep(QUIET);
    assert_eq!(world.board.events(Some("key_input")).len(), 1);
    end_screen(&mut view, &mut session);
}

#[test]
fn each_page_connection_of_the_same_address_has_a_number_of_its_own() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "two", &report);
    let mut first = open(&world, &session);
    let mut second = open(&world, &session);

    first.send_input(b"a");
    wait_for_input_ending(&report, b"a");
    second.send_input(b"b");
    wait_for_input_ending(&report, b"ab");

    let events = world.board.wait_for_events("key_input", 2, PATIENCE);
    let numbers: Vec<u64> = events
        .iter()
        .map(|event| without_connection(event).0)
        .collect();
    assert_eq!(numbers.len(), 2, "{events:#?}");
    assert_ne!(numbers[0], numbers[1]);
    end_screen(&mut second, &mut session);
    drop(first);
}

#[test]
fn a_message_is_logged_with_the_number_of_its_page_connection() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "said", &report);
    let mut view = open(&world, &session);

    view.send_message("hello");

    wait_for_input_ending(&report, b"\r");
    end_screen(&mut view, &mut session);
    let [message] = world
        .board
        .wait_for_events("message", 1, PATIENCE)
        .try_into()
        .expect("one message event");
    let (_, message) = without_connection(&message);
    assert_eq!(message["text"], "hello");
}
