//! A viewer that joins a running session is shown its current screen at once: a desktop viewer
//! through `attach`, a browser viewer through the snapshot it is sent, and a viewer whose queue
//! overflowed through the snapshot that follows its resynchronisation. Each screen is checked by
//! feeding what the viewer received to a terminal emulator and comparing it with an emulator fed
//! what the program wrote.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::num::NonZeroU16;
use std::path::Path;

use board_session_host::Size;
use board_session_host::protocol::{Message, Role};

use crate::pty::{
    self, PATIENCE, Peer, Sandbox, Terminal, chatty_stand_in, contains, launch_args, path_arg,
    report_dir, screen_stand_in, wait_until,
};

const SIZE: Size = Size { cols: 80, rows: 24 };
/// A terminal 20 columns and 5 rows larger than the session.
const LARGER: Size = Size {
    cols: 100,
    rows: 29,
};
const TOO_SMALL: Size = Size { cols: 60, rows: 20 };
/// What ends a snapshot of a screen whose program is not inside a synchronized update.
const END_OF_SNAPSHOT: &[u8] = b"\x1b[?2026l";
const SCREEN_MODES: &[&[u8]] = &[
    b"\x1b[?1049h",
    b"\x1b[?2004h",
    b"\x1b[?1002h",
    b"\x1b[?1006h",
];

/// A line that is longer than the session is wide, so that it wraps, with a bold red part.
const LONG_LINE: &str = "wrapped text runs on past the right edge of the session so that its row is \
    continued on the next one, and a viewer that is wider shows both as the session does";

/// Draws [`LONG_LINE`] from the fifth column of the third row, in bold red from its middle on,
/// prints `THE END` on the tenth row, and exits 0 after a line of input.
fn wrapping_stand_in() -> String {
    let (before, after) = LONG_LINE.split_at(LONG_LINE.len() / 2);
    format!(
        "#!/bin/sh\n\
         stty raw -echo\n\
         printf '\\033[2J\\033[3;5H%s\\033[1;31m%s\\033[0m' '{before}' '{after}'\n\
         printf '\\033[10;1HTHE END'\n\
         read -r line\n"
    )
}

/// The screen stand-in, with a handler of window size changes that records the size it is told in
/// `winch` in the directory given as its first argument.
fn screen_stand_in_reporting_size(report: &Path) -> String {
    let screen = screen_stand_in(report);
    let body = screen.strip_prefix("#!/bin/sh\n").expect("a shell script");
    format!("#!/bin/sh\ntrap 'stty size >>\"$1/winch\"' WINCH\n{body}")
}

fn emulator(size: Size) -> vt100::Parser {
    let count = |count| NonZeroU16::new(count).expect("a terminal has rows and columns");
    vt100::Parser::new(count(size.rows), count(size.cols), 0)
}

/// What a terminal of `size` shows after it was written `bytes`.
fn shown_after(size: Size, bytes: &[u8]) -> vt100::Parser {
    let mut parser = emulator(size);
    parser.process(bytes);
    parser
}

/// Asserts that two screens of the same size show the same cells, with the same attributes, the
/// cursor in the same place and the same modes the emulator follows.
fn assert_same_screen(actual: &vt100::Screen, expected: &vt100::Screen) {
    assert_eq!(actual.size(), expected.size());
    assert_eq!(actual.contents(), expected.contents());
    let (rows, cols) = expected.size();
    assert_same_cells(actual, expected, rows.get(), cols.get());
    assert_eq!(actual.cursor_position(), expected.cursor_position());
    assert_eq!(actual.hide_cursor(), expected.hide_cursor());
    assert_eq!(actual.alternate_screen(), expected.alternate_screen());
    assert_eq!(actual.bracketed_paste(), expected.bracketed_paste());
    assert_eq!(actual.mouse_protocol_mode(), expected.mouse_protocol_mode());
    assert_eq!(
        actual.mouse_protocol_encoding(),
        expected.mouse_protocol_encoding()
    );
}

/// Asserts that the first `rows` rows and `cols` columns of the two screens hold the same cells.
fn assert_same_cells(actual: &vt100::Screen, expected: &vt100::Screen, rows: u16, cols: u16) {
    for row in 0..rows {
        for col in 0..cols {
            assert_eq!(
                actual.cell(row, col),
                expected.cell(row, col),
                "the cells at row {}, column {} differ in\n{}\nand\n{}",
                row + 1,
                col + 1,
                actual.contents(),
                expected.contents()
            );
        }
    }
}

