//! The tag edge: a line in the session tag's colour in a terminal's last row, the held row, which
//! the session's own output never reaches.
//!
//! [`TagEdge`] stands between a session and one terminal. The session is one row smaller than the
//! terminal, and the bytes it sends are changed only where a terminal of the session's size and
//! this one would part:
//!
//! - a scroll region that is reset or reaches into the held row ends above it;
//! - a move, a line feed or a wrap that would enter the held row stays on the row above it;
//! - the line is erased before an erase of the whole screen, which in some terminals pushes what is
//!   visible into the scrollback.
//!
//! After whatever can wipe the line or free the held row, the region is set and the line drawn
//! again. For that the step keeps an [`Account`] of the program's cursor, modes and attributes, and
//! puts them back from it: the terminal's own saved cursor belongs to the program.

mod account;
mod attributes;
mod sequence;

#[cfg(test)]
mod tests;

use std::mem;

use board_core::session_tag::SessionTag;
use unicode_width::UnicodeWidthChar as _;

use self::account::{Account, LastInRow, Region};
use self::attributes::Attributes;
use self::sequence::Csi;
use crate::Size;

/// The least rows a terminal needs to give one away.
const LEAST_ROWS: u16 = 4;

/// The longest escape sequence held back until it is whole, a hyperlink's address included. A
/// longer one goes on as it arrives and is not followed.
const HELD_LIMIT: usize = 4096;

const LINE: char = '\u{2581}';

const BEL: u8 = 0x07;
const BS: u8 = 0x08;
const HT: u8 = 0x09;
const LF: u8 = 0x0a;
const FF: u8 = 0x0c;
const CR: u8 = 0x0d;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
const ESC: u8 = 0x1b;
const DEL: u8 = 0x7f;

const COLUMN_MODE: u16 = 3;
const ORIGIN_MODE: u16 = 6;
const AUTOWRAP_MODE: u16 = 7;
const OTHER_SCREEN: u16 = 47;
const OTHER_SCREEN_CLEARED_AFTER: u16 = 1047;
const SAVED_CURSOR: u16 = 1048;
const OTHER_SCREEN_AND_SAVED_CURSOR: u16 = 1049;
const SYNCHRONIZED_BATCH: u16 = 2026;

const NEWLINE_MODE: u16 = 20;

/// Whether a terminal of this size has room for a held row. One that has not gets the session's
/// output as it is.
#[must_use]
pub fn has_room(size: Size) -> bool {
    size.rows >= LEAST_ROWS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    /// Holding an `ESC` and any intermediate bytes.
    Escape,
    /// Holding a CSI that has not reached its final byte.
    Csi,
    /// Holding an OSC that has not reached its terminator.
    Osc,
    /// Holding an OSC followed by `ESC`.
    OscEscape,
    /// Inside a control sequence too long to be held.
    LongCsi,
    /// Inside a string that is not held: APC, PM, SOS, DCS or an OSC that is too long.
    String {
        ends_at_bell: bool,
    },
}

impl State {
    /// Whether the terminal is in the middle of something that an addition would break.
    fn is_open(self) -> bool {
        matches!(self, Self::LongCsi | Self::String { .. })
    }
}

/// Whose synchronized batch the terminal has open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Batch {
    None,
    Program,
    Step,
}

/// What the terminal has lost and still has to be given again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Owed {
    region: bool,
    line: bool,
}

/// Turns the output of a session into the output for one terminal that shows the tag edge.
///
/// The terminal is taken to be a fresh one until [`Self::screen`] brings it to a known state.
#[derive(Debug)]
pub struct TagEdge {
    size: Size,
    tag: SessionTag,
    state: State,
    /// The escape sequence held back until it is whole, or the first bytes of a character.
    held: Vec<u8>,
    out: Vec<u8>,
    account: Account,
    batch: Batch,
    owed: Owed,
    /// Whether the held row shows the line, on the main and on the other screen.
    line_shown: [bool; 2],
    /// Whether the terminal's own last printed character is one the step wrote.
    repeats_own: bool,
    /// Whether the terminal still waits for the end of a sequence that the next one cut off.
    cut_off: bool,
    /// Whether what passes is a screen the session host drew, which gets its line at the end.
    in_host_screen: bool,
}

