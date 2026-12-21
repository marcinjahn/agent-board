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
use board_session_host::snapshot::{SnapshotEngine, Snapshotter, Vt100Engine};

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