/// Asserts that every cell of `screen` outside its top left `rows` by `cols` cells is blank.
fn assert_blank_outside(screen: &vt100::Screen, rows: u16, cols: u16) {
    let (screen_rows, screen_cols) = screen.size();
    let blank = emulator(Size { cols: 1, rows: 1 });
    let blank = blank.screen().cell(0, 0).expect("a cell");
    for row in 0..screen_rows.get() {
        for col in 0..screen_cols.get() {
            if row >= rows || col >= cols {
                assert_eq!(
                    screen.cell(row, col),
                    Some(blank),
                    "row {}, column {} is not blank in\n{}",
                    row + 1,
                    col + 1,
                    screen.contents()
                );
            }
        }
    }
}

/// Asserts that each of the words the screen stand-in draws is on `screen` at its place.
fn assert_words_drawn(screen: &vt100::Screen) {
    for (row, column, text) in pty::SCREEN_WORDS {
        let width = u16::try_from(text.len()).expect("a short word");
        let at_place = screen
            .rows(column - 1, width)
            .nth(usize::from(row - 1))
            .expect("the row is on the screen");
        assert_eq!(at_place, text, "{}", screen.contents());
    }
}

/// Takes `peer`'s messages up to and including the first that `last` accepts.
fn take_through(peer: &mut Peer, mut last: impl FnMut(&Message) -> bool) -> Vec<Message> {
    let mut taken = Vec::new();
    loop {
        let message = peer
            .next(PATIENCE)
            .unwrap_or_else(|| panic!("the messages stopped after {}", taken.len()));
        let done = last(&message);
        taken.push(message);
        if done {
            return taken;
        }
    }
}

/// Connects to session `name` as a server, makes the connection a browser viewer and returns it
/// with the messages of its catch-up, up to the one that tells whether it is the responder.
fn join_browser(sandbox: &Sandbox, name: &str) -> (Peer, Vec<Message>) {
    let mut browser = Peer::connect(sandbox, name, Role::Server);
    browser.info();
    browser.join();
    let caught_up = take_through(&mut browser, |message| {
        matches!(message, Message::Responder { .. })
    });
    (browser, caught_up)
}

/// What a viewer's terminal shows after it was sent `messages` and a terminal of `size` joined at
/// the start of the first: a `Resync` drops what the terminal showed before it.
fn replay(size: Size, messages: &[Message]) -> vt100::Parser {
    let mut parser = emulator(size);
    for message in messages {
        match message {
            Message::Output(bytes) | Message::Snapshot(bytes) => parser.process(bytes),
            Message::Resync => parser = emulator(size),
            _ => {}
        }
    }
    parser
}

