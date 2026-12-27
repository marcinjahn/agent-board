//! Snapshots: the bytes that bring a joining terminal to a session's current modes and screen.

use std::num::NonZeroU16;

use crate::Size;
use crate::ledger::ModeLedger;

const BEGIN_SYNCHRONIZED_UPDATE: &[u8] = b"\x1b[?2026h";
const END_SYNCHRONIZED_UPDATE: &[u8] = b"\x1b[?2026l";
const CLEAR_SCREEN: &[u8] = b"\x1b[0m\x1b[H\x1b[2J";
const RESET_ATTRIBUTES: &[u8] = b"\x1b[0m";
/// Puts the cursor on the last row, however many rows the terminal has: a terminal stops the
/// cursor there.
const LAST_ROW: &[u8] = b"\x1b[9999;1H";
const LINE_BREAK: &[u8] = b"\r\n";

/// How many rows above the screen a shell's snapshot has at most.
pub const SHELL_SCROLLBACK_ROWS: usize = 2_000;
/// The most bytes of a shell's snapshot, unless its screen alone takes more. A viewer on a slow
/// connection has to receive a snapshot before the server gives it up.
pub const SHELL_SNAPSHOT_BYTES: usize = 500_000;

/// Keeps a session's screen by following its output, and draws it for a joining terminal.
///
/// The modes are not its concern: [`Snapshotter`] pairs it with a [`ModeLedger`].
pub trait SnapshotEngine: Send {
    /// Follows the program's output.
    fn feed(&mut self, bytes: &[u8]);
    /// Follows a change of the session size.
    fn resize(&mut self, size: Size);
    /// Bytes that clear the screen and draw the visible cells with their attributes.
    fn screen(&self) -> Vec<u8>;
    /// Bytes that put the cursor where it is, with its visibility and the current attributes.
    fn cursor(&self) -> Vec<u8>;
    /// Bytes that print the rows above the main screen and roll them off the terminal's screen, in
    /// at most `limit` bytes: the newest rows that fit. Nothing for an engine that keeps none.
    fn rows_above(&self, _limit: usize) -> Vec<u8> {
        Vec::new()
    }
    /// Bytes that clear the screen, draw the main screen and put its cursor where it is, also
    /// while the program is on the alternate screen. Nothing for an engine that cannot tell.
    fn main_screen(&self) -> Vec<u8> {
        Vec::new()
    }
}

/// A [`SnapshotEngine`] on the `vt100` crate.
pub struct Vt100Engine {
    parser: vt100::Parser,
}

impl Vt100Engine {
    /// An engine that keeps the screen and no row above it.
    #[must_use]
    pub fn new(size: Size) -> Self {
        Self::with_scrollback(size, 0)
    }

    /// An engine that also keeps the last `scrollback` rows above the screen.
    #[must_use]
    pub fn with_scrollback(size: Size, scrollback: usize) -> Self {
        let (rows, cols) = dimensions(size);
        Self {
            parser: vt100::Parser::new(rows, cols, scrollback),
        }
    }
}

/// Clears the screen and draws `rows` on it, each at its own absolute position rather than relying
/// on the joining terminal to wrap a soft-wrapped row at the session's width, which a wider
/// terminal would not do. A drawn row is followed by an attribute reset, because the next row is
/// formatted as if drawn from the default attributes.
fn draw(rows: impl Iterator<Item = String>) -> Vec<u8> {
    let mut out = CLEAR_SCREEN.to_vec();
    for (row, contents) in (1..).zip(rows) {
        out.extend_from_slice(format!("\x1b[{row};1H").as_bytes());
        if !contents.is_empty() {
            out.extend_from_slice(contents.as_bytes());
            out.extend_from_slice(RESET_ATTRIBUTES);
        }
    }
    out
}

