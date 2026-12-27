#![allow(
    clippy::expect_used,
    reason = "the helpers fail the test when a recording cannot be read"
)]

//! A snapshot taken anywhere in a recorded session brings a fresh terminal to what a terminal that
//! followed the whole session shows. The engine is a parameter, so these tests judge any engine.

use std::num::NonZeroU16;
use std::path::PathBuf;

use board_session_host::Size;
use board_session_host::ledger::ModeLedger;
use board_session_host::recording::{RecordedKind, Recording};
use board_session_host::snapshot::{
    SHELL_SCROLLBACK_ROWS, SHELL_SNAPSHOT_BYTES, SnapshotEngine, Snapshotter, Vt100Engine,
};

const PLAIN_TEXT: &str = "plain-text";
const ALTERNATE_SCREEN: &str = "alternate-screen";
const SYNCHRONIZED_FRAME: &str = "synchronized-frame";
const SCROLL_REGION: &str = "scroll-region";
const SIZE_CHANGE: &str = "size-change";

const CASES: [&str; 5] = [
    PLAIN_TEXT,
    ALTERNATE_SCREEN,
    SYNCHRONIZED_FRAME,
    SCROLL_REGION,
    SIZE_CHANGE,
];

/// How much larger than the session the terminal is that a viewer may join from.
const LARGER_BY: Size = Size { cols: 20, rows: 5 };

fn vt100_engine(size: Size) -> Box<dyn SnapshotEngine> {
    Box::new(Vt100Engine::new(size))
}

fn recording(case: &str) -> Recording {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("recordings")
        .join(case);
    Recording::open(&dir).expect("a committed recording")
}

fn terminal(size: Size) -> vt100::Parser {
    let count = |count| NonZeroU16::new(count).expect("a session is never empty");
    vt100::Parser::new(count(size.rows), count(size.cols), 0)
}

fn resize(terminal: &mut vt100::Parser, size: Size) {
    let count = |count| NonZeroU16::new(count).expect("a session is never empty");
    terminal
        .screen_mut()
        .set_size(count(size.rows), count(size.cols));
}

/// The output length of a recording, which is where its end is.
fn end_of(case: &str) -> u64 {
    recording(case)
        .events()
        .iter()
        .map(|event| match &event.kind {
            RecordedKind::Output(bytes) => event.offset + bytes.len() as u64,
            _ => event.offset,
        })
        .max()
        .unwrap_or(0)
}

/// The offset of every event, deduplicated, in recording order.
fn event_offsets(case: &str) -> Vec<u64> {
    let mut offsets: Vec<u64> = recording(case)
        .events()
        .iter()
        .map(|event| event.offset)
        .collect();
    offsets.dedup();
    offsets
}

/// A session replayed up to an offset: a reference terminal and a mode ledger that followed the
/// raw output, and the snapshotter under test that followed the same output.
struct Replayed {
    size: Size,
    terminal: vt100::Parser,
    ledger: ModeLedger,
    snapshotter: Snapshotter,
}

/// Replays `case` up to `offset` bytes of output, applying the size changes recorded up to there.
fn replay(engine: &impl Fn(Size) -> Box<dyn SnapshotEngine>, case: &str, offset: u64) -> Replayed {
    let mut replayed: Option<Replayed> = None;
    for event in recording(case).into_events() {
        if event.offset > offset {
            break;
        }
        match event.kind {
            RecordedKind::Start(size) => {
                replayed = Some(Replayed {
                    size,
                    terminal: terminal(size),
                    ledger: ModeLedger::new(),
                    snapshotter: Snapshotter::with_engine(size, engine(size)),
                });
            }
            RecordedKind::Output(bytes) => {
                let session = replayed.as_mut().expect("output after the start");
                let available = usize::try_from(offset - event.offset).expect("a small recording");
                let chunk = &bytes[..bytes.len().min(available)];
                session.terminal.process(chunk);
                session.ledger.feed(chunk);
                session.snapshotter.feed(chunk);
            }
            RecordedKind::Size(size) => {
                let session = replayed.as_mut().expect("a size change after the start");
                session.size = size;
                resize(&mut session.terminal, size);
                session.ledger.clear_scroll_region();
                session.snapshotter.resize(size);
            }
            RecordedKind::Owner { .. } | RecordedKind::End(_) => {}
        }
    }
    replayed.expect("a recording with a start")
}