impl TagEdge {
    /// A step for a terminal of `size`, the held row included. The session has one row less.
    #[must_use]
    pub fn new(size: Size, tag: SessionTag) -> Self {
        Self {
            size,
            tag,
            state: State::Ground,
            held: Vec::new(),
            out: Vec::new(),
            account: account_for(size),
            batch: Batch::None,
            owed: Owed {
                region: true,
                line: true,
            },
            line_shown: [false; 2],
            repeats_own: false,
            cut_off: false,
            in_host_screen: false,
        }
    }

    /// Passes a chunk of the program's output.
    #[must_use]
    pub fn output(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.settle();
        self.feed(chunk);
        mem::take(&mut self.out)
    }

    /// Passes a screen the session host drew itself. A sequence of the program's that is held back
    /// stays so.
    #[must_use]
    pub fn screen(&mut self, screen: &[u8]) -> Vec<u8> {
        let state = mem::replace(&mut self.state, State::Ground);
        let held = mem::take(&mut self.held);

        self.open_batch();
        self.leave_other_screen();
        self.account.modes.origin = false;
        self.account.attributes = Attributes::default();
        self.account.reset_region();
        self.account.home();
        self.write("\x1b[?6l\x1b[0m");
        self.write_region();
        self.write("\x1b[H\x1b[J");
        self.line_shown = [false; 2];
        self.owed = Owed {
            region: false,
            line: true,
        };

        self.in_host_screen = true;
        self.feed(screen);
        self.release();
        self.state = State::Ground;
        self.in_host_screen = false;
        self.settle();

        if !state.is_open() {
            self.state = state;
            self.held = held;
        }
        mem::take(&mut self.out)
    }

    /// Follows the terminal to a new size, the held row included, or to another session tag.
    #[must_use]
    pub fn change(&mut self, size: Size, tag: SessionTag) -> Vec<u8> {
        if size != self.size {
            self.size = size;
            self.account.resize(size.cols.max(1), session_rows(size));
            self.line_shown = [false; 2];
            self.owe_region_and_line();
        }
        if tag != self.tag {
            self.tag = tag;
            self.owed.line = true;
        }
        self.settle();
        mem::take(&mut self.out)
    }

