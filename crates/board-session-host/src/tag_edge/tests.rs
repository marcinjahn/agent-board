#![allow(
    clippy::expect_used,
    reason = "the helpers fail the test when a recording cannot be read"
)]

use std::fmt::Write as _;
use std::num::NonZeroU16;
use std::path::PathBuf;

use board_core::session_tag::SessionTag;

use super::*;
use crate::recording::{RecordedKind, Recording};

const TAG: SessionTag = SessionTag::Sky;
const OTHER_TAG: SessionTag = SessionTag::Pink;

/// The session most streams are made for.
const SESSION: Size = Size { cols: 12, rows: 6 };

const SCROLLBACK: usize = 200;

/// The terminal that shows a session of `size` and the tag edge.
fn viewer(size: Size) -> Size {
    Size {
        rows: size.rows + 1,
        ..size
    }
}

fn count(count: u16) -> NonZeroU16 {
    NonZeroU16::new(count).expect("a terminal is never empty")
}

fn terminal(size: Size) -> vt100::Parser {
    vt100::Parser::new(count(size.rows), count(size.cols), SCROLLBACK)
}

/// A session shown by a plain terminal of its own size, and by one with the held row.
struct Pair {
    size: Size,
    tag: SessionTag,
    plain: vt100::Parser,
    edge: TagEdge,
    stepped: vt100::Parser,
}