/// Every cell position of a screen of `size`, zero-based.
fn cells(size: Size) -> impl Iterator<Item = (u16, u16)> {
    (0..size.rows).flat_map(move |row| (0..size.cols).map(move |col| (row, col)))
}

/// The attributes the next character would be drawn with.
fn drawing_attributes(screen: &vt100::Screen) -> impl PartialEq + std::fmt::Debug {
    (
        screen.fgcolor(),
        screen.bgcolor(),
        screen.bold(),
        screen.dim(),
        screen.italic(),
        screen.underline(),
        screen.inverse(),
    )
}

fn fed(stream: &[u8]) -> ModeLedger {
    let mut ledger = ModeLedger::new();
    ledger.feed(stream);
    ledger
}

/// Asserts that a fresh terminal of the session's size, fed only the snapshot taken after `offset`
/// bytes of `case`, shows the same screen, cursor and modes as a terminal that followed the
/// session up to there.
fn assert_snapshot_matches(
    engine: impl Fn(Size) -> Box<dyn SnapshotEngine>,
    case: &str,
    offset: u64,
) {
    let replayed = replay(&engine, case, offset);
    let snapshot = replayed.snapshotter.snapshot();
    let mut joined = terminal(replayed.size);
    joined.process(&snapshot);
    let joined_ledger = fed(&snapshot);
    let at = format!("{case} at {offset}");

    let (expected, actual) = (replayed.terminal.screen(), joined.screen());
    for (row, col) in cells(replayed.size) {
        assert_eq!(
            actual.cell(row, col),
            expected.cell(row, col),
            "{at}: the cell at row {row}, column {col}"
        );
    }
    assert_eq!(
        drawing_attributes(actual),
        drawing_attributes(expected),
        "{at}: the drawing attributes"
    );
    assert_eq!(
        actual.cursor_position(),
        expected.cursor_position(),
        "{at}: the cursor"
    );
    assert_eq!(
        actual.hide_cursor(),
        expected.hide_cursor(),
        "{at}: the cursor's visibility"
    );
    assert_eq!(
        actual.alternate_screen(),
        expected.alternate_screen(),
        "{at}: the alternate screen"
    );
    assert_eq!(
        joined_ledger.scroll_region(),
        replayed.ledger.scroll_region(),
        "{at}: the scroll region"
    );
    assert_eq!(
        joined_ledger.in_synchronized_update(),
        replayed.ledger.in_synchronized_update(),
        "{at}: the synchronized update"
    );
    assert_eq!(
        String::from_utf8_lossy(&joined_ledger.replay()),
        String::from_utf8_lossy(&replayed.ledger.replay()),
        "{at}: the modes"
    );
}

/// Asserts that a terminal larger than the session, fed only the snapshot taken after `offset`
/// bytes of `case`, shows the session's cells in its top-left corner and nothing elsewhere.
fn assert_snapshot_fits_a_larger_terminal(
    engine: impl Fn(Size) -> Box<dyn SnapshotEngine>,
    case: &str,
    offset: u64,
) {
    let replayed = replay(&engine, case, offset);
    let larger = Size {
        cols: replayed.size.cols + LARGER_BY.cols,
        rows: replayed.size.rows + LARGER_BY.rows,
    };
    let mut joined = terminal(larger);
    joined.process(&replayed.snapshotter.snapshot());
    let blank = terminal(larger);

    let (expected, actual) = (replayed.terminal.screen(), joined.screen());
    for (row, col) in cells(larger) {
        let inside = row < replayed.size.rows && col < replayed.size.cols;
        let wanted = if inside {
            expected.cell(row, col)
        } else {
            blank.screen().cell(row, col)
        };
        assert_eq!(
            actual.cell(row, col),
            wanted,
            "{case} at {offset}: the cell at row {row}, column {col}"
        );
    }
}

#[test]
fn every_committed_recording_is_readable() {
    for case in CASES {
        assert!(end_of(case) > 0, "{case}");
    }
}