/// The bytes of the snapshots among `messages`.
fn snapshot_bytes(messages: &[Message]) -> Vec<u8> {
    messages
        .iter()
        .filter_map(|message| match message {
            Message::Snapshot(bytes) => Some(bytes.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .concat()
}

/// Waits until what `terminal` showed after it was last shown `marker` ends a snapshot.
fn wait_for_snapshot_after(terminal: &Terminal, marker: &[u8]) -> Vec<u8> {
    let after_marker = |shown: &[u8]| {
        let start = shown
            .windows(marker.len())
            .rposition(|window| window == marker)
            .map_or(shown.len(), |start| start + marker.len());
        shown[start..].ends_with(END_OF_SNAPSHOT)
    };
    wait_until(
        || after_marker(&terminal.output()),
        PATIENCE,
        "the terminal to be shown a snapshot",
    );
    terminal.output()
}

/// The notice a desktop viewer of size `viewer` is shown in session `name` of size `session`.
fn notice(name: &str, viewer: Size, session: Size) -> Vec<u8> {
    format!(
        "\x1b[0m\x1b[H\x1b[2Jagent-board: this terminal is {}x{}, smaller than session {name} at \
         {}x{}.\r\nType here to give the session this terminal's size, or make the window larger.",
        viewer.cols, viewer.rows, session.cols, session.rows
    )
    .into_bytes()
}

/// Starts `script` as the program of session `name` on a launching terminal of [`SIZE`], with the
/// directory `reports` as its argument.
fn launch(sandbox: &Sandbox, name: &str, script: &str, reports: &Path) -> (Terminal, pty::Running) {
    sandbox.stand_in("claude", script);
    let terminal = Terminal::new(SIZE);
    let launcher = sandbox.start(&terminal, launch_args(name, &[path_arg(reports)]));
    (terminal, launcher)
}

/// Ends the screen stand-in and the session, and waits for the launcher.
fn quit_screen_stand_in(launching: &Terminal, launcher: &mut pty::Running) {
    launching.write(b"quit");
    assert_eq!(launcher.wait().code(), Some(0));
}

#[test]
fn attach_shows_the_current_screen_at_once_without_telling_the_program_of_a_size_change() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, mut launcher) = launch(
        &sandbox,
        "current",
        &screen_stand_in_reporting_size(&reports.path().join("input")),
        reports.path(),
    );
    let drawn = launching.wait_for(pty::SCREEN_DRAWN.as_bytes());
    launching.hang_up();
    let viewer = Terminal::new(SIZE);

    let mut attach = sandbox.attach(&viewer, "current");

    let shown = viewer.wait_for(END_OF_SNAPSHOT);
    for mode in SCREEN_MODES {
        assert!(contains(&shown, mode), "{}", shown.escape_ascii());
    }
    assert!(
        contains(&shown, pty::SCREEN_TITLE.as_bytes()),
        "{}",
        shown.escape_ascii()
    );
    let actual = shown_after(SIZE, &shown);
    let expected = shown_after(SIZE, &drawn);
    assert_words_drawn(actual.screen());
    assert!(actual.screen().alternate_screen());
    assert_same_screen(actual.screen(), expected.screen());

    // The program handles a size change once it has finished with the input it is waiting for.
    viewer.write(b"xy");
    wait_until(
        || fs::read(reports.path().join("input")).is_ok_and(|input| input == b"xy"),
        PATIENCE,
        "the program to be sent the input",
    );
    assert!(
        !reports.path().join("winch").exists(),
        "the program was told a size"
    );
    viewer.write(b"quit");
    assert_eq!(attach.wait().code(), Some(0));
    assert_eq!(launcher.wait().code(), Some(0));
}

#[test]
fn a_browser_viewers_snapshot_reproduces_the_screen_and_the_modes() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch(
        &sandbox,
        "browsed",
        &screen_stand_in(&reports.path().join("input")),
        reports.path(),
    );
    let drawn = launching.wait_for(pty::SCREEN_DRAWN.as_bytes());

    let (mut browser, caught_up) = join_browser(&sandbox, "browsed");

    let info = browser.info();
    assert_eq!(info.size, SIZE);
    let snapshot = snapshot_bytes(&caught_up);
    assert!(snapshot.ends_with(END_OF_SNAPSHOT));
    let actual = shown_after(info.size, &snapshot);
    let expected = shown_after(SIZE, &drawn);
    assert_words_drawn(actual.screen());
    assert!(actual.screen().alternate_screen());
    assert_eq!(
        actual.screen().cursor_position(),
        (
            0,
            u16::try_from(pty::SCREEN_DRAWN.len()).expect("a short word")
        )
    );
    assert_same_screen(actual.screen(), expected.screen());
    for mode in SCREEN_MODES {
        assert!(contains(&snapshot, mode), "{}", snapshot.escape_ascii());
    }
    quit_screen_stand_in(&launching, &mut launcher);
}

#[test]
fn a_snapshot_of_a_claude_session_has_no_row_above_the_screen() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch(
        &sandbox,
        "scrolled",
        "#!/bin/sh\n\
         i=1\n\
         while [ \"$i\" -le 60 ]; do echo \"row $i.\"; i=$((i + 1)); done\n\
         printf DONE\n\
         read -r line\n",
        reports.path(),
    );
    launching.wait_for(b"DONE");

    let (_browser, caught_up) = join_browser(&sandbox, "scrolled");

    // The last row of the screen is the one `DONE` is on.
    let first_on_screen = 60 - usize::from(SIZE.rows) + 2;
    let snapshot = snapshot_bytes(&caught_up);
    for number in 1..=60 {
        assert_eq!(
            contains(&snapshot, format!("row {number}.").as_bytes()),
            number >= first_on_screen,
            "row {number} in {}",
            snapshot.escape_ascii()
        );
    }
    launching.write(b"\r");
    assert_eq!(launcher.wait().code(), Some(0));
}