impl Pair {
    fn new(size: Size) -> Self {
        Self {
            size,
            tag: TAG,
            plain: terminal(size),
            edge: TagEdge::new(viewer(size), TAG),
            stepped: terminal(viewer(size)),
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.plain.process(bytes);
        self.stepped.process(&self.edge.output(bytes));
    }

    fn resize(&mut self, size: Size) {
        self.size = size;
        self.plain
            .screen_mut()
            .set_size(count(size.rows), count(size.cols));
        self.stepped
            .screen_mut()
            .set_size(count(size.rows + 1), count(size.cols));
        self.stepped
            .process(&self.edge.change(viewer(size), self.tag));
    }

    /// Makes the step draw the line again, as another session tag does.
    fn redraw(&mut self) {
        self.tag = if self.tag == TAG { OTHER_TAG } else { TAG };
        self.stepped
            .process(&self.edge.change(viewer(self.size), self.tag));
    }

    /// Asserts that both terminals show the same above the held row, which shows the line unless
    /// the cursor waits to wrap.
    fn assert_same(&mut self, at: &str) {
        self.assert_same_but_the_cursor(at);
        assert_eq!(
            self.stepped.screen().cursor_position(),
            self.plain.screen().cursor_position(),
            "{at}: the cursor"
        );
    }

    fn assert_same_but_the_cursor(&mut self, at: &str) {
        let (plain, stepped) = (self.plain.screen(), self.stepped.screen());
        for row in 0..self.size.rows {
            for col in 0..self.size.cols {
                assert_eq!(
                    stepped.cell(row, col),
                    plain.cell(row, col),
                    "{at}: the cell at row {row}, column {col}"
                );
            }
            assert_eq!(
                stepped.row_wrapped(row),
                plain.row_wrapped(row),
                "{at}: whether row {row} goes on in the next"
            );
        }
        assert_eq!(
            drawing_attributes(stepped),
            drawing_attributes(plain),
            "{at}: the drawing attributes"
        );
        assert_eq!(
            stepped.alternate_screen(),
            plain.alternate_screen(),
            "{at}: the screen shown"
        );
        if !self.edge.owed.line {
            self.assert_line(at);
        }
        assert_eq!(
            rows_above(&mut self.stepped),
            rows_above(&mut self.plain),
            "{at}: the scrollback"
        );
    }

    fn assert_line(&self, at: &str) {
        let mut line = terminal(viewer(self.size));
        line.process(
            format!(
                "\x1b[{};1H\x1b[38;5;{}m{}",
                self.size.rows + 1,
                self.tag.colour(),
                LINE.to_string().repeat(usize::from(self.size.cols))
            )
            .as_bytes(),
        );
        for col in 0..self.size.cols {
            assert_eq!(
                self.stepped.screen().cell(self.size.rows, col),
                line.screen().cell(self.size.rows, col),
                "{at}: the held row, column {col}"
            );
        }
    }
}

/// The attributes the next character would be drawn with.
fn drawing_attributes(screen: &vt100::Screen) -> impl PartialEq + std::fmt::Debug + use<> {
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

/// The cells of every scrollback row, and whether the row goes on in the next.
fn rows_above(terminal: &mut vt100::Parser) -> Vec<(Vec<vt100::Cell>, bool)> {
    let screen = terminal.screen_mut();
    let (_, cols) = screen.size();
    let rows = (1..=screen.scrollback_len())
        .rev()
        .map(|offset| {
            screen.set_scrollback(offset);
            let cells = (0..cols.get())
                .map(|col| screen.cell(0, col).expect("a cell").clone())
                .collect();
            (cells, screen.row_wrapped(0))
        })
        .collect();
    screen.set_scrollback(0);
    rows
}

/// Holds a stream to the plain terminal in every way it can arrive: whole, cut in two at every
/// byte, byte by byte, and with the line drawn again after every byte.
fn assert_whole_above_the_held_row(name: &str, stream: &[u8]) {
    let mut whole = Pair::new(SESSION);
    whole.feed(stream);
    whole.assert_same(name);
    whole.assert_line(name);

    for cut in 0..=stream.len() {
        let mut pair = Pair::new(SESSION);
        pair.feed(&stream[..cut]);
        pair.assert_same(&format!("{name}, first {cut} bytes"));
        pair.feed(&stream[cut..]);
        pair.assert_same(&format!("{name}, cut at {cut}"));
    }

    let mut redrawn = Pair::new(SESSION);
    for (index, byte) in stream.iter().enumerate() {
        redrawn.feed(&[*byte]);
        redrawn.redraw();
        redrawn.assert_same(&format!("{name}, redrawn after byte {index}"));
    }
}

fn numbered_lines(lines: std::ops::RangeInclusive<u16>) -> String {
    lines.fold(String::new(), |mut text, line| {
        let _ = write!(text, "line {line}\r\n");
        text
    })
}

#[test]
fn lines_scroll_past_the_lower_edge() {
    let mut stream = numbered_lines(1..=20);
    stream.push_str("\x1b[31;44mred\n\n\nbelow\x1b[0m\x1b[7m\r\n\n");
    assert_whole_above_the_held_row("lines", stream.as_bytes());
}

#[test]
fn a_region_is_set_and_reset() {
    let stream = format!(
        "{}\x1b[2;4r\x1b[4;1Halpha\r\nbeta\r\ngamma\x1b[2S\x1b[1T\x1bM\x1b[r{}",
        numbered_lines(1..=9),
        numbered_lines(10..=20)
    );
    assert_whole_above_the_held_row("a region", stream.as_bytes());
}

#[test]
fn every_form_of_a_region_that_reaches_the_held_row_ends_above_it() {
    for region in [
        "r", "0;0r", ";r", "1;7r", "1;99r", "3;r", "3;70000r", "7;9r",
    ] {
        let stream = format!(
            "{}\x1b[2;4r\x1b[3;1H\x1b[{region}\x1b[6;1H{}",
            numbered_lines(1..=9),
            numbered_lines(10..=14)
        );
        assert_whole_above_the_held_row(region, stream.as_bytes());
    }
}

#[test]
fn a_region_reset_in_the_middle_of_a_long_chunk_keeps_the_lines_after_it() {
    let stream = format!(
        "{}\x1b[1;3r\x1b[3;1H{}\x1b[r\x1b[6;1H{}",
        numbered_lines(1..=30),
        numbered_lines(31..=60),
        numbered_lines(61..=99)
    );
    let mut pair = Pair::new(SESSION);
    pair.feed(stream.as_bytes());
    pair.assert_same("a long chunk");
    pair.assert_line("a long chunk");
}

#[test]
fn the_screen_and_its_lower_part_are_erased() {
    for erase in [
        "\x1b[2J",
        "\x1b[H\x1b[2J",
        "\x1b[J",
        "\x1b[0J",
        "\x1b[1J",
        "\x1b[3J",
        "\x1b[3;2H\x1b[J",
        "\x1b[42m\x1b[2J",
        "\x1b[42m\x1b[2;3H\x1b[J",
    ] {
        let stream = format!(
            "{}\x1b[33mtext{erase}after\x1b[0m\r\n{}",
            numbered_lines(1..=8),
            numbered_lines(9..=15)
        );
        assert_whole_above_the_held_row(&format!("{erase:?}"), stream.as_bytes());
    }
}

#[test]
fn a_move_far_beyond_the_last_row_ends_on_it() {
    for place in [
        "7;3H", "99;3H", "70000;3H", "7H", "99;99H", "9999;1H", "99;4f", "99d", "7d", "99B", "99E",
        "99e\r",
    ] {
        let stream = format!("one\r\ntwo\x1b[{place}alpha\r\nbeta\x1b[{place}gamma");
        let mut pair = Pair::new(SESSION);
        if place.contains('e') {
            // The grid does not know this move; the plain terminal gets the one it stands for.
            pair.plain.process(stream.replace("99e", "99B").as_bytes());
            let stepped = pair.edge.output(stream.as_bytes());
            assert!(!stepped.contains(&b'e') || !stepped.windows(4).any(|part| part == b"[99e"));
            pair.stepped.process(
                String::from_utf8_lossy(&stepped)
                    .replace("4e", "4B")
                    .as_bytes(),
            );
            pair.assert_same(place);
        } else {
            assert_whole_above_the_held_row(place, stream.as_bytes());
        }
    }
}

#[test]
fn nothing_goes_down_from_the_last_row_below_a_smaller_region() {
    for down in [
        "\n", "\x0b", "\x0c", "\r\n", "\x1b[B", "\x1b[3B", "\x1b[E", "\x1b[9E",
    ] {
        let stream = format!(
            "{}\x1b[1;3r\x1b[6;4H{down}alpha{down}{down}be\x1b[5;2H{down}{down}ga\x1b[2;2H{down}de",
            numbered_lines(1..=9)
        );
        assert_whole_above_the_held_row(&format!("{down:?}"), stream.as_bytes());
    }
}

/// The grid does not know these two, so the plain terminal gets what they stand for.
#[test]
fn an_index_and_a_next_line_stop_on_the_last_row_below_a_smaller_region() {
    for (sequence, stands_for) in [("\x1bD", "\n"), ("\x1bE", "\r\n")] {
        let stream = |down: &str| {
            format!(
                "{}\x1b[1;3r\x1b[6;4H{down}alpha{down}{down}be\x1b[5;2H{down}{down}ga",
                numbered_lines(1..=9)
            )
        };
        let mut pair = Pair::new(SESSION);
        pair.plain.process(stream(stands_for).as_bytes());
        let stepped = pair.edge.output(stream(sequence).as_bytes());
        let stepped = String::from_utf8(stepped).expect("text");
        assert_eq!(stepped.matches(sequence).count(), 1, "{sequence:?}");
        pair.stepped
            .process(stepped.replace(sequence, stands_for).as_bytes());
        pair.assert_same(sequence);
        pair.assert_line(sequence);
    }
}

#[test]
fn an_index_and_a_next_line_are_judged_by_the_bytes() {
    let mut edge = settled(Size { cols: 4, rows: 6 });
    assert_eq!(edge.output(b"\x1b[1;3r\x1b[5;2H"), b"\x1b[1;3r\x1b[5;2H");
    assert_eq!(edge.output(b"\x1bD"), b"");
    assert_eq!(edge.output(b"\x1bE"), b"\r");
    assert_eq!(edge.output(b"\x1b[4;2H\x1bD"), b"\x1b[4;2H\x1bD");
    assert_eq!(edge.output(b"\x1b[4;2H\x1bE"), b"\x1b[4;2H\x1bE");
    assert_eq!(edge.output(b"\x1b[5;2H\x1b[2e"), b"\x1b[5;2H");
}

#[test]
fn text_that_wraps_on_the_last_row_below_a_smaller_region_stays_there() {
    for text in [
        "abcdefghijklmnopqrstuvwxyz",
        "abcdefghijk\u{6f22}\u{5b57}",
        "abcdefghijkl\u{6f22}m",
        "\u{6f22}\u{5b57}\u{6f22}\u{5b57}\u{6f22}\u{5b57}\u{6f22}\u{5b57}",
        "ab\x1b[30bc",
    ] {
        let stream = format!(
            "{}\x1b[2;4r\x1b[6;1H\x1b[32m{text}\x1b[0m!\x1b[r\x1b[6;1H\n\n",
            numbered_lines(1..=9)
        );
        assert_whole_above_the_held_row(text, stream.as_bytes());
    }
}

#[test]
fn output_drawn_for_one_row_more_stays_above_the_held_row() {
    let stream = format!(
        "\x1b[1;7r\x1b[7;1Hstatus\x1b[1;1H{}\x1b[7;1Hstatus\x1b[K\x1b[7;12Hx\x1b[6;1H\x1b[J\
         \x1b[7;1Hend\n\nmore\x1b[1;6r\x1b[7;1Hbottom\n\n",
        numbered_lines(1..=9)
    );
    assert_whole_above_the_held_row("one row more", stream.as_bytes());
}

#[test]
fn a_full_line_and_wide_characters_at_its_end_wrap_as_before() {
    for text in [
        "abcdefghijkl",
        "abcdefghijklm",
        "abcdefghijkl\r\nm",
        "abcdefghijkl\x1b[31mm",
        "abcdefghijkl\nm",
        "abcdefghij\u{6f22}m",
        "abcdefghijk\u{6f22}m",
        "abcdefghijke\u{301}m",
        "abcdefghijkle\u{301}m",
        "abcdefghijkl\x1b[Jm",
        "abcdefghijkl\x1b7\x1b[2;2H\x1b8m",
        "ab\u{26a0}\u{fe0f}cdefghijklm",
    ] {
        for start in ["", "\x1b[6;1H", "\x1b[4;1H"] {
            let stream = format!("{start}{text}\r\nafter");
            assert_whole_above_the_held_row(&format!("{start:?} {text}"), stream.as_bytes());
        }
    }
}

/// The erase before `CSI 2 J` cannot wait, so the cursor has to be made to wait again.
#[test]
fn the_cursor_still_waits_to_wrap_after_an_erase_of_the_whole_screen() {
    for text in [
        "abcdefghijkl",
        "\x1b[31mabcdefghijkl\x1b[34m",
        "abcdefghij\u{6f22}",
        "abcdefghijkl\n",
    ] {
        let stream = format!("{text}\x1b[2Jmore\r\nafter");
        assert_whole_above_the_held_row(text, stream.as_bytes());
    }
}

#[test]
fn the_saved_cursor_of_the_program_outlasts_a_redraw() {
    let stream = b"one\r\n\x1b[3;5H\x1b[1;35m\x1b7\x1b[0m\x1b[5;1Htwo\x1b[2J\x1b[J\
        three\x1b8four\x1b[H\x1b8five";
    assert_whole_above_the_held_row("a saved cursor", stream);
}

#[test]
fn origin_mode_outlasts_a_redraw() {
    let stream = format!(
        "{}\x1b[2;4r\x1b[?6h\x1b[1;3Halpha\x1b[99;1Hbeta\x1b[2;2H\x1b[Jgamma\x1b[3;1Hx\r\ny\r\nz\
         \x1b7\x1b[?6l\x1b[6;1Hlast\x1b8back\x1b[?6l\x1b[r\x1b[6;1H{}",
        numbered_lines(1..=9),
        numbered_lines(10..=12)
    );
    assert_whole_above_the_held_row("origin mode", stream.as_bytes());
}

#[test]
fn synchronized_batches_open_and_closed_show_the_same() {
    for stream in [
        "\x1b[?2026h\x1b[H\x1b[2Jframe\x1b[3;1Hhalf\x1b[?2026l\r\nafter",
        "\x1b[?2026h\x1b[H\x1b[2Jframe\x1b[3;1Hhalf",
        "one\x1b[J\x1b[?2026h\x1b[J\x1b[?2026l\x1b[Jtwo",
    ] {
        assert_whole_above_the_held_row(stream, stream.as_bytes());
    }
}

/// Every stream above is cut at every byte; this one holds all kinds of sequences and characters.
#[test]
fn a_stream_cut_at_any_byte_shows_the_same() {
    let stream = "a\u{e9}\u{2500}\u{6f22}\u{1f600}\x1b[38;2;10;20;30mb\x1b[38:5:9mc\x1b[1;2;3;4;7md\
        \x1b[22;23;24;27m\x1b[99;1He\x1b]8;id=a;https://example.org/a\x1b\\f\x1b]8;;\x07g\
        \x1b]0;a title\x07\x1b[2;4r\x1b[r\x1bPq~\x1b\\h\x1b(B\x1b_x\x1b\\i\x1b[2\nBj\x1b[3\x1b[31mk\
        \x1b[1\x18l\x1b[48;5;4mm\x1b[Jn";
    assert_whole_above_the_held_row("all kinds", stream.as_bytes());
}

#[test]
fn repeated_characters_are_the_programs_own() {
    let stream = "ab\x1b[3b\x1b[Jc\x1b[2J\x1b[2bd\x1b[4;1He\x1b[J\x1b[20bf";
    assert_whole_above_the_held_row("repeats", stream.as_bytes());
}

/// The recorded output that ends between the switch to the other screen and the first move there.
const ENTERS_OTHER_SCREEN: (&str, u64) = ("alternate-screen", 26);

fn recording(case: &str) -> Recording {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("recordings")
        .join(case);
    Recording::open(&dir).expect("a committed recording")
}

#[test]
fn every_recording_stays_whole_above_the_held_row() {
    for case in [
        "plain-text",
        "alternate-screen",
        "synchronized-frame",
        "scroll-region",
        "size-change",
    ] {
        let mut pair = None;
        for event in recording(case).into_events() {
            match event.kind {
                RecordedKind::Start(size) => pair = Some(Pair::new(size)),
                RecordedKind::Output(bytes) => {
                    let pair = pair.as_mut().expect("output after the start");
                    pair.feed(&bytes);
                    let at = format!("{case} at {}", event.offset);
                    if (case, event.offset) == ENTERS_OTHER_SCREEN {
                        // The grid alone goes to the first cell of the other screen. Terminals
                        // leave the cursor where it was, and so does the step.
                        pair.assert_same_but_the_cursor(&at);
                        assert_eq!(pair.plain.screen().cursor_position(), (0, 0), "{at}");
                        assert_eq!(pair.stepped.screen().cursor_position(), (1, 0), "{at}");
                    } else {
                        pair.assert_same(&at);
                    }
                }
                RecordedKind::Size(size) => {
                    pair.as_mut().expect("a size after the start").resize(size);
                }
                RecordedKind::Owner { .. } | RecordedKind::End(_) => {}
            }
        }
        let mut pair = pair.expect("a recording with a start");
        pair.assert_same(case);
        pair.assert_line(case);
    }
}

/// A small deterministic pseudo-random generator, xorshift64.
struct Generator(u64);

impl Generator {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % limit as u64).expect("below a usize")
    }
}