#[test]
fn a_snapshot_at_the_end_of_every_recording_matches_the_session() {
    for case in CASES {
        assert_snapshot_matches(vt100_engine, case, end_of(case));
    }
}

#[test]
fn a_snapshot_after_a_frame_closes_its_update_and_one_in_the_middle_leaves_it_open() {
    let [_, after_first_frame, _, inside_second_frame, ..] = event_offsets(SYNCHRONIZED_FRAME)[..]
    else {
        panic!("the frames are recorded in separate chunks");
    };

    for (offset, open) in [(after_first_frame, false), (inside_second_frame, true)] {
        let replayed = replay(&vt100_engine, SYNCHRONIZED_FRAME, offset);
        let snapshot = replayed.snapshotter.snapshot();

        assert_eq!(
            replayed.ledger.in_synchronized_update(),
            open,
            "at {offset}"
        );
        assert_eq!(!snapshot.ends_with(b"\x1b[?2026l"), open, "at {offset}");
        assert_snapshot_matches(vt100_engine, SYNCHRONIZED_FRAME, offset);
    }
}

#[test]
fn a_snapshot_at_every_byte_matches_the_session() {
    for case in CASES {
        for offset in 0..=end_of(case) {
            assert_snapshot_matches(vt100_engine, case, offset);
        }
    }
}

#[test]
fn a_snapshot_fits_a_terminal_larger_than_the_session() {
    for case in [PLAIN_TEXT, ALTERNATE_SCREEN] {
        for offset in 0..=end_of(case) {
            assert_snapshot_fits_a_larger_terminal(vt100_engine, case, offset);
        }
    }
}

const SHELL_SIZE: Size = Size { cols: 40, rows: 10 };
/// A full-screen program drawing over a shell.
const PROGRAM: &[u8] = b"\x1b[?1049h\x1b[2J\x1b[3;5H\x1b[7mprogram\x1b[0m\x1b[5;6H";
const LEAVE_PROGRAM: &[u8] = b"\x1b[?1049l";

/// A shell session of `size` that wrote `output`, and a terminal with as much scrollback that
/// followed it.
fn shell(size: Size, output: &[u8]) -> (Snapshotter, vt100::Parser) {
    let mut snapshotter = Snapshotter::for_shell(size);
    snapshotter.feed(output);
    let mut followed = terminal_with_scrollback(size, SHELL_SCROLLBACK_ROWS);
    followed.process(output);
    (snapshotter, followed)
}

fn terminal_with_scrollback(size: Size, rows: usize) -> vt100::Parser {
    let count = |count| NonZeroU16::new(count).expect("a session is never empty");
    vt100::Parser::new(count(size.rows), count(size.cols), rows)
}

/// A terminal of `size` with more scrollback than a snapshot fills, that was sent `snapshot`.
fn joined(size: Size, snapshot: &[u8]) -> vt100::Parser {
    let mut joined = terminal_with_scrollback(size, 2 * SHELL_SCROLLBACK_ROWS);
    joined.process(snapshot);
    joined
}

/// `lines` coloured lines and a prompt behind which the cursor stays.
fn shell_output(lines: usize) -> Vec<u8> {
    (1..=lines)
        .map(|line| {
            let (text, background) = (line % 8, line % 200 + 16);
            format!("\x1b[3{text}mline {line}\x1b[0m  \x1b[1;48;5;{background}mend\x1b[0m\r\n")
        })
        .chain(["\x1b[1;32m$\x1b[0m typed".to_owned()])
        .collect::<Vec<_>>()
        .concat()
        .into_bytes()
}

/// What `read` makes of every row above the screen, oldest first, while it is the top row.
fn rows_above<T>(terminal: &mut vt100::Parser, read: impl Fn(&vt100::Screen) -> T) -> Vec<T> {
    let screen = terminal.screen_mut();
    let rows = (1..=screen.scrollback_len())
        .rev()
        .map(|offset| {
            screen.set_scrollback(offset);
            read(screen)
        })
        .collect();
    screen.set_scrollback(0);
    rows
}

fn cells_above(terminal: &mut vt100::Parser) -> Vec<Vec<vt100::Cell>> {
    rows_above(terminal, |screen| {
        let (_, cols) = screen.size();
        (0..cols.get())
            .map(|col| screen.cell(0, col).expect("a cell").clone())
            .collect()
    })
}