#[test]
fn a_resynchronised_viewer_gets_the_screen_back() {
    const LINE: usize = 1024;
    // Half as much again as a viewer's queue holds, so that the stalled viewer's queue overflows.
    const LINES: usize = 6 * 1024;
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch(
        &sandbox,
        "resynchronised",
        &chatty_stand_in(LINE, LINES),
        reports.path(),
    );
    launching.wait_for(b"READY");
    let (mut slow, mut slow_log) = join_browser(&sandbox, "resynchronised");
    let (mut fast, mut fast_log) = join_browser(&sandbox, "resynchronised");

    slow.stop_reading();
    launching.write(b"go\n");
    let mut tail = Vec::new();
    fast_log.extend(take_through(&mut fast, |message| {
        if let Message::Output(bytes) = message {
            tail.extend_from_slice(bytes);
            tail.drain(..tail.len().saturating_sub(b"DONE".len()));
        }
        tail.ends_with(b"DONE")
    }));
    slow.resume_reading();
    launching.write(b"\n");
    let ended = |message: &Message| matches!(message, Message::Exit { .. });
    fast_log.extend(take_through(&mut fast, ended));
    slow_log.extend(take_through(&mut slow, ended));

    assert!(
        slow_log.contains(&Message::Resync),
        "the viewer that stopped reading was not resynchronised"
    );
    assert!(
        !fast_log.contains(&Message::Resync),
        "the viewer that kept reading was resynchronised"
    );
    let expected = replay(SIZE, &fast_log);
    assert!(
        expected.screen().contents().contains("DONE"),
        "{}",
        expected.screen().contents()
    );
    let actual = replay(SIZE, &slow_log);
    assert_same_screen(actual.screen(), expected.screen());
    assert_eq!(launcher.wait().code(), Some(0));
}

#[test]
fn a_larger_viewer_sees_the_session_in_its_top_left() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) =
        launch(&sandbox, "wrapped", &wrapping_stand_in(), reports.path());
    let drawn = launching.wait_for(b"THE END");
    let viewer = Terminal::new(LARGER);

    let mut attach = sandbox.attach(&viewer, "wrapped");

    let shown = viewer.wait_for(END_OF_SNAPSHOT);
    let expected = shown_after(SIZE, &drawn);
    assert!(
        expected.screen().row_wrapped(2),
        "the line does not wrap: {}",
        expected.screen().contents()
    );
    let actual = shown_after(LARGER, &shown);
    assert_same_cells(actual.screen(), expected.screen(), SIZE.rows, SIZE.cols);
    assert_blank_outside(actual.screen(), SIZE.rows, SIZE.cols);
    assert_eq!(
        actual.screen().cursor_position(),
        expected.screen().cursor_position()
    );
    assert_eq!(
        actual.screen().rows(0, SIZE.cols).nth(2),
        expected.screen().rows(0, SIZE.cols).nth(2),
    );

    launching.write(b"\n");
    assert_eq!(launcher.wait().code(), Some(0));
    assert_eq!(attach.wait().code(), Some(0));
}

#[test]
fn a_viewer_that_fits_again_is_caught_up() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch(
        &sandbox,
        "outgrown",
        &screen_stand_in(&reports.path().join("input")),
        reports.path(),
    );
    let drawn = launching.wait_for(pty::SCREEN_DRAWN.as_bytes());
    let viewer = Terminal::new(TOO_SMALL);
    let mut attach = sandbox.attach(&viewer, "outgrown");
    let notice = notice("outgrown", TOO_SMALL, SIZE);
    viewer.wait_for(&notice);

    viewer.set_size(SIZE);

    let shown = wait_for_snapshot_after(&viewer, &notice);
    let actual = shown_after(SIZE, &shown);
    let expected = shown_after(SIZE, &drawn);
    assert_words_drawn(actual.screen());
    assert!(actual.screen().alternate_screen());
    assert_same_screen(actual.screen(), expected.screen());
    quit_screen_stand_in(&launching, &mut launcher);
    assert_eq!(attach.wait().code(), Some(0));
}