/// Pieces that the grid follows as terminals do. A move up or down returns first, as the grid alone
/// lets a waiting cursor wait on through one.
const PIECES: &[&str] = &[
    "a",
    "word ",
    "abcdefghijkl",
    "a longer text that wraps",
    "\u{6f22}",
    "\u{6f22}\u{5b57}\u{6f22}",
    "e\u{301}",
    "\r",
    "\n",
    "\r\n",
    "\r\n\n\n",
    "\r\t",
    "\x1bM",
    "\r\x1b[2C\x08",
    "\r\x1b[A",
    "\r\x1b[9A",
    "\r\x1b[B",
    "\r\x1b[4B",
    "\r\x1b[99B",
    "\x1b[2E",
    "\x1b[2F",
    "\x1b[5G",
    "\x1b[99C",
    "\x1b[H",
    "\x1b[3;4H",
    "\x1b[6;11H",
    "\x1b[6;1H",
    "\x1b[7;2H",
    "\x1b[99;99H",
    "\x1b[r",
    "\x1b[1;3r",
    "\x1b[2;5r",
    "\x1b[3;6r",
    "\x1b[4;99r",
    "\x1b[6;7r",
    "\x1b[?6h",
    "\x1b[?6l",
    "\x1b7",
    "\x1b8",
    "\x1b[J",
    "\x1b[1J",
    "\x1b[2J",
    "\x1b[K",
    "\x1b[2K",
    "\x1b[L",
    "\x1b[2M",
    "\x1b[2@",
    "\x1b[P",
    "\x1b[3X",
    "\x1b[S",
    "\x1b[2T",
    "\x1b[m",
    "\x1b[1m",
    "\x1b[2m",
    "\x1b[3;4m",
    "\x1b[22;24m",
    "\x1b[7m",
    "\x1b[31m",
    "\x1b[48;5;20m",
    "\x1b[38;2;1;2;3m",
    "\x1b[?2026h",
    "\x1b[?2026l",
    "x\x1b[4b",
    "\x1bc",
];