/// The text above the screen by line: rows that wrap into each other are one.
fn lines_above(terminal: &mut vt100::Parser) -> Vec<String> {
    let rows = rows_above(terminal, |screen| {
        let (_, cols) = screen.size();
        let text = screen.rows(0, cols.get()).next().expect("a row");
        (text, screen.row_wrapped(0))
    });
    let mut lines: Vec<String> = Vec::new();
    let mut continued = false;
    for (text, wraps) in rows {
        match lines.last_mut() {
            Some(line) if continued => line.push_str(&text),
            _ => lines.push(text),
        }
        continued = wraps;
    }
    lines
}

/// Asserts that two terminals of `size` show the same screen, cursor and drawing attributes.
fn assert_same_screen(actual: &vt100::Screen, expected: &vt100::Screen, size: Size, case: &str) {
    for (row, col) in cells(size) {
        assert_eq!(
            actual.cell(row, col),
            expected.cell(row, col),
            "{case}: the cell at row {row}, column {col}"
        );
    }
    assert_eq!(
        actual.cursor_position(),
        expected.cursor_position(),
        "{case}: the cursor"
    );
    assert_eq!(
        drawing_attributes(actual),
        drawing_attributes(expected),
        "{case}: the drawing attributes"
    );
    assert_eq!(
        actual.alternate_screen(),
        expected.alternate_screen(),
        "{case}: the alternate screen"
    );
}

/// The numbers of lines the shells below print: fewer rows above the screen than the screen has,
/// more, and more than a snapshot has.
const LINE_COUNTS: [usize; 3] = [13, 60, SHELL_SCROLLBACK_ROWS + 500];

#[test]
fn a_shells_snapshot_brings_back_the_rows_above_the_screen_and_the_screen() {
    for lines in LINE_COUNTS {
        let case = format!("{lines} lines");
        let mut output = shell_output(lines);
        output.extend_from_slice(b"\x1b[4;35m");
        let (snapshotter, mut followed) = shell(SHELL_SIZE, &output);

        let mut joined = joined(SHELL_SIZE, &snapshotter.snapshot());

        assert_same_screen(joined.screen(), followed.screen(), SHELL_SIZE, &case);
        let above = cells_above(&mut joined);
        let rows = (lines + 1 - usize::from(SHELL_SIZE.rows)).min(SHELL_SCROLLBACK_ROWS);
        assert_eq!(above.len(), rows, "{case}");
        assert!(
            above == cells_above(&mut followed),
            "{case}: the rows above"
        );
    }
}

#[test]
fn under_a_full_screen_program_a_shells_snapshot_keeps_what_is_there_after_it() {
    for lines in LINE_COUNTS {
        let case = format!("{lines} lines");
        let output = [shell_output(lines).as_slice(), PROGRAM].concat();
        let (mut snapshotter, mut followed) = shell(SHELL_SIZE, &output);

        let mut joined_under = joined(SHELL_SIZE, &snapshotter.snapshot());
        assert_same_screen(joined_under.screen(), followed.screen(), SHELL_SIZE, &case);

        joined_under.process(LEAVE_PROGRAM);
        followed.process(LEAVE_PROGRAM);
        snapshotter.feed(LEAVE_PROGRAM);
        let mut joined_after = joined(SHELL_SIZE, &snapshotter.snapshot());

        let above = cells_above(&mut followed);
        for joined in [&mut joined_under, &mut joined_after] {
            assert_same_screen(joined.screen(), followed.screen(), SHELL_SIZE, &case);
            assert!(above == cells_above(joined), "{case}: the rows above");
        }
    }
}

#[test]
fn a_scroll_region_of_a_shell_does_not_disturb_the_rows_above_the_screen() {
    let output = [shell_output(60).as_slice(), b"\x1b[3;6r\x1b[4;2H"].concat();
    let (snapshotter, mut followed) = shell(SHELL_SIZE, &output);
    let snapshot = snapshotter.snapshot();

    let mut joined = joined(SHELL_SIZE, &snapshot);

    assert_eq!(fed(&snapshot).scroll_region(), Some((3, 6)));
    assert_same_screen(joined.screen(), followed.screen(), SHELL_SIZE, "region");
    assert_eq!(cells_above(&mut joined), cells_above(&mut followed));
}