/// The engine's rows and columns; a zero count is raised to 1.
fn dimensions(size: Size) -> (NonZeroU16, NonZeroU16) {
    let at_least_one = |count| NonZeroU16::new(count).unwrap_or(NonZeroU16::MIN);
    (at_least_one(size.rows), at_least_one(size.cols))
}

impl SnapshotEngine for Vt100Engine {
    fn feed(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    fn resize(&mut self, size: Size) {
        let (rows, cols) = dimensions(size);
        self.parser.screen_mut().set_size(rows, cols);
    }

    fn screen(&self) -> Vec<u8> {
        let screen = self.parser.screen();
        let (_, cols) = screen.size();
        draw(screen.rows_formatted(0, cols.get()))
    }

    fn cursor(&self) -> Vec<u8> {
        let screen = self.parser.screen();
        let mut out = screen.cursor_state_formatted().into_bytes();
        out.extend_from_slice(screen.attributes_formatted().as_bytes());
        out
    }

    /// The rows are formatted from the newest to the oldest, so that none is formatted that does
    /// not fit, save the first of them.
    ///
    /// A row that wraps has no line break after it: the terminal wraps it too, and knows the two
    /// rows as one line. The newest row has none either, and is rolled off with the others by one
    /// line break per row that is still on the screen.
    fn rows_above(&self, limit: usize) -> Vec<u8> {
        let screen = self.parser.screen();
        let (screen_rows, _) = screen.size();
        let screen_rows = usize::from(screen_rows.get());
        let Some(mut room) = limit.checked_sub(CLEAR_SCREEN.len() + LAST_ROW.len()) else {
            return Vec::new();
        };

        let mut newest_first = Vec::new();
        for row in screen.main_scrollback_rows_formatted().rev() {
            let mut bytes = row.contents.into_bytes();
            if !bytes.is_empty() {
                bytes.extend_from_slice(RESET_ATTRIBUTES);
            }
            if !newest_first.is_empty() && !row.wraps {
                bytes.extend_from_slice(LINE_BREAK);
            }
            let rolling_off = usize::from(newest_first.len() < screen_rows);
            let Some(left) = room.checked_sub(bytes.len() + rolling_off) else {
                break;
            };
            room = left;
            newest_first.push(bytes);
        }
        if newest_first.is_empty() {
            return Vec::new();
        }

        let on_screen = newest_first.len().min(screen_rows);
        let mut out = CLEAR_SCREEN.to_vec();
        out.extend(newest_first.into_iter().rev().flatten());
        out.extend_from_slice(LAST_ROW);
        out.resize(out.len() + on_screen, b'\n');
        out
    }

    fn main_screen(&self) -> Vec<u8> {
        let screen = self.parser.screen();
        let mut out = draw(screen.main_rows_formatted());
        out.extend_from_slice(screen.main_cursor_position_formatted().as_bytes());
        out.extend_from_slice(RESET_ATTRIBUTES);
        out
    }
}

/// Follows a session's output with a [`ModeLedger`] and a [`SnapshotEngine`] kept in step, and
/// composes snapshots from both.
pub struct Snapshotter {
    ledger: ModeLedger,
    engine: Box<dyn SnapshotEngine>,
    /// The most bytes of a snapshot that also has the rows above the screen and, under the
    /// alternate screen, the main one. `None` for snapshots of the active screen alone.
    history_limit: Option<usize>,
}

impl Snapshotter {
    /// A snapshotter on a [`Vt100Engine`] for a session of `size`.
    #[must_use]
    pub fn new(size: Size) -> Self {
        Self::with_engine(size, Box::new(Vt100Engine::new(size)))
    }

    /// A snapshotter for a shell of `size`, whose history is only in the rows above its screen: its
    /// snapshots have up to [`SHELL_SCROLLBACK_ROWS`] of them, in at most [`SHELL_SNAPSHOT_BYTES`].
    #[must_use]
    pub fn for_shell(size: Size) -> Self {
        Self::with_history(size, SHELL_SCROLLBACK_ROWS, SHELL_SNAPSHOT_BYTES)
    }