#[test]
fn made_up_streams_of_every_kind_stay_whole_above_the_held_row() {
    for seed in 1..=400_u64 {
        let mut generator = Generator(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut pair = Pair::new(SESSION);
        let mut fed = String::new();
        for _ in 0..80 {
            let piece = PIECES[generator.below(PIECES.len())];
            fed.push_str(piece);
            pair.feed(piece.as_bytes());
            if generator.below(4) == 0 {
                fed.push_str("<redraw>");
                pair.redraw();
            }
            pair.assert_same(&format!("seed {seed}: {fed:?}"));
        }
    }
}

/// The line as the step draws it in a terminal of four columns and six rows, before what is put
/// back.
const REGION: &str = "\x1b[1;5r";
const DRAWN: &str = "\x1b[6;1H\x1b[38;5;32m\u{2581}\u{2581}\u{2581}\u{2581}\x1b[0m";
const SMALL: Size = Size { cols: 4, rows: 6 };

/// A step that has already drawn its first line.
fn settled(size: Size) -> TagEdge {
    let mut edge = TagEdge::new(size, TAG);
    let _ = edge.output(b"");
    edge
}

fn assert_sends(edge: &mut TagEdge, output: &str, expected: &str) {
    let sent = String::from_utf8(edge.output(output.as_bytes())).expect("text");
    assert_eq!(sent, expected, "for {output:?}");
}

#[test]
fn a_terminal_of_fewer_than_four_rows_has_no_room() {
    assert!(!has_room(Size { cols: 80, rows: 3 }));
    assert!(has_room(Size { cols: 80, rows: 4 }));
}

#[test]
fn the_step_begins_with_the_region_and_the_line() {
    let mut edge = TagEdge::new(SMALL, TAG);
    assert_sends(
        &mut edge,
        "a",
        &format!("\x1b[?2026h\x1b[0m{REGION}{DRAWN}\x1b[1;1H\x1b[?2026la"),
    );
}

#[test]
fn a_plain_stream_goes_on_unchanged() {
    let stream = "one\r\ntwo \u{6f22}\u{26a0}\u{fe0f}\x1b[1;38:2::1:2:3mred\x1b[0m\r\n\x1b[3;2Hx\x1b[K\
        \x1b[2;4r\x1b[4;1H\n\n\x1b[?25l\x1b[?2026h\x1b[2A\x1b[?2026l\x1b]0;title\x07\x1b]8;;https://e\
        xample.org\x1b\\link\x1b]8;;\x1b\\\x1bPq#0~\x1b\\\x1b[>5u\x1b[6n\x1b[c\x1b(0q\x1b(B\x1b7\x1b8\
        \x1b[!\x7fz\tend";
    let mut whole = settled(Size { cols: 80, rows: 24 });
    assert_sends(&mut whole, stream, stream);

    let mut by_byte = settled(Size { cols: 80, rows: 24 });
    let sent: Vec<u8> = stream
        .bytes()
        .flat_map(|byte| by_byte.output(&[byte]))
        .collect();
    assert_eq!(sent, stream.as_bytes());
}

#[test]
fn a_sequence_too_long_to_be_held_goes_on_unchanged() {
    let text = "x".repeat(2 * HELD_LIMIT);
    let digits = "1;".repeat(HELD_LIMIT);
    for stream in [
        format!("\x1b]52;c;{text}\x07after"),
        format!("\x1b]52;c;{text}\x1b\\after"),
        format!("\x1b[{digits}mafter"),
    ] {
        let mut edge = settled(Size { cols: 80, rows: 24 });
        assert_sends(&mut edge, &stream, &stream);
    }
}

/// The line cannot be drawn inside a string that is already on its way.
#[test]
fn a_redraw_waits_for_the_end_of_a_string() {
    let mut edge = settled(SMALL);
    assert_sends(&mut edge, "\x1bPq#0", "\x1bPq#0");
    assert_eq!(edge.change(SMALL, OTHER_TAG), b"");
    let line = DRAWN.replace("32m", "168m");
    assert_sends(
        &mut edge,
        "~\x1b\\a",
        &format!("~\x1b\\\x1b[?2026h\x1b[0m{line}\x1b[1;1H\x1b[?2026la"),
    );
}

#[test]
fn a_soft_reset_gets_the_region_and_the_line_again() {
    let mut edge = settled(SMALL);
    assert_sends(
        &mut edge,
        "\x1b[2;4r\x1b[?6h\x1b[31m\x1b[2;3H\x1b[!pa",
        &format!(
            "\x1b[2;4r\x1b[?6h\x1b[31m\x1b[2;3H\x1b[!p\
             \x1b[?2026h\x1b[0m{REGION}{DRAWN}\x1b[3;3H\x1b[?2026la"
        ),
    );
}

/// The next character may scroll, so the region cannot wait as the line does.
#[test]
fn a_soft_reset_while_the_cursor_waits_gets_the_region_at_once_and_the_line_later() {
    let mut edge = settled(SMALL);
    assert_sends(&mut edge, "\x1b[4mabcd", "\x1b[4mabcd");
    assert_sends(
        &mut edge,
        "\x1b[!p",
        &format!("\x1b[!p\x1b[?2026h\x1b[0m{REGION}\x1b[1;4H\x1b[4md\x1b[0m\x1b[?2026l"),
    );
    assert_sends(
        &mut edge,
        "ef",
        &format!("e\x1b[?2026h\x1b[0m{DRAWN}\x1b[2;2H\x1b[?2026lf"),
    );
}

#[test]
fn a_hard_reset_the_alignment_pattern_and_the_column_mode_get_the_region_and_the_line_again() {
    for reset in ["\x1bc", "\x1b#8", "\x1b[?3h", "\x1b[?3l"] {
        let mut edge = settled(SMALL);
        let before = "\x1b[2;4r\x1b[3;3H";
        assert_sends(
            &mut edge,
            &format!("{before}{reset}a"),
            &format!("{before}{reset}\x1b[?2026h\x1b[0m{REGION}{DRAWN}\x1b[1;1H\x1b[?2026la"),
        );
    }
}

#[test]
fn the_other_screen_keeps_the_region_the_program_set_before() {
    for mode in [47, 1047, 1049] {
        let mut edge = settled(SMALL);
        let again = |cursor| format!("\x1b[?2026h\x1b[0m\x1b[2;4r{DRAWN}\x1b[{cursor}H\x1b[?2026l");
        assert_sends(
            &mut edge,
            &format!("\x1b[2;4r\x1b[3;2H\x1b[?{mode}h"),
            &format!("\x1b[2;4r\x1b[3;2H\x1b[?{mode}h{}", again("3;2")),
        );
        let back = if mode == 1049 { "3;2" } else { "1;1" };
        assert_sends(
            &mut edge,
            &format!("\x1b[H\x1b[?{mode}l"),
            &format!("\x1b[H\x1b[?{mode}l{}", again(back)),
        );
    }
}

#[test]
fn attributes_the_grid_does_not_keep_and_an_open_link_outlast_a_redraw() {
    let mut edge = settled(SMALL);
    let set = "\x1b[9m\x1b[4:3m\x1b[58:2::1:2:3m\x1b[38;5;9;1;53m\
        \x1b]8;id=a;https://example.org\x1b\\ab";
    assert_sends(&mut edge, set, set);
    let restored = "\x1b[1;3H\x1b[9m\x1b[4:3m\x1b[58:2::1:2:3m\x1b[38;5;9m\x1b[1m\x1b[53m\
        \x1b]8;id=a;https://example.org\x1b\\";
    assert_sends(
        &mut edge,
        "\x1b[J",
        &format!("\x1b[J\x1b[?2026h\x1b]8;;\x1b\\\x1b[0m{DRAWN}{restored}\x1b[?2026l"),
    );
    // What the program ends is not put back.
    let end = "\x1b[29;24;59;39;22;55m\x1b]8;;\x07";
    assert_sends(
        &mut edge,
        &format!("{end}\x1b[J"),
        &format!("{end}\x1b[J\x1b[?2026h\x1b[0m{DRAWN}\x1b[1;3H\x1b[?2026l"),
    );
}

#[test]
fn the_held_row_is_erased_before_the_whole_screen() {
    for erase in ["\x1b[2J", "\x1b[22J", "\x1b[?2J"] {
        let mut edge = settled(SMALL);
        assert_sends(
            &mut edge,
            &format!("\x1b[41mab{erase}"),
            &format!(
                "\x1b[41mab\x1b[?2026h\x1b[0m\x1b[6;1H\x1b[2K\x1b[1;3H\x1b[41m{erase}\
                 \x1b[0m{DRAWN}\x1b[1;3H\x1b[41m\x1b[?2026l"
            ),
        );
    }
}

#[test]
fn additions_go_into_an_open_batch_of_the_programs() {
    let mut edge = settled(SMALL);
    assert_sends(
        &mut edge,
        "\x1b[?2026h\x1b[J\x1b[?2026l",
        &format!("\x1b[?2026h\x1b[J\x1b[0m{DRAWN}\x1b[1;1H\x1b[?2026l"),
    );
}

#[test]
fn a_dropped_sequence_still_ends_the_one_it_cut_off() {
    let mut edge = settled(SMALL);
    assert_sends(&mut edge, "\x1b[5;1H", "\x1b[5;1H");
    assert_sends(&mut edge, "\x1b[3\x1b[9Bm", "\x1b[3\x18m");
}

#[test]
fn leaving_gives_the_row_back_from_both_screens() {
    let erased = "\x1b[r\x1b[6;1H\x1b[2K";
    let left = |edge: TagEdge| String::from_utf8(edge.leave()).expect("text");

    let mut main = settled(SMALL);
    assert_sends(&mut main, "ab", "ab");
    assert_eq!(
        left(main),
        format!("\x1b[?2026h\x1b[0m{erased}\x1b[1;3H\x1b[?2026l")
    );

    for mode in [47, 1047, 1049] {
        let mut other = settled(SMALL);
        let _ = other.output(format!("ab\x1b[?{mode}h\x1b[1;3H").as_bytes());
        assert_eq!(
            left(other),
            format!("\x1b[?2026h\x1b[?{mode}l\x1b[0m{erased}\x1b[1;3H\x1b[?2026l")
        );
    }
}

#[test]
fn leaving_erases_only_the_held_row() {
    let mut pair = Pair::new(SESSION);
    pair.feed(numbered_lines(1..=9).as_bytes());
    let Pair {
        plain,
        edge,
        mut stepped,
        ..
    } = pair;
    stepped.process(&edge.leave());
    let blank = terminal(viewer(SESSION));
    for row in 0..=SESSION.rows {
        for col in 0..SESSION.cols {
            let expected = if row < SESSION.rows {
                plain.screen().cell(row, col)
            } else {
                blank.screen().cell(row, col)
            };
            assert_eq!(stepped.screen().cell(row, col), expected);
        }
    }
    // The whole screen scrolls again.
    stepped.process(b"\x1b[7;1Hlast\n");
    assert_eq!(stepped.screen().contents_between(5, 0, 5, 12), "last");
}

#[test]
fn a_screen_of_the_session_host_is_drawn_from_an_empty_one() {
    let mut edge = settled(SMALL);
    let _ = edge.output(b"\x1b[31mab\x1b[?1049h\x1b[2;3r\x1b[?6h\x1b[3");
    let sent = edge.screen(b"\x1b[?2026h\x1b[H\x1b[2Jcd\x1b[?2026l");
    assert_eq!(
        String::from_utf8(sent).expect("text"),
        format!(
            "\x1b[?2026h\x1b[?1049l\x1b[?6l\x1b[0m{REGION}\x1b[H\x1b[J\
             \x1b[?2026h\x1b[H\x1b[2Jcd\x1b[0m{DRAWN}\x1b[1;3H\x1b[?2026l"
        )
    );
    // The rest of the sequence that was held back.
    assert_sends(&mut edge, "2me", "\x1b[32me");
}

#[test]
fn a_screen_of_the_session_host_takes_away_a_line_an_earlier_size_left() {
    let mut pair = Pair::new(SESSION);
    pair.feed(b"one\r\ntwo\r\n");
    let larger = Size { cols: 14, rows: 9 };
    pair.resize(larger);
    let screen = b"\x1b[?2026h\x1b[0m\x1b[H\x1b[2J\x1b[1;1Hone\x1b[2;1Htwo\x1b[3;1H\x1b[?2026l";
    pair.plain.process(screen);
    pair.stepped.process(&pair.edge.screen(screen));
    pair.assert_same("a larger size");
    pair.assert_line("a larger size");
}

/// Also what the session host itself draws for a viewer that joins, with its history.
#[test]
fn a_snapshot_shows_the_same_above_the_held_row() {
    let mut snapshotter = crate::snapshot::Snapshotter::for_shell(SESSION);
    let output = format!("{}\x1b[2;4r\x1b[4;2H\x1b[36mhere", numbered_lines(1..=20));
    snapshotter.feed(output.as_bytes());
    let snapshot = snapshotter.snapshot();

    let mut pair = Pair::new(SESSION);
    pair.plain.process(&snapshot);
    pair.stepped.process(&pair.edge.screen(&snapshot));
    pair.assert_same("a snapshot");
    pair.assert_line("a snapshot");
    pair.feed(b"\r\n\nmore\x1b[r\x1b[6;1H\n\nend");
    pair.assert_same("after a snapshot");
}

#[test]
fn another_tag_changes_only_the_line() {
    let mut edge = settled(SMALL);
    assert_eq!(edge.change(SMALL, TAG), b"");
    let line = DRAWN.replace("32m", "168m");
    assert_eq!(
        String::from_utf8(edge.change(SMALL, OTHER_TAG)).expect("text"),
        format!("\x1b[?2026h\x1b[0m{line}\x1b[1;1H\x1b[?2026l")
    );
}

/// In origin mode no move leads to a row outside the region, where only a saved cursor stands.
#[test]
fn a_cursor_that_could_not_be_put_back_is_left_alone() {
    let mut edge = settled(SMALL);
    let stream = "\x1b[1;3r\x1b[?6h\x1b7\x1b[3;5r\x1b8";
    assert_sends(&mut edge, stream, stream);
    assert_eq!(edge.change(SMALL, OTHER_TAG), b"");
    assert_sends(&mut edge, "\x1b[2J", "\x1b[2J");
    let line = DRAWN.replace("32m", "168m");
    assert_sends(
        &mut edge,
        "\x1b[2Ha",
        &format!("\x1b[2H\x1b[?2026h\x1b[?6l\x1b[0m{line}\x1b[?6h\x1b[2;1H\x1b[?2026la"),
    );
}

/// A cursor saved in a larger size can come back on what is the held row now.
#[test]
fn a_cursor_saved_in_a_larger_size_comes_back_above_the_held_row() {
    let mut edge = settled(Size { cols: 4, rows: 9 });
    let _ = edge.output(b"\x1b[8;2H\x1b7\x1b[H");
    let _ = edge.change(SMALL, TAG);
    assert_sends(
        &mut edge,
        "\x1b8a",
        &format!("\x1b8\x1b[?2026h\x1b[0m{DRAWN}\x1b[5;2H\x1b[?2026la"),
    );
}

#[test]
fn the_step_never_uses_the_saved_cursor_of_the_terminal() {
    for piece in PIECES {
        if piece.contains('7') || piece.contains('8') {
            continue;
        }
        let mut edge = TagEdge::new(SMALL, TAG);
        let mut sent = edge.output(b"abcd");
        sent.extend(edge.output(piece.as_bytes()));
        sent.extend(edge.output(b"\x1b[2J\x1b[!p\x1b[?47h"));
        sent.extend(edge.change(SESSION, OTHER_TAG));
        sent.extend(edge.screen(b"\x1b[H\x1b[2Jef"));
        sent.extend(edge.leave());
        let sent = String::from_utf8(sent).expect("text");
        for saves in ["\x1b7", "\x1b8", "\x1b[s", "\x1b[u", "1048", "1049"] {
            assert!(!sent.contains(saves), "{piece:?}: {sent:?}");
        }
    }
}