#[test]
fn a_line_above_the_screen_stays_the_line_it_was() {
    const NARROW: Size = Size { cols: 10, rows: 3 };
    let cases: [(&str, &str, &[&str]); 9] = [
        (
            "a line over three rows",
            "abcdefghijKLMNOPQRSTuvw",
            &["abcdefghijKLMNOPQRSTuvw"],
        ),
        (
            "a line that fills its row",
            "abcdefghij\r\nKL",
            &["abcdefghij", "KL"],
        ),
        (
            "a double-width letter in the last two columns",
            "abcdefgh\u{4e2d}KL",
            &["abcdefgh\u{4e2d}KL"],
        ),
        (
            "a double-width letter that does not fit in the last column",
            "abcdefghi\u{4e2d}KL",
            &["abcdefghi", "\u{4e2d}KL"],
        ),
        (
            "a wrapped row whose last column was erased",
            "abcdefghijKL\x1b[A\x1b[10G\x1b[X\x1b[B",
            &["abcdefghi", "KL"],
        ),
        (
            "a wrapped row whose double-width letter at the end was erased",
            "abcdefgh\u{4e2d}KL\x1b[A\x1b[9G\x1b[X\x1b[B",
            &["abcdefgh", "KL"],
        ),
        // The other half of the double-width letter becomes a space, so the row is still full.
        (
            "a wrapped row whose double-width letter at the end was half overwritten",
            "abcdefgh\u{4e2d}KL\x1b[A\x1b[9Gx\x1b[B",
            &["abcdefghx KL"],
        ),
        (
            "a continuation whose first column was erased",
            "abcdefghijKL\r\x1b[X",
            &["abcdefghij L"],
        ),
        (
            "a continuation that was erased",
            "abcdefghijKL\r\x1b[K",
            &["abcdefghij"],
        ),
    ];
    for (case, line, expected) in cases {
        let output = format!("{line}\r\nnext\r\n1\r\n2\r\n3");
        let (snapshotter, mut followed) = shell(NARROW, output.as_bytes());

        let mut joined = joined(NARROW, &snapshotter.snapshot());

        assert_eq!(
            lines_above(&mut joined),
            [expected, &["next"]].concat(),
            "{case}"
        );
        assert!(
            cells_above(&mut joined) == cells_above(&mut followed),
            "{case}: the rows above"
        );
    }
}

#[test]
fn in_a_narrower_session_the_rows_above_the_screen_are_cut_to_its_width() {
    let wide = Size { cols: 20, rows: 3 };
    let narrow = Size { cols: 10, rows: 3 };
    let (mut snapshotter, _) = shell(
        wide,
        "abcdefghijklmnopqrstUV\r\nabcdefghi\u{4e2d}z\r\nnext\r\n1\r\n2\r\n3".as_bytes(),
    );

    snapshotter.resize(narrow);

    let mut joined = joined(narrow, &snapshotter.snapshot());
    assert_eq!(
        lines_above(&mut joined),
        ["abcdefghij", "UV", "abcdefghi", "next"]
    );
}

#[test]
fn a_shells_snapshot_drops_the_oldest_rows_that_do_not_fit() {
    const WIDE: Size = Size {
        cols: 200,
        rows: 10,
    };
    /// More than one row of [`WIDE`] takes, with a colour of its own for every letter.
    const ROW_BYTES: usize = 200 * 16;
    let row = (0..200)
        .map(|col| format!("\x1b[38;5;{}mx", 100 + col % 100))
        .collect::<Vec<_>>()
        .concat();
    let output = (1..=400)
        .map(|number| format!("\x1b[0m{number}\r\n{row}\r\n"))
        .collect::<Vec<_>>()
        .concat();
    let (snapshotter, mut followed) = shell(WIDE, output.as_bytes());

    let snapshot = snapshotter.snapshot();

    assert!(snapshot.len() <= SHELL_SNAPSHOT_BYTES);
    assert!(snapshot.len() + ROW_BYTES > SHELL_SNAPSHOT_BYTES);
    let mut joined = joined(WIDE, &snapshot);
    assert_same_screen(joined.screen(), followed.screen(), WIDE, "the screen");
    let (sent, all) = (cells_above(&mut joined), cells_above(&mut followed));
    assert!(!sent.is_empty() && sent.len() < all.len());
    assert!(all.ends_with(&sent), "the newest rows");
}