    fn with_history(size: Size, rows: usize, limit: usize) -> Self {
        let engine = Vt100Engine::with_scrollback(size, rows);
        Self {
            history_limit: Some(limit),
            ..Self::with_engine(size, Box::new(engine))
        }
    }

    /// A snapshotter on `engine`, which is resized to `size`.
    #[must_use]
    pub fn with_engine(size: Size, mut engine: Box<dyn SnapshotEngine>) -> Self {
        engine.resize(size);
        Self {
            ledger: ModeLedger::new(),
            engine,
            history_limit: None,
        }
    }

    /// Follows a chunk of the program's output.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.ledger.feed(bytes);
        self.engine.feed(bytes);
    }

    /// Follows a change of the session size. The terminal resets its scroll region when resized.
    pub fn resize(&mut self, size: Size) {
        self.engine.resize(size);
        self.ledger.clear_scroll_region();
    }

    #[must_use]
    pub fn ledger(&self) -> &ModeLedger {
        &self.ledger
    }

    /// Bytes that bring a terminal in default modes, of the session's size, to the session's
    /// current modes and screen.
    ///
    /// The snapshot is one synchronized update: the modes, the screen, the scroll region (after the
    /// cells, since drawing inside a region could scroll it, and before the cursor, since setting
    /// it homes the cursor), then the cursor. When the program is itself inside a synchronized
    /// update the snapshot leaves it open, for the program's own end of the update, arriving with
    /// its output, to close.
    ///
    /// A shell's history comes before the modes, because a scroll region or origin mode would break
    /// its printing. It never erases the terminal's scrollback, which may hold rows of the user's
    /// own.
    #[must_use]
    pub fn snapshot(&self) -> Vec<u8> {
        let active_screen = self.active_screen();
        let mut out = BEGIN_SYNCHRONIZED_UPDATE.to_vec();
        if let Some(limit) = self.history_limit {
            let room = limit.saturating_sub(out.len() + active_screen.len());
            out.extend_from_slice(&self.history(room));
        }
        out.extend_from_slice(&active_screen);
        out
    }

    /// The rows above the main screen, in what of `limit` the main screen leaves, and the main
    /// screen itself when the alternate one is drawn over it.
    fn history(&self, limit: usize) -> Vec<u8> {
        let main_screen = if self.ledger.on_alternate_screen() {
            self.engine.main_screen()
        } else {
            Vec::new()
        };
        let mut out = self
            .engine
            .rows_above(limit.saturating_sub(main_screen.len()));
        out.extend_from_slice(&main_screen);
        out
    }