    /// Gives the held row back and ends the step. What is still held back is dropped, so a terminal
    /// that goes on showing the session needs a new screen.
    #[must_use]
    pub fn leave(mut self) -> Vec<u8> {
        self.open_batch();
        self.leave_other_screen();
        self.begin_addition();
        self.account.reset_region();
        self.write("\x1b[r");
        self.erase_held_row();
        self.put_back();
        self.close_own_batch();
        self.out
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.advance(byte);
        }
    }

    fn advance(&mut self, byte: u8) {
        match self.state {
            State::Ground => self.ground(byte),
            State::Escape => self.escape(byte),
            State::Csi | State::LongCsi => self.csi(byte),
            State::Osc => self.osc(byte),
            State::OscEscape => self.osc_escape(byte),
            State::String { ends_at_bell } => {
                if self.interrupt(byte) {
                    return;
                }
                self.out.push(byte);
                if ends_at_bell && byte == BEL {
                    self.state = State::Ground;
                    self.settle();
                }
            }
        }
    }

    fn ground(&mut self, byte: u8) {
        if !self.held.is_empty() || byte >= 0x80 {
            self.multibyte(byte);
        } else if byte == ESC {
            self.begin_escape();
        } else if byte < b' ' || byte == DEL {
            self.control(byte);
        } else {
            self.character(char::from(byte));
        }
    }

    /// Holds the bytes of a character until it is whole.
    fn multibyte(&mut self, byte: u8) {
        self.held.push(byte);
        match std::str::from_utf8(&self.held) {
            Ok(text) => {
                let character = text.chars().next();
                self.held.clear();
                if let Some(character) = character {
                    self.character(character);
                }
            }
            Err(error) => {
                let Some(invalid) = error.error_len() else {
                    return;
                };
                let after = self.held.split_off(invalid);
                let invalid = mem::take(&mut self.held);
                self.printed(char::REPLACEMENT_CHARACTER, &invalid);
                self.feed(&after);
            }
        }
    }

    fn escape(&mut self, byte: u8) {
        if self.interrupt(byte) {
            return;
        }
        if byte < b' ' {
            self.control(byte);
            return;
        }
        self.held.push(byte);
        match byte {
            b' '..=b'/' | DEL => self.release_if_too_long(State::Ground),
            b'[' if self.held.len() == 2 => self.state = State::Csi,
            b']' if self.held.len() == 2 => self.state = State::Osc,
            b'P' | b'X' | b'^' | b'_' if self.held.len() == 2 => {
                self.release();
                self.state = State::String {
                    ends_at_bell: false,
                };
            }
            _ => {
                let raw = self.finish();
                self.escape_sequence(&raw);
                self.settle();
            }
        }
    }

    fn csi(&mut self, byte: u8) {
        if self.interrupt(byte) {
            return;
        }
        if byte < b' ' {
            self.control(byte);
            return;
        }
        self.held.push(byte);
        match byte {
            b' '..=b'?' | DEL => {
                if self.state == State::LongCsi {
                    self.release();
                } else {
                    self.release_if_too_long(State::LongCsi);
                }
            }
            _ if self.state == State::LongCsi => {
                self.release();
                self.state = State::Ground;
                self.settle();
            }
            _ => {
                let raw = self.finish();
                self.control_sequence(&raw);
                self.settle();
            }
        }
    }

    fn osc(&mut self, byte: u8) {
        match byte {
            BEL => {
                self.held.push(byte);
                self.finish_osc(1);
            }
            ESC => {
                self.held.push(byte);
                self.state = State::OscEscape;
            }
            _ if self.interrupt(byte) => {}
            _ => {
                self.held.push(byte);
                self.release_if_too_long(State::String { ends_at_bell: true });
            }
        }
    }

    /// An `ESC` ends an OSC whatever follows it; only `ESC \` belongs to the string.
    fn osc_escape(&mut self, byte: u8) {
        if byte == b'\\' {
            self.held.push(byte);
            self.finish_osc(2);
        } else {
            self.held.pop();
            self.finish_osc(0);
            self.cut_off = true;
            self.begin_escape();
            self.advance(byte);
        }
    }

    fn finish_osc(&mut self, terminator: usize) {
        let raw = self.finish();
        let body = &raw[2..raw.len() - terminator];
        if let Some(link) = body.strip_prefix(b"8;") {
            let opens = link
                .iter()
                .position(|&byte| byte == b';')
                .is_some_and(|end| end + 1 < link.len());
            self.account.link = opens.then(|| body.to_vec());
        }
        self.pass(&raw);
        // Without its terminator the terminal is still in the string, where nothing can be added.
        if terminator > 0 {
            self.settle();
        }
    }

    fn begin_escape(&mut self) {
        self.held.push(ESC);
        self.state = State::Escape;
    }

    /// `ESC` starts a new sequence and `CAN` or `SUB` cancels the current one, wherever they occur.
    /// Returns whether `byte` was one of them.
    fn interrupt(&mut self, byte: u8) -> bool {
        match byte {
            ESC => {
                self.cut_off |= self.state != State::Ground;
                self.release();
                self.begin_escape();
                true
            }
            CAN | SUB => {
                self.release();
                self.out.push(byte);
                self.cut_off = false;
                self.state = State::Ground;
                self.settle();
                true
            }
            _ => false,
        }
    }

    /// Takes the held sequence, now whole.
    fn finish(&mut self) -> Vec<u8> {
        self.state = State::Ground;
        mem::take(&mut self.held)
    }

    fn release(&mut self) {
        self.out.append(&mut self.held);
    }

    fn release_if_too_long(&mut self, otherwise: State) {
        if self.held.len() > HELD_LIMIT {
            self.release();
            self.state = otherwise;
        }
    }

    fn pass(&mut self, raw: &[u8]) {
        self.cut_off = false;
        self.out.extend_from_slice(raw);
    }

    /// Sends `bytes` in the place of a sequence of the program's.
    fn replace(&mut self, bytes: &[u8]) {
        // The `ESC` that would have ended the sequence before is gone with this one.
        if mem::take(&mut self.cut_off) && bytes.first() != Some(&ESC) {
            self.out.push(CAN);
        }
        self.out.extend_from_slice(bytes);
    }

    fn write(&mut self, text: &str) {
        self.out.extend_from_slice(text.as_bytes());
    }

    fn character(&mut self, character: char) {
        let mut bytes = [0; 4];
        let bytes = character.encode_utf8(&mut bytes).as_bytes();
        self.printed(character, bytes);
    }

    /// Passes the bytes that a terminal shows as `character`.
    fn printed(&mut self, character: char, bytes: &[u8]) {
        let Some(width) = character.width() else {
            self.out.extend_from_slice(bytes);
            return;
        };
        let width = u16::try_from(width).unwrap_or(2).min(2);
        if width > 0 {
            if self.account.wraps(width) && self.account.is_stuck_on_last_row() {
                self.out.push(CR);
            }
            self.repeats_own = false;
        }
        self.out.extend_from_slice(bytes);
        self.account.print(character, width);
        self.settle();
    }

    fn control(&mut self, byte: u8) {
        if matches!(byte, LF..=FF) {
            self.line_feed(byte);
        } else {
            self.out.push(byte);
            match byte {
                CR => self.account.carriage_return(),
                BS => self.account.left(1),
                HT => self.account.tab(1),
                _ => {}
            }
        }
        // Inside a sequence the terminal takes additions as well: they start with `ESC`, and the
        // held rest follows them whole.
        self.settle();
    }

    fn line_feed(&mut self, byte: u8) {
        if !self.account.is_stuck_on_last_row() {
            self.out.push(byte);
            self.account.index();
        } else if self.account.modes.newline {
            self.out.push(CR);
        }
        if self.account.modes.newline {
            self.account.carriage_return();
        }
    }

    fn escape_sequence(&mut self, raw: &[u8]) {
        match &raw[1..] {
            b"D" if self.account.is_stuck_on_last_row() => self.replace(b""),
            b"E" if self.account.is_stuck_on_last_row() => {
                self.replace(&[CR]);
                self.account.carriage_return();
            }
            b"D" => {
                self.pass(raw);
                self.account.index();
            }
            b"E" => {
                self.pass(raw);
                self.account.index();
                self.account.carriage_return();
            }
            b"M" => {
                self.pass(raw);
                self.account.reverse_index();
            }
            b"H" => {
                self.pass(raw);
                self.account.set_tab_stop();
            }
            b"7" => {
                self.pass(raw);
                self.account.save_cursor();
            }
            b"8" => {
                self.pass(raw);
                self.restore_cursor();
            }
            b"c" => {
                self.pass(raw);
                self.account = account_for(self.size);
                self.batch = Batch::None;
                self.line_shown = [false; 2];
                self.repeats_own = false;
                self.owe_region_and_line();
            }
            b"#8" => {
                self.pass(raw);
                self.wiped();
                self.account.reset_region();
                self.account.home();
                self.owe_region_and_line();
            }
            _ => self.pass(raw),
        }
    }

    fn control_sequence(&mut self, raw: &[u8]) {
        let Some(csi) = Csi::parse(&raw[2..]) else {
            self.pass(raw);
            return;
        };
        match (csi.prefix, csi.intermediates, csi.last) {
            (None, b"", last) => self.plain_sequence(raw, &csi, last),
            (Some(b'?'), b"", b'h' | b'l') => self.private_modes(raw, &csi),
            (Some(b'?'), b"", b'J') => self.erase_display(raw, &csi),
            (None, b"!", b'p') => {
                self.pass(raw);
                self.account.soft_reset();
                self.owe_region_and_line();
            }
            _ => self.pass(raw),
        }
    }

    fn plain_sequence(&mut self, raw: &[u8], csi: &Csi, last: u8) {
        let count = csi.count();
        match last {
            b'H' | b'f' | b'd' => return self.go_to_row(raw, csi),
            b'B' | b'E' | b'e' => return self.go_down(raw, count, last),
            b'r' => return self.set_region(raw, csi),
            b'J' => return self.erase_display(raw, csi),
            b'b' => return self.repeat(raw, count),
            _ => self.pass(raw),
        }
        let account = &mut self.account;
        match last {
            b'A' => account.up(count),
            b'F' => {
                account.up(count);
                account.carriage_return();
            }
            b'C' | b'a' => account.right(count),
            b'D' => account.left(count),
            b'G' | b'`' => account.go_to_col(count),
            b'I' => account.tab(count),
            b'Z' => account.tab_back(count),
            b'g' => match csi.param(0) {
                None => account.clear_tab_stop(),
                Some(3) => account.clear_tab_stops(),
                Some(_) => {}
            },
            b'm' => account.attributes.apply(&csi.params),
            b'h' | b'l' if csi.numbers().any(|mode| mode == NEWLINE_MODE) => {
                account.modes.newline = last == b'h';
            }
            b's' if !csi.has_params() => account.save_cursor(),
            b'u' if !csi.has_params() => self.restore_cursor(),
            b'@' | b'K' | b'L' | b'M' | b'P' | b'S' | b'T' | b'X' => account.cells_changed(),
            _ => {}
        }
    }

    fn restore_cursor(&mut self) {
        // The terminal may have gone to a row that is the held one now; drawing the line again puts
        // the cursor right.
        if self.account.restore_cursor() {
            self.owed.line = true;
        }
    }

    fn go_to_row(&mut self, raw: &[u8], csi: &Csi) {
        let rows = session_rows(self.size);
        let row = csi.count();
        if row > rows {
            let mut bytes = format!("\x1b[{rows}").into_bytes();
            for param in &csi.params[1..] {
                bytes.push(b';');
                bytes.extend_from_slice(param);
            }
            bytes.push(csi.last);
            self.replace(&bytes);
        } else {
            self.pass(raw);
        }
        self.account.go_to_row(row);
        if csi.last != b'd' {
            self.account.go_to_col(csi.param(1).unwrap_or(1));
        }
    }

    fn go_down(&mut self, raw: &[u8], count: u16, last: u8) {
        let returns = last == b'E';
        if self.account.passes_last_row(count) {
            // Emulators do not agree on whether such a move stops at the region's end, so it gets
            // the count that takes it there.
            match self.account.rows_down(count) {
                0 if returns => self.replace(&[CR]),
                0 => self.replace(b""),
                rows => {
                    self.replace(format!("\x1b[{rows}{}", char::from(last)).as_bytes());
                    self.account.down(rows);
                }
            }
        } else {
            self.pass(raw);
            self.account.down(count);
        }
        if returns {
            self.account.carriage_return();
        }
    }

    fn set_region(&mut self, raw: &[u8], csi: &Csi) {
        let rows = session_rows(self.size);
        let top = csi.count();
        let bottom = csi.param(1).unwrap_or(u16::MAX);
        if bottom > rows {
            self.replace(format!("\x1b[{top};{rows}r").as_bytes());
        } else {
            self.pass(raw);
        }
        let bottom = bottom.min(rows);
        // Terminals ignore a region of less than two rows.
        if top < bottom {
            self.account.set_region(Region {
                top: top - 1,
                bottom: bottom - 1,
            });
        }
    }

    fn erase_display(&mut self, raw: &[u8], csi: &Csi) {
        let whole = csi.numbers().any(|part| matches!(part, 2 | 22));
        let below = csi.numbers().any(|part| part == 0);
        // A stray line in the scrollback is the lesser harm than a cursor in the wrong place.
        if whole && self.line_shown[self.screen_index()] && !self.account.is_out_of_reach() {
            self.begin_addition();
            self.erase_held_row();
            self.put_back();
        }
        self.pass(raw);
        self.account.cells_changed();
        if whole || below {
            self.wiped();
        }
    }

    /// Repeats the last printed character. It is written out where the terminal would repeat one of
    /// the step's, or would wrap into the held row.
    fn repeat(&mut self, raw: &[u8], count: u16) {
        let Some(character) = self.account.last_printed else {
            if self.repeats_own {
                self.replace(b"");
            } else {
                self.pass(raw);
            }
            return;
        };
        let width = u16::try_from(character.width().unwrap_or(1)).unwrap_or(1);
        let columns = u32::from(count) * u32::from(width) + u32::from(self.account.cursor.col);
        let count = u32::from(count).min(u32::from(self.size.cols) * u32::from(self.size.rows));
        let would_wrap = self.account.cursor.waits || columns > u32::from(self.size.cols);
        if self.repeats_own || (would_wrap && self.account.is_stuck_on_last_row()) {
            self.replace(b"");
            for _ in 0..count {
                self.character(character);
            }
        } else {
            self.pass(raw);
            for _ in 0..count {
                self.account.print(character, width);
            }
        }
    }

    fn private_modes(&mut self, raw: &[u8], csi: &Csi) {
        let on = csi.last == b'h';
        let closes_batch = !on && csi.numbers().any(|mode| mode == SYNCHRONIZED_BATCH);
        if closes_batch && self.batch == Batch::Program {
            // A screen the session host drew gets its line before it is shown.
            let in_host_screen = mem::replace(&mut self.in_host_screen, false);
            self.settle();
            self.in_host_screen = in_host_screen;
        }
        self.pass(raw);
        for mode in csi.numbers() {
            self.private_mode(mode, on);
        }
    }

    fn private_mode(&mut self, mode: u16, on: bool) {
        match mode {
            COLUMN_MODE => {
                self.account.reset_region();
                self.account.home();
                self.wiped();
                self.owe_region_and_line();
            }
            ORIGIN_MODE => {
                self.account.modes.origin = on;
                self.account.home();
            }
            AUTOWRAP_MODE => self.account.modes.autowrap = on,
            SAVED_CURSOR if on => self.account.save_cursor(),
            SAVED_CURSOR => self.restore_cursor(),
            OTHER_SCREEN | OTHER_SCREEN_CLEARED_AFTER | OTHER_SCREEN_AND_SAVED_CURSOR => {
                let saves_cursor = mode == OTHER_SCREEN_AND_SAVED_CURSOR;
                if on && saves_cursor && self.account.other_screen.is_none() {
                    self.account.save_cursor();
                }
                self.account.switch_screen(on.then_some(mode));
                if !on && saves_cursor {
                    self.account.restore_cursor();
                }
                if mode != OTHER_SCREEN {
                    self.line_shown[1] = false;
                }
                self.owe_region_and_line();
            }
            SYNCHRONIZED_BATCH => self.batch = if on { Batch::Program } else { Batch::None },
            _ => {}
        }
    }

    fn screen_index(&self) -> usize {
        usize::from(self.account.other_screen.is_some())
    }

    fn wiped(&mut self) {
        self.line_shown[self.screen_index()] = false;
        self.owed.line = true;
    }

    fn owe_region_and_line(&mut self) {
        self.owed = Owed {
            region: true,
            line: true,
        };
    }

    /// Gives the terminal what it is owed, as soon as it can take it. The line waits while the
    /// cursor waits to wrap or could not be put back; the region cannot, as the next character may
    /// scroll.
    fn settle(&mut self) {
        if self.state.is_open() {
            return;
        }
        let line = self.owed.line
            && !self.account.cursor.waits
            && !self.account.is_out_of_reach()
            && !self.in_host_screen;
        if self.owed.region || line {
            self.begin_addition();
            if mem::take(&mut self.owed.region) {
                self.write_region();
            }
            if line {
                self.draw_line();
            }
            self.put_back();
        }
        if !self.in_host_screen {
            self.close_own_batch();
        }
    }

    fn open_batch(&mut self) {
        if self.batch == Batch::None {
            self.batch = Batch::Step;
            self.write("\x1b[?2026h");
        }
    }

    fn close_own_batch(&mut self) {
        if self.batch == Batch::Step {
            self.batch = Batch::None;
            self.write("\x1b[?2026l");
        }
    }

    /// Takes away what of the program's would show in the step's own drawing. [`Self::put_back`]
    /// ends the addition.
    fn begin_addition(&mut self) {
        self.open_batch();
        if self.account.link.is_some() {
            self.close_link();
        }
        if self.account.modes.origin {
            self.write("\x1b[?6l");
        }
        self.write("\x1b[0m");
    }

    fn write_region(&mut self) {
        let Region { top, bottom } = self.account.region();
        self.write(&format!("\x1b[{};{}r", top + 1, bottom + 1));
    }

    fn draw_line(&mut self) {
        self.write(&format!(
            "\x1b[{};1H\x1b[38;5;{}m",
            self.size.rows,
            self.tag.colour()
        ));
        for _ in 0..self.size.cols {
            self.out
                .extend_from_slice(LINE.encode_utf8(&mut [0; 4]).as_bytes());
        }
        self.write("\x1b[0m");
        self.repeats_own = true;
        self.owed.line = false;
        self.line_shown[self.screen_index()] = true;
    }

    fn erase_held_row(&mut self) {
        self.write(&format!("\x1b[{};1H\x1b[2K", self.size.rows));
        self.line_shown[self.screen_index()] = false;
    }

    /// Puts back the program's origin mode, cursor, attributes and hyperlink.
    fn put_back(&mut self) {
        let mut row = self.account.cursor.row;
        if self.account.modes.origin {
            self.write("\x1b[?6h");
            row = row.saturating_sub(self.account.region().top);
        }
        if self.account.cursor.waits {
            self.wait_to_wrap(row);
        } else {
            let col = self.account.cursor.col;
            self.write(&format!("\x1b[{};{}H", row + 1, col + 1));
        }
        self.account.attributes.write(&mut self.out);
        if let Some(link) = self.account.link.take() {
            self.open_link(&link);
            self.account.link = Some(link);
        }
    }

    /// Writes the last character of the row again, after which the cursor waits as before. The
    /// character is not known where the row changed since; the cell is a blank one then.
    fn wait_to_wrap(&mut self, row: u16) {
        let last = self
            .account
            .last_in_row
            .clone()
            .unwrap_or_else(|| LastInRow {
                text: " ".to_owned(),
                width: 1,
                attributes: Attributes::default(),
                link: None,
            });
        let col = self.size.cols.max(1) - last.width;
        self.write(&format!("\x1b[{};{}H", row + 1, col + 1));
        last.attributes.write(&mut self.out);
        if let Some(link) = &last.link {
            self.open_link(link);
        }
        self.write(&last.text);
        if last.link.is_some() {
            self.close_link();
        }
        self.write("\x1b[0m");
        self.repeats_own = true;
    }

    fn open_link(&mut self, body: &[u8]) {
        self.write("\x1b]");
        self.out.extend_from_slice(body);
        self.write("\x1b\\");
    }

    fn close_link(&mut self) {
        self.write("\x1b]8;;\x1b\\");
    }

    fn leave_other_screen(&mut self) {
        let Some(mode) = self.account.other_screen else {
            return;
        };
        self.write(&format!("\x1b[?{mode}l"));
        self.account.switch_screen(None);
        if mode == OTHER_SCREEN_AND_SAVED_CURSOR {
            self.account.restore_cursor();
        }
    }
}

/// The rows of a session whose terminal has `size`.
fn session_rows(size: Size) -> u16 {
    size.rows.saturating_sub(1).max(1)
}

fn account_for(size: Size) -> Account {
    Account::new(size.cols.max(1), session_rows(size))
}