#[test]
fn a_shells_snapshot_fits_a_terminal_larger_than_the_session() {
    let larger = Size {
        cols: SHELL_SIZE.cols + LARGER_BY.cols,
        rows: SHELL_SIZE.rows + LARGER_BY.rows,
    };
    let blank = terminal(larger);
    for lines in LINE_COUNTS {
        for program in [b"".as_slice(), PROGRAM] {
            let output = [shell_output(lines).as_slice(), program].concat();
            let (snapshotter, mut followed) = shell(SHELL_SIZE, &output);
            let mut joined = joined(larger, &snapshotter.snapshot());

            // The active screen, then the main one.
            for _ in 0..2 {
                for (row, col) in cells(larger) {
                    let inside = row < SHELL_SIZE.rows && col < SHELL_SIZE.cols;
                    let wanted = if inside { &followed } else { &blank };
                    assert_eq!(
                        joined.screen().cell(row, col),
                        wanted.screen().cell(row, col),
                        "{lines} lines: the cell at row {row}, column {col}"
                    );
                }
                assert_eq!(
                    joined.screen().cursor_position(),
                    followed.screen().cursor_position()
                );
                if program.is_empty() {
                    break;
                }
                joined.process(LEAVE_PROGRAM);
                followed.process(LEAVE_PROGRAM);
            }
        }
    }
}

#[test]
fn a_shells_snapshot_leaves_the_joining_terminals_own_history_alone() {
    let own = (1..=30)
        .map(|line| format!("own {line}\r\n"))
        .collect::<Vec<_>>()
        .concat();
    let (snapshotter, _) = shell(SHELL_SIZE, &shell_output(60));
    let mut terminal = joined(SHELL_SIZE, own.as_bytes());
    let before = lines_above(&mut terminal);

    terminal.process(&snapshotter.snapshot());

    assert_ne!(before, Vec::<String>::new());
    assert!(lines_above(&mut terminal).starts_with(&before));
}

/// The bytes are written out, so that a session that is no shell is known to get the active screen
/// alone, however many rows scrolled off it.
#[test]
fn a_snapshot_of_a_session_that_is_no_shell_is_its_active_screen_alone() {
    let mut snapshotter = Snapshotter::new(Size { cols: 12, rows: 3 });

    snapshotter.feed(b"one\r\ntwo\r\nthree\r\n\x1b[31mfour\x1b[0m\r\nfive");
    assert_eq!(
        String::from_utf8_lossy(&snapshotter.snapshot()),
        "\x1b[?2026h\x1b[0m\x1b[H\x1b[2J\x1b[1;1Hthree\x1b[0m\x1b[2;1H\x1b[31mfour\x1b[0m\
         \x1b[3;1Hfive\x1b[0m\x1b[?25h\x1b[3;5H\x1b[m\x1b[?2026l"
    );

    // The row that a taller screen gains is blank, where one with rows above it would bring one back.
    snapshotter.resize(Size { cols: 12, rows: 4 });
    assert_eq!(
        String::from_utf8_lossy(&snapshotter.snapshot()),
        "\x1b[?2026h\x1b[0m\x1b[H\x1b[2J\x1b[1;1H\x1b[2;1Hthree\x1b[0m\x1b[3;1H\x1b[31mfour\x1b[0m\
         \x1b[4;1Hfive\x1b[0m\x1b[?25h\x1b[4;5H\x1b[m\x1b[?2026l"
    );

    snapshotter.feed(b"\x1b[?1049h\x1b[2;2Hprogram");
    assert_eq!(
        String::from_utf8_lossy(&snapshotter.snapshot()),
        "\x1b[?2026h\x1b[?1049h\x1b[0m\x1b[H\x1b[2J\x1b[1;1H\x1b[2;1H\x1b[Cprogram\x1b[0m\
         \x1b[3;1H\x1b[4;1H\x1b[?25h\x1b[2;9H\x1b[m\x1b[?2026l"
    );
}