    /// The modes, the active screen, the scroll region and the cursor, and the end of the update.
    fn active_screen(&self) -> Vec<u8> {
        let mut out = self.ledger.replay();
        out.extend_from_slice(&self.engine.screen());
        if let Some((top, bottom)) = self.ledger.scroll_region() {
            out.extend_from_slice(format!("\x1b[{top};{bottom}r").as_bytes());
        }
        out.extend_from_slice(&self.engine.cursor());
        if !self.ledger.in_synchronized_update() {
            out.extend_from_slice(END_SYNCHRONIZED_UPDATE);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    const SIZE: Size = Size { cols: 20, rows: 5 };

    /// What a [`StandInEngine`] was told, shared with the test that gave it away.
    #[derive(Default)]
    struct Log {
        fed: Vec<u8>,
        sizes: Vec<Size>,
    }

    /// An engine whose screen and cursor are markers, so a snapshot shows where each one went.
    struct StandInEngine {
        log: Arc<Mutex<Log>>,
    }

    impl SnapshotEngine for StandInEngine {
        fn feed(&mut self, bytes: &[u8]) {
            self.log
                .lock()
                .expect("the log")
                .fed
                .extend_from_slice(bytes);
        }

        fn resize(&mut self, size: Size) {
            self.log.lock().expect("the log").sizes.push(size);
        }

        fn screen(&self) -> Vec<u8> {
            b"<screen>".to_vec()
        }

        fn cursor(&self) -> Vec<u8> {
            b"<cursor>".to_vec()
        }
    }

    fn stand_in() -> (Snapshotter, Arc<Mutex<Log>>) {
        let log = Arc::new(Mutex::new(Log::default()));
        let engine = StandInEngine {
            log: Arc::clone(&log),
        };
        (Snapshotter::with_engine(SIZE, Box::new(engine)), log)
    }

    fn fed(stream: &[u8]) -> Snapshotter {
        let (mut snapshotter, _) = stand_in();
        snapshotter.feed(stream);
        snapshotter
    }

    #[test]
    fn a_snapshot_is_the_screen_then_the_cursor_in_one_synchronized_update() {
        let snapshotter = fed(b"");

        assert_eq!(
            snapshotter.snapshot(),
            b"\x1b[?2026h<screen><cursor>\x1b[?2026l"
        );
    }

    #[test]
    fn the_modes_come_before_the_screen() {
        let snapshotter = fed(b"\x1b[?2004h\x1b]2;alpha\x07");

        assert_eq!(
            snapshotter.snapshot(),
            b"\x1b[?2026h\x1b[?2004h\x1b]2;alpha\x1b\\<screen><cursor>\x1b[?2026l"
        );
    }

    #[test]
    fn the_alternate_screen_is_entered_before_the_screen_is_drawn() {
        let snapshotter = fed(b"\x1b[?1049h\x1b[>5u\x1b[?25l");

        assert_eq!(
            snapshotter.snapshot(),
            b"\x1b[?2026h\x1b[?1049h\x1b[>5u\x1b[?25l<screen><cursor>\x1b[?2026l"
        );
    }

    #[test]
    fn the_scroll_region_comes_between_the_screen_and_the_cursor() {
        let snapshotter = fed(b"\x1b[2;4r");

        assert_eq!(
            snapshotter.snapshot(),
            b"\x1b[?2026h<screen>\x1b[2;4r<cursor>\x1b[?2026l"
        );
    }

    #[test]
    fn inside_the_programs_synchronized_update_the_snapshot_leaves_the_update_open() {
        let mut snapshotter = fed(b"\x1b[?2026h");

        assert_eq!(snapshotter.snapshot(), b"\x1b[?2026h<screen><cursor>");

        snapshotter.feed(b"\x1b[?2026l");

        assert_eq!(
            snapshotter.snapshot(),
            b"\x1b[?2026h<screen><cursor>\x1b[?2026l"
        );
    }

    #[test]
    fn the_engine_and_the_ledger_follow_the_same_output() {
        let (mut snapshotter, log) = stand_in();

        snapshotter.feed(b"alpha\x1b[?2004h");

        assert_eq!(log.lock().expect("the log").fed, b"alpha\x1b[?2004h");
        assert!(snapshotter.ledger().bracketed_paste());
    }

    #[test]
    fn the_engine_starts_at_the_sessions_size() {
        let (_, log) = stand_in();

        assert_eq!(log.lock().expect("the log").sizes, [SIZE]);
    }

    #[test]
    fn a_resize_reaches_the_engine_and_clears_the_scroll_region() {
        let (mut snapshotter, log) = stand_in();
        snapshotter.feed(b"\x1b[2;4r");
        let larger = Size { cols: 30, rows: 8 };

        snapshotter.resize(larger);

        assert_eq!(log.lock().expect("the log").sizes, [SIZE, larger]);
        assert_eq!(snapshotter.ledger().scroll_region(), None);
        assert_eq!(
            snapshotter.snapshot(),
            b"\x1b[?2026h<screen><cursor>\x1b[?2026l"
        );
    }

    #[test]
    fn the_vt100_engine_draws_every_row_at_its_own_position() {
        let mut engine = Vt100Engine::new(Size { cols: 5, rows: 3 });

        engine.feed(b"alphabeta");

        assert_eq!(
            engine.screen(),
            b"\x1b[0m\x1b[H\x1b[2J\x1b[1;1Halpha\x1b[0m\x1b[2;1Hbeta\x1b[0m\x1b[3;1H"
        );
    }

    #[test]
    fn the_vt100_engine_does_not_carry_one_rows_attributes_into_the_next() {
        let mut engine = Vt100Engine::new(Size { cols: 5, rows: 2 });
        engine.feed(b"\x1b[3malpha\x1b[23m\r\nbeta");
        let count = |count| NonZeroU16::new(count).expect("a non-zero count");
        let mut terminal = vt100::Parser::new(count(2), count(5), 0);

        terminal.process(&engine.screen());

        let cell = terminal.screen().cell(1, 0).expect("a cell");
        assert_eq!(cell.contents(), "b");
        assert!(!cell.italic());
    }

    #[test]
    fn the_vt100_engine_puts_the_cursor_back_with_the_current_attributes() {
        let mut engine = Vt100Engine::new(Size { cols: 10, rows: 3 });

        engine.feed(b"\x1b[2;4H\x1b[1m\x1b[?25l");

        assert_eq!(engine.cursor(), b"\x1b[?25l\x1b[2;4H\x1b[m\x1b[1m");
    }

    #[test]
    fn the_engine_of_a_session_that_is_no_shell_keeps_no_row_above_the_screen() {
        let mut engine = Vt100Engine::new(SIZE);

        engine.feed(&numbered_rows(1..=30));

        assert_eq!(engine.parser.screen().scrollback_capacity(), 0);
        assert!(engine.rows_above(usize::MAX).is_empty());
    }

    /// Rows that say their number, each ended by a line break.
    fn numbered_rows(numbers: std::ops::RangeInclusive<usize>) -> Vec<u8> {
        numbers
            .map(|number| format!("row {number}\r\n"))
            .collect::<Vec<_>>()
            .concat()
            .into_bytes()
    }

    fn shell_with_limit(limit: usize, output: &[u8]) -> Snapshotter {
        let mut shell = Snapshotter::with_history(SIZE, 100, limit);
        shell.feed(output);
        shell
    }

    /// The text of the rows above the screen, oldest first, and of the screen, in a terminal of
    /// [`SIZE`] that was sent `snapshot`.
    fn shown_after(snapshot: &[u8]) -> (Vec<String>, String) {
        let (rows, cols) = dimensions(SIZE);
        let mut terminal = vt100::Parser::new(rows, cols, 1_000);
        terminal.process(snapshot);
        let screen = terminal.screen_mut();
        let on_screen = screen.contents();
        let above = (1..=screen.scrollback_len())
            .rev()
            .map(|offset| {
                screen.set_scrollback(offset);
                screen.rows(0, SIZE.cols).next().expect("a row")
            })
            .collect();
        (above, on_screen)
    }

    #[test]
    fn a_snapshot_at_its_limit_is_whole_and_one_byte_less_costs_only_the_oldest_row() {
        // Fewer rows above than the screen has, and more.
        for last in [7, 30] {
            let output = numbered_rows(1..=last);
            let whole = shell_with_limit(usize::MAX, &output).snapshot();
            let (all_above, on_screen) = shown_after(&whole);
            assert_eq!(all_above.first().map(String::as_str), Some("row 1"));

            let at_the_limit = shell_with_limit(whole.len(), &output).snapshot();
            let over_the_limit = shell_with_limit(whole.len() - 1, &output).snapshot();

            assert_eq!(at_the_limit, whole);
            assert!(over_the_limit.len() < whole.len());
            assert_eq!(
                shown_after(&over_the_limit),
                (all_above[1..].to_vec(), on_screen)
            );
        }
    }

    #[test]
    fn a_screen_larger_than_the_limit_is_sent_whole_with_no_row_above() {
        let output = numbered_rows(1..=30);
        let mut screen_alone = Snapshotter::new(SIZE);
        screen_alone.feed(&output);

        let snapshot = shell_with_limit(1, &output).snapshot();

        assert_eq!(snapshot, screen_alone.snapshot());
    }

    #[test]
    fn under_the_alternate_screen_the_limit_counts_the_main_screen_too() {
        let mut output = numbered_rows(1..=30);
        output.extend_from_slice(b"\x1b[?1049hprogram");
        let whole = shell_with_limit(usize::MAX, &output).snapshot();

        let over_the_limit = shell_with_limit(whole.len() - 1, &output).snapshot();

        assert!(over_the_limit.len() < whole.len());
        let left = |snapshot: &[u8]| shown_after(&[snapshot, b"\x1b[?1049l"].concat());
        let (all_above, on_screen) = left(&whole);
        assert_eq!(all_above.first().map(String::as_str), Some("row 1"));
        assert_eq!(left(&over_the_limit), (all_above[1..].to_vec(), on_screen));
    }

    fn vt100_cursor(engine: &Vt100Engine) -> (u16, u16) {
        engine.parser.screen().cursor_position()
    }

    #[test]
    fn setting_a_scroll_region_homes_the_cursor_to_the_top_left_of_the_screen() {
        let mut engine = Vt100Engine::new(Size { cols: 10, rows: 6 });

        engine.feed(b"\x1b[5;7H\x1b[2;4r");

        assert_eq!(vt100_cursor(&engine), (0, 0));
    }

    #[test]
    fn in_origin_mode_setting_a_scroll_region_homes_the_cursor_to_the_regions_top_left() {
        let mut engine = Vt100Engine::new(Size { cols: 10, rows: 6 });

        engine.feed(b"\x1b[?6h\x1b[5;7H\x1b[3;5r");

        assert_eq!(vt100_cursor(&engine), (2, 0));
    }

    #[test]
    fn a_scroll_region_whose_top_is_not_above_its_bottom_is_ignored() {
        let mut engine = Vt100Engine::new(Size { cols: 5, rows: 5 });
        engine.feed(b"a\r\nb\r\nc\r\nd\r\ne\x1b[2;4r\x1b[3;2H");

        engine.feed(b"\x1b[4;2r\x1b[3;3r");

        assert_eq!(vt100_cursor(&engine), (2, 1));
        // A line feed on the region's bottom row scrolls only rows 2 to 4.
        engine.feed(b"\x1b[4;1H\n");
        assert_eq!(
            engine.screen(),
            b"\x1b[0m\x1b[H\x1b[2J\x1b[1;1Ha\x1b[0m\x1b[2;1Hc\x1b[0m\x1b[3;1Hd\x1b[0m\x1b[4;1H\x1b[5;1He\x1b[0m"
        );
    }

    #[test]
    fn a_snapshot_after_a_scroll_region_is_set_leaves_the_cursor_homed() {
        let mut snapshotter = Snapshotter::new(SIZE);

        snapshotter.feed(b"alpha\r\nbeta\x1b[2;4r");

        let snapshot = snapshotter.snapshot();
        assert!(
            snapshot.ends_with(b"\x1b[2;4r\x1b[?25h\x1b[H\x1b[m\x1b[?2026l"),
            "{}",
            String::from_utf8_lossy(&snapshot)
        );
    }

    #[test]
    fn the_vt100_engine_raises_a_zero_size_to_one_cell() {
        let mut engine = Vt100Engine::new(Size { cols: 0, rows: 0 });
        engine.resize(Size { cols: 0, rows: 0 });

        engine.feed(b"a");

        assert_eq!(engine.screen(), b"\x1b[0m\x1b[H\x1b[2J\x1b[1;1Ha\x1b[0m");
    }
}
