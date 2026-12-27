//! The mode ledger: the terminal modes the program has switched on, followed through its output.

use std::collections::BTreeSet;

use vte::{Params, Parser, Perform};

/// The most entries a kitty keyboard flag stack holds; pushing onto a full stack drops the oldest.
const KITTY_STACK_LIMIT: usize = 16;

const MOUSE_MODES: [u16; 7] = [1000, 1002, 1003, 1005, 1006, 1015, 1016];

/// Resets for every mode a ledger can track, for a terminal whose ledger is unknown.
///
/// It ends a synchronized update, restores the full-screen scroll region without moving the
/// cursor, leaves the alternate screen, shows the cursor in its default style, turns off every
/// mouse mode and encoding, focus reporting, bracketed paste and colour-scheme reports, returns the
/// cursor keys, the keypad and modifyOtherKeys to normal, pops the whole kitty keyboard stack (which
/// also clears its flags) and resets the drawing attributes. The title is left alone.
pub const FIXED_RESET: &[u8] = b"\x1b[?2026l\x1b7\x1b[r\x1b8\x1b[?1049l\x1b[?25h\x1b[0 q\
    \x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1016l\
    \x1b[?1004l\x1b[?2004l\x1b[?2031l\x1b[?1l\x1b>\x1b[>4m\x1b[<99u\x1b[0m";

/// Follows a program's output and records the terminal modes it has switched on, so that a viewer
/// joining later can be brought into the same modes and a viewer leaving can be returned to
/// defaults.
#[derive(Default)]
pub struct ModeLedger {
    parser: Parser,
    modes: Modes,
}

impl ModeLedger {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Follows a chunk of the program's output.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.modes, bytes);
    }

    /// Bytes that put a terminal in default modes into the recorded modes. Empty when every mode is at its default.
    ///
    /// A synchronized update and the scroll region are not replayed: the scroll region homes the
    /// cursor, so whoever draws the screen places it.
    #[must_use]
    pub fn replay(&self) -> Vec<u8> {
        self.modes.replay()
    }

    /// Bytes that return a terminal in the recorded modes to defaults. Empty when every mode is at its default.
    #[must_use]
    pub fn reset(&self) -> Vec<u8> {
        self.modes.reset()
    }

    /// Whether the program is inside a synchronized update (DEC private mode 2026).
    #[must_use]
    pub fn in_synchronized_update(&self) -> bool {
        self.modes.synchronized_update
    }

    /// The scroll region as 1-based, inclusive top and bottom rows; `None` for the full screen.
    ///
    /// The region is kept as the program set it, since the ledger does not know the screen size: a
    /// region covering the whole screen is kept too, and an omitted bottom is [`u16::MAX`], which
    /// terminals clamp to the last row.
    #[must_use]
    pub fn scroll_region(&self) -> Option<(u16, u16)> {
        self.modes.scroll_region
    }

    /// Forgets the scroll region, as a terminal does when its size changes.
    pub fn clear_scroll_region(&mut self) {
        self.modes.scroll_region = None;
    }

    /// Whether bracketed paste is on.
    #[must_use]
    pub fn bracketed_paste(&self) -> bool {
        self.modes.bracketed_paste
    }

    /// Whether the program is on the alternate screen.
    #[must_use]
    pub fn on_alternate_screen(&self) -> bool {
        self.modes.alternate_screen.is_some()
    }

    /// The kitty keyboard flags in effect on the active screen; 0 when none are set.
    #[must_use]
    pub fn kitty_flags(&self) -> u32 {
        let kitty = if self.modes.alternate_screen.is_some() {
            &self.modes.alternate_kitty
        } else {
            &self.modes.main_kitty
        };
        u32::from(kitty.current())
    }
}

/// The alternate screen escapes differ in what else they do, so which one is active is recorded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AlternateScreen {
    Mode47,
    Mode1047,
    Mode1049,
}

impl AlternateScreen {
    fn from_mode(mode: u16) -> Option<Self> {
        match mode {
            47 => Some(Self::Mode47),
            1047 => Some(Self::Mode1047),
            1049 => Some(Self::Mode1049),
            _ => None,
        }
    }

    fn number(self) -> u16 {
        match self {
            Self::Mode47 => 47,
            Self::Mode1047 => 1047,
            Self::Mode1049 => 1049,
        }
    }
}

/// One screen's kitty keyboard protocol state. The current flags are the last pushed value, or
/// `bottom` when nothing is pushed.
#[derive(Default)]
struct KittyKeyboard {
    bottom: u16,
    pushed: Vec<u16>,
}

impl KittyKeyboard {
    fn push(&mut self, flags: u16) {
        if self.pushed.len() == KITTY_STACK_LIMIT {
            self.pushed.remove(0);
        }
        self.pushed.push(flags);
    }

    fn pop(&mut self, count: usize) {
        if count >= self.pushed.len() {
            self.pushed.clear();
            self.bottom = 0;
        } else {
            self.pushed.truncate(self.pushed.len() - count);
        }
    }

    fn current(&self) -> u16 {
        self.pushed.last().copied().unwrap_or(self.bottom)
    }

    fn modify(&mut self, flags: u16, mode: u16) {
        let current = self.pushed.last_mut().unwrap_or(&mut self.bottom);
        match mode {
            1 => *current = flags,
            2 => *current |= flags,
            3 => *current &= !flags,
            _ => {}
        }
    }

    fn replay_into(&self, out: &mut Vec<u8>) {
        if self.bottom != 0 {
            push_str(out, &format!("\x1b[={};1u", self.bottom));
        }
        for flags in &self.pushed {
            push_str(out, &format!("\x1b[>{flags}u"));
        }
    }

    fn reset_into(&self, out: &mut Vec<u8>) {
        if !self.pushed.is_empty() {
            push_str(out, &format!("\x1b[<{}u", self.pushed.len()));
        }
        if self.bottom != 0 {
            push_str(out, "\x1b[=0;1u");
        }
    }
}

#[derive(Default)]
struct Cursor {
    hidden: bool,
    /// The DECSCUSR style; 0 is the terminal's default.
    style: u16,
}

#[derive(Default)]
struct Keyboard {
    application_cursor_keys: bool,
    application_keypad: bool,
    /// The xterm modifyOtherKeys level; 0 is off.
    modify_other_keys: u16,
}

/// Events the terminal reports to the program.
#[derive(Default)]
struct Reports {
    focus: bool,
    colour_scheme: bool,
}

#[derive(Default)]
struct Modes {
    cursor: Cursor,
    keyboard: Keyboard,
    /// Mouse tracking and encoding modes that are on. Every tracking mode numbers below every
    /// encoding mode, so iterating the set lists tracking first.
    mouse: BTreeSet<u16>,
    reports: Reports,
    bracketed_paste: bool,
    synchronized_update: bool,
    scroll_region: Option<(u16, u16)>,
    alternate_screen: Option<AlternateScreen>,
    title: Option<Vec<u8>>,
    main_kitty: KittyKeyboard,
    alternate_kitty: KittyKeyboard,
}

impl Modes {
    fn active_kitty(&mut self) -> &mut KittyKeyboard {
        if self.alternate_screen.is_some() {
            &mut self.alternate_kitty
        } else {
            &mut self.main_kitty
        }
    }

    fn set_private_mode(&mut self, mode: u16, on: bool) {
        match mode {
            1 => self.keyboard.application_cursor_keys = on,
            25 => self.cursor.hidden = !on,
            1004 => self.reports.focus = on,
            2004 => self.bracketed_paste = on,
            2026 => self.synchronized_update = on,
            2031 => self.reports.colour_scheme = on,
            mode if MOUSE_MODES.contains(&mode) => {
                if on {
                    self.mouse.insert(mode);
                } else {
                    self.mouse.remove(&mode);
                }
            }
            mode => {
                if let Some(screen) = AlternateScreen::from_mode(mode) {
                    self.set_alternate_screen(on.then_some(screen));
                }
            }
        }
    }

    fn set_alternate_screen(&mut self, screen: Option<AlternateScreen>) {
        if self.alternate_screen.is_none() || screen.is_none() {
            self.alternate_kitty = KittyKeyboard::default();
        }
        self.alternate_screen = screen;
    }

    fn full_reset(&mut self) {
        let title = self.title.take();
        *self = Self {
            title,
            ..Self::default()
        };
    }

    fn replay(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.main_kitty.replay_into(&mut out);
        if let Some(screen) = self.alternate_screen {
            push_str(&mut out, &format!("\x1b[?{}h", screen.number()));
            self.alternate_kitty.replay_into(&mut out);
        }
        if self.keyboard.application_cursor_keys {
            push_str(&mut out, "\x1b[?1h");
        }
        if self.keyboard.application_keypad {
            push_str(&mut out, "\x1b=");
        }
        if self.cursor.hidden {
            push_str(&mut out, "\x1b[?25l");
        }
        if self.cursor.style != 0 {
            push_str(&mut out, &format!("\x1b[{} q", self.cursor.style));
        }
        for mode in &self.mouse {
            push_str(&mut out, &format!("\x1b[?{mode}h"));
        }
        if self.reports.focus {
            push_str(&mut out, "\x1b[?1004h");
        }
        if self.bracketed_paste {
            push_str(&mut out, "\x1b[?2004h");
        }
        if self.reports.colour_scheme {
            push_str(&mut out, "\x1b[?2031h");
        }
        if self.keyboard.modify_other_keys != 0 {
            push_str(
                &mut out,
                &format!("\x1b[>4;{}m", self.keyboard.modify_other_keys),
            );
        }
        if let Some(title) = &self.title {
            out.extend_from_slice(b"\x1b]2;");
            out.extend_from_slice(title);
            out.extend_from_slice(b"\x1b\\");
        }
        out
    }

    /// The title is left alone: the terminal's original title is unknown.
    fn reset(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.synchronized_update {
            push_str(&mut out, "\x1b[?2026l");
        }
        if self.scroll_region.is_some() {
            // Saved and restored around because setting the region homes the cursor.
            push_str(&mut out, "\x1b7\x1b[r\x1b8");
        }
        if self.keyboard.application_cursor_keys {
            push_str(&mut out, "\x1b[?1l");
        }
        if self.keyboard.application_keypad {
            push_str(&mut out, "\x1b>");
        }
        if self.cursor.hidden {
            push_str(&mut out, "\x1b[?25h");
        }
        if self.cursor.style != 0 {
            push_str(&mut out, "\x1b[0 q");
        }
        for mode in &self.mouse {
            push_str(&mut out, &format!("\x1b[?{mode}l"));
        }
        if self.reports.focus {
            push_str(&mut out, "\x1b[?1004l");
        }
        if self.bracketed_paste {
            push_str(&mut out, "\x1b[?2004l");
        }
        if self.reports.colour_scheme {
            push_str(&mut out, "\x1b[?2031l");
        }
        if self.keyboard.modify_other_keys != 0 {
            push_str(&mut out, "\x1b[>4m");
        }
        if let Some(screen) = self.alternate_screen {
            self.alternate_kitty.reset_into(&mut out);
            // Only while the alternate screen is active: `1049` left on the main screen would
            // restore a saved cursor position on the viewer's terminal.
            push_str(&mut out, &format!("\x1b[?{}l", screen.number()));
        }
        self.main_kitty.reset_into(&mut out);
        out
    }
}

fn push_str(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(text.as_bytes());
}

/// The first value of each parameter; an empty parameter is 0, as in the parser.
fn values(params: &Params) -> impl Iterator<Item = u16> {
    params
        .iter()
        .map(|param| param.first().copied().unwrap_or(0))
}

/// A count or mode that stands for 1 when omitted. The parser reports an omitted parameter as 0.
fn defaulting_to_one(value: Option<u16>) -> u16 {
    value.filter(|&value| value != 0).unwrap_or(1)
}

impl Perform for Modes {
    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore {
            return;
        }
        let mut values = values(params);
        match (intermediates, action) {
            ([b'?'], 'h' | 'l') => {
                for mode in values {
                    self.set_private_mode(mode, action == 'h');
                }
            }
            ([b' '], 'q') => self.cursor.style = values.next().unwrap_or(0),
            ([b'>'], 'm') => {
                if values.next() == Some(4) {
                    self.keyboard.modify_other_keys = values.next().unwrap_or(0);
                }
            }
            ([b'>'], 'u') => {
                let flags = values.next().unwrap_or(0);
                self.active_kitty().push(flags);
            }
            ([b'<'], 'u') => {
                let count = usize::from(defaulting_to_one(values.next()));
                self.active_kitty().pop(count);
            }
            ([b'='], 'u') => {
                let flags = values.next().unwrap_or(0);
                let mode = defaulting_to_one(values.next());
                self.active_kitty().modify(flags, mode);
            }
            ([], 'r') => {
                let top = values.next().unwrap_or(0);
                let bottom = values.next().unwrap_or(0);
                self.scroll_region = match (top, bottom) {
                    (0, 0) => None,
                    (top, bottom) => Some((
                        defaulting_to_one(Some(top)),
                        if bottom == 0 { u16::MAX } else { bottom },
                    )),
                };
            }
            ([b'!'], 'p') => self.scroll_region = None,
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore || !intermediates.is_empty() {
            return;
        }
        match byte {
            b'=' => self.keyboard.application_keypad = true,
            b'>' => self.keyboard.application_keypad = false,
            b'c' => self.full_reset(),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        if let [b"0" | b"2", text @ ..] = params {
            self.title = Some(text.join(&b';'));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every mode set at once: kitty state on both screens, the alternate screen, and every other
    /// mode, with the title last.
    const ALL_MODES: &[u8] = b"\x1b[=2;1u\x1b[>5u\x1b[>9u\x1b[?1049h\x1b[>3u\
        \x1b[?1h\x1b=\x1b[?25l\x1b[4 q\x1b[?1003;1006h\x1b[?1004h\x1b[?2004h\x1b[?2031h\x1b[>4;2m\
        \x1b]2;a title\x07";

    const ALL_MODES_REPLAY: &[u8] = b"\x1b[=2;1u\x1b[>5u\x1b[>9u\x1b[?1049h\x1b[>3u\
        \x1b[?1h\x1b=\x1b[?25l\x1b[4 q\x1b[?1003h\x1b[?1006h\x1b[?1004h\x1b[?2004h\x1b[?2031h\
        \x1b[>4;2m\x1b]2;a title\x1b\\";

    const ALL_MODES_RESET: &[u8] = b"\x1b[?1l\x1b>\x1b[?25h\x1b[0 q\x1b[?1003l\x1b[?1006l\
        \x1b[?1004l\x1b[?2004l\x1b[?2031l\x1b[>4m\x1b[<1u\x1b[?1049l\x1b[<2u\x1b[=0;1u";

    /// What the ledger follows beyond the replayed modes: a scroll region and an open synchronized
    /// update.
    const REGION_AND_UPDATE: &[u8] = b"\x1b[3;20r\x1b[?2026h";

    /// A mode's name, the stream that sets it, what the replay then holds, and the stream that undoes it.
    type Row = (&'static str, &'static [u8], &'static [u8], &'static [u8]);

    fn fed(stream: &[u8]) -> ModeLedger {
        let mut ledger = ModeLedger::new();
        ledger.feed(stream);
        ledger
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    #[test]
    fn a_fresh_ledger_has_nothing_to_replay_or_reset() {
        let ledger = ModeLedger::new();

        let replay = ledger.replay();
        let reset = ledger.reset();

        assert_eq!(replay, b"");
        assert_eq!(reset, b"");
    }

    #[test]
    fn every_mode_is_replayed_once_set_and_dropped_once_reset() {
        let rows: &[Row] = &[
            (
                "application cursor keys",
                b"\x1b[?1h",
                b"\x1b[?1h",
                b"\x1b[?1l",
            ),
            ("cursor hidden", b"\x1b[?25l", b"\x1b[?25l", b"\x1b[?25h"),
            ("mouse 1000", b"\x1b[?1000h", b"\x1b[?1000h", b"\x1b[?1000l"),
            ("mouse 1002", b"\x1b[?1002h", b"\x1b[?1002h", b"\x1b[?1002l"),
            ("mouse 1003", b"\x1b[?1003h", b"\x1b[?1003h", b"\x1b[?1003l"),
            (
                "encoding 1005",
                b"\x1b[?1005h",
                b"\x1b[?1005h",
                b"\x1b[?1005l",
            ),
            (
                "encoding 1006",
                b"\x1b[?1006h",
                b"\x1b[?1006h",
                b"\x1b[?1006l",
            ),
            (
                "encoding 1015",
                b"\x1b[?1015h",
                b"\x1b[?1015h",
                b"\x1b[?1015l",
            ),
            (
                "encoding 1016",
                b"\x1b[?1016h",
                b"\x1b[?1016h",
                b"\x1b[?1016l",
            ),
            (
                "focus reporting",
                b"\x1b[?1004h",
                b"\x1b[?1004h",
                b"\x1b[?1004l",
            ),
            (
                "bracketed paste",
                b"\x1b[?2004h",
                b"\x1b[?2004h",
                b"\x1b[?2004l",
            ),
            (
                "alternate screen 1049",
                b"\x1b[?1049h",
                b"\x1b[?1049h",
                b"\x1b[?1049l",
            ),
            (
                "alternate screen 1047",
                b"\x1b[?1047h",
                b"\x1b[?1047h",
                b"\x1b[?1047l",
            ),
            (
                "alternate screen 47",
                b"\x1b[?47h",
                b"\x1b[?47h",
                b"\x1b[?47l",
            ),
            ("application keypad", b"\x1b=", b"\x1b=", b"\x1b>"),
            ("cursor style", b"\x1b[5 q", b"\x1b[5 q", b"\x1b[0 q"),
            (
                "cursor style reset by omission",
                b"\x1b[5 q",
                b"\x1b[5 q",
                b"\x1b[ q",
            ),
            (
                "colour-scheme reports",
                b"\x1b[?2031h",
                b"\x1b[?2031h",
                b"\x1b[?2031l",
            ),
            ("modifyOtherKeys", b"\x1b[>4;2m", b"\x1b[>4;2m", b"\x1b[>4m"),
            (
                "modifyOtherKeys set to zero",
                b"\x1b[>4;2m",
                b"\x1b[>4;2m",
                b"\x1b[>4;0m",
            ),
        ];

        for (name, set, expected, unset) in rows {
            let mut ledger = fed(set);
            assert!(contains(&ledger.replay(), expected), "{name}: set");

            ledger.feed(unset);

            assert_eq!(ledger.replay(), b"", "{name}: reset");
            assert_eq!(ledger.reset(), b"", "{name}: reset has nothing left");
        }
    }

    #[test]
    fn every_alternate_screen_number_leaves_the_screen_whichever_entered_it() {
        for entered in ["47", "1047", "1049"] {
            for left in ["47", "1047", "1049"] {
                let mut ledger = fed(format!("\x1b[?{entered}h").as_bytes());

                ledger.feed(format!("\x1b[?{left}l").as_bytes());

                assert_eq!(ledger.replay(), b"", "entered {entered}, left {left}");
            }
        }
    }

    #[test]
    fn the_title_is_set_by_osc_0_and_osc_2_with_either_terminator() {
        for stream in [
            &b"\x1b]0;shell\x07"[..],
            b"\x1b]2;shell\x07",
            b"\x1b]0;shell\x1b\\",
            b"\x1b]2;shell\x1b\\",
        ] {
            let ledger = fed(stream);

            assert_eq!(ledger.replay(), b"\x1b]2;shell\x1b\\");
        }
    }

    #[test]
    fn a_title_holding_semicolons_is_kept_whole() {
        let ledger = fed(b"\x1b]2;a;b;;c\x07");

        assert_eq!(ledger.replay(), b"\x1b]2;a;b;;c\x1b\\");
    }

    #[test]
    fn a_later_title_replaces_the_earlier_one() {
        let ledger = fed(b"\x1b]2;first\x07\x1b]0;second\x07");

        assert_eq!(ledger.replay(), b"\x1b]2;second\x1b\\");
    }

    #[test]
    fn the_title_is_never_reset() {
        let ledger = fed(b"\x1b]2;shell\x07");

        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn other_osc_commands_are_not_titles() {
        let ledger = fed(b"\x1b]1;icon\x07\x1b]52;c;aGVsbG8=\x07");

        assert_eq!(ledger.replay(), b"");
    }

    #[test]
    fn several_parameters_in_one_sequence_are_each_applied() {
        let mut ledger = fed(b"\x1b[?1000;1006;2004h\x1b[?25;7l");

        assert_eq!(
            ledger.replay(),
            b"\x1b[?25l\x1b[?1000h\x1b[?1006h\x1b[?2004h"
        );

        ledger.feed(b"\x1b[?1000;1006;2004l\x1b[?25;7h");

        assert_eq!(ledger.replay(), b"");
    }

    #[test]
    fn modes_outside_the_table_are_ignored() {
        let ledger = fed(b"\x1b[?7l\x1b[?12h\x1b[?1048h\x1b[?2027h\x1b[4h\x1b[1;31m");

        assert_eq!(ledger.replay(), b"");
        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn a_stream_with_every_mode_gives_the_expected_replay_and_reset() {
        let ledger = fed(ALL_MODES);

        assert_eq!(ledger.replay(), ALL_MODES_REPLAY);
        assert_eq!(ledger.reset(), ALL_MODES_RESET);
    }

    #[test]
    fn feeding_one_byte_at_a_time_gives_the_same_replay_as_feeding_it_whole() {
        let mut ledger = ModeLedger::new();

        for byte in ALL_MODES {
            ledger.feed(&[*byte]);
        }

        assert_eq!(ledger.replay(), fed(ALL_MODES).replay());
        assert_eq!(ledger.reset(), fed(ALL_MODES).reset());
    }

    #[test]
    fn a_sequence_split_at_any_position_is_recognised() {
        let sequence = b"\x1b[?1000;1006h\x1b[>5u\x1b]2;split\x07";
        let whole = fed(sequence).replay();

        for split in 0..=sequence.len() {
            let mut ledger = ModeLedger::new();

            ledger.feed(&sequence[..split]);
            ledger.feed(&sequence[split..]);

            assert_eq!(ledger.replay(), whole, "split at {split}");
        }
    }

    #[test]
    fn look_alikes_inside_a_title_change_nothing_but_the_title() {
        let ledger = fed(b"\x1b]2;[?1049h [>1u =\x07");

        assert_eq!(ledger.replay(), b"\x1b]2;[?1049h [>1u =\x1b\\");
    }

    #[test]
    fn look_alikes_inside_an_apc_string_change_nothing() {
        let ledger = fed(b"\x1b_Gi=1;...[?1000h...\x1b\\");

        assert_eq!(ledger.replay(), b"");
    }

    #[test]
    fn look_alikes_inside_a_dcs_string_change_nothing() {
        let ledger = fed(b"\x1bP1$r...[?2004h...\x1b\\");

        assert_eq!(ledger.replay(), b"");
    }

    #[test]
    fn look_alikes_inside_pm_and_sos_strings_change_nothing() {
        let ledger = fed(b"\x1b^[?1000h\x1b\\\x1bX[?2004h\x1b\\");

        assert_eq!(ledger.replay(), b"");
    }

    #[test]
    fn printable_text_that_looks_like_a_sequence_changes_nothing() {
        let ledger = fed(b"echo [?25l and [>1u and [?1049h");

        assert_eq!(ledger.replay(), b"");
    }

    #[test]
    fn kitty_flags_are_pushed_in_order() {
        let ledger = fed(b"\x1b[>1u\x1b[>4u\x1b[>u");

        assert_eq!(ledger.replay(), b"\x1b[>1u\x1b[>4u\x1b[>0u");
    }

    #[test]
    fn kitty_pushes_beyond_sixteen_drop_the_oldest() {
        let mut stream = Vec::new();
        for flags in 1..=17 {
            stream.extend_from_slice(format!("\x1b[>{flags}u").as_bytes());
        }

        let ledger = fed(&stream);

        let expected: Vec<u8> = (2..=17)
            .flat_map(|flags| format!("\x1b[>{flags}u").into_bytes())
            .collect();
        assert_eq!(ledger.replay(), expected);
    }

    #[test]
    fn kitty_pop_removes_the_given_number_of_entries() {
        let mut ledger = fed(b"\x1b[>1u\x1b[>2u\x1b[>3u\x1b[<u");

        assert_eq!(ledger.replay(), b"\x1b[>1u\x1b[>2u");

        ledger.feed(b"\x1b[<1u");

        assert_eq!(ledger.replay(), b"\x1b[>1u");
    }

    #[test]
    fn kitty_pop_of_more_entries_than_pushed_clears_them_and_the_bottom() {
        let ledger = fed(b"\x1b[=3;1u\x1b[>1u\x1b[>2u\x1b[<5u");

        assert_eq!(ledger.replay(), b"");
        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn kitty_pop_with_nothing_pushed_clears_the_bottom() {
        let ledger = fed(b"\x1b[=3;1u\x1b[<u");

        assert_eq!(ledger.replay(), b"");
    }

    #[test]
    fn kitty_modify_sets_ors_and_clears_the_current_flags() {
        let mut ledger = fed(b"\x1b[=5;1u");

        assert_eq!(ledger.replay(), b"\x1b[=5;1u");

        ledger.feed(b"\x1b[=2;2u");

        assert_eq!(ledger.replay(), b"\x1b[=7;1u");

        ledger.feed(b"\x1b[=1;3u");

        assert_eq!(ledger.replay(), b"\x1b[=6;1u");
    }

    #[test]
    fn kitty_modify_without_a_mode_sets_the_flags() {
        let ledger = fed(b"\x1b[=4u");

        assert_eq!(ledger.replay(), b"\x1b[=4;1u");
    }

    #[test]
    fn kitty_modify_changes_the_last_pushed_value_when_something_is_pushed() {
        let ledger = fed(b"\x1b[=1;1u\x1b[>2u\x1b[=4;2u");

        assert_eq!(ledger.replay(), b"\x1b[=1;1u\x1b[>6u");
    }

    #[test]
    fn kitty_modify_with_an_unknown_mode_changes_nothing() {
        let ledger = fed(b"\x1b[=5;1u\x1b[=2;4u");

        assert_eq!(ledger.replay(), b"\x1b[=5;1u");
    }

    #[test]
    fn a_kitty_query_changes_nothing() {
        let ledger = fed(b"\x1b[>1u\x1b[?u");

        assert_eq!(ledger.replay(), b"\x1b[>1u");
    }

    #[test]
    fn the_alternate_screen_has_its_own_kitty_stack_which_starts_empty() {
        let mut ledger = fed(b"\x1b[>1u\x1b[?1049h");

        assert_eq!(ledger.replay(), b"\x1b[>1u\x1b[?1049h");

        ledger.feed(b"\x1b[>7u\x1b[<5u\x1b[>8u");

        assert_eq!(ledger.replay(), b"\x1b[>1u\x1b[?1049h\x1b[>8u");
    }

    #[test]
    fn leaving_the_alternate_screen_restores_the_main_screens_flags() {
        let mut ledger = fed(b"\x1b[=2;1u\x1b[>1u\x1b[?1049h\x1b[>7u");

        ledger.feed(b"\x1b[?1049l");

        assert_eq!(ledger.replay(), b"\x1b[=2;1u\x1b[>1u");
    }

    #[test]
    fn entering_the_alternate_screen_again_starts_its_kitty_stack_empty() {
        let mut ledger = fed(b"\x1b[?1049h\x1b[>7u\x1b[?1049l");

        ledger.feed(b"\x1b[?1049h");

        assert_eq!(ledger.replay(), b"\x1b[?1049h");
    }

    #[test]
    fn switching_between_alternate_screen_numbers_keeps_the_kitty_stack() {
        let ledger = fed(b"\x1b[?47h\x1b[>7u\x1b[?1049h");

        assert_eq!(ledger.replay(), b"\x1b[?1049h\x1b[>7u");
    }

    #[test]
    fn kitty_commands_on_the_alternate_screen_leave_the_main_screens_flags_alone() {
        let ledger = fed(b"\x1b[>1u\x1b[?1049h\x1b[<9u\x1b[=0;1u");

        assert_eq!(ledger.replay(), b"\x1b[>1u\x1b[?1049h");
    }

    #[test]
    fn a_full_reset_returns_every_mode_to_default_but_keeps_the_title() {
        let mut ledger = fed(ALL_MODES);

        ledger.feed(b"\x1bc");

        assert_eq!(ledger.replay(), b"\x1b]2;a title\x1b\\");
        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn resetting_a_mode_that_is_at_its_default_emits_nothing() {
        let ledger = fed(b"\x1b[?1049h\x1b[?1049l\x1b[?25h\x1b[?1l\x1b>");

        assert_eq!(ledger.replay(), b"");
        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn the_reset_does_not_leave_the_alternate_screen_while_on_the_main_screen() {
        let ledger = fed(b"\x1b[?25l");

        assert_eq!(ledger.reset(), b"\x1b[?25h");
    }

    #[test]
    fn a_fresh_ledger_fed_a_replay_gives_the_same_replay() {
        let original = fed(ALL_MODES);

        let copy = fed(&original.replay());

        assert_eq!(copy.replay(), original.replay());
        assert_eq!(copy.reset(), original.reset());
    }

    #[test]
    fn a_ledger_fed_its_own_reset_has_nothing_left_to_replay() {
        let mut ledger = fed(ALL_MODES);

        ledger.feed(&ledger.reset());

        assert_eq!(ledger.replay(), b"\x1b]2;a title\x1b\\");
        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn a_synchronized_update_is_followed_but_never_replayed() {
        let mut ledger = fed(b"\x1b[?2026h");

        assert!(ledger.in_synchronized_update());
        assert_eq!(ledger.replay(), b"");
        assert_eq!(ledger.reset(), b"\x1b[?2026l");

        ledger.feed(b"\x1b[?2026l");

        assert!(!ledger.in_synchronized_update());
        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn a_synchronized_update_split_at_any_position_is_recognised() {
        let sequence = b"\x1b[?2026h";

        for split in 0..=sequence.len() {
            let mut ledger = ModeLedger::new();

            ledger.feed(&sequence[..split]);
            ledger.feed(&sequence[split..]);

            assert!(ledger.in_synchronized_update(), "split at {split}");
        }
    }

    #[test]
    fn look_alikes_of_a_synchronized_update_inside_strings_change_nothing() {
        let ledger =
            fed(b"\x1b]2;[?2026h\x07\x1b_[?2026h\x1b\\\x1bP[?2026h\x1b\\\x1b^[?2026h\x1b\\");

        assert!(!ledger.in_synchronized_update());
        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn a_scroll_region_is_followed_but_never_replayed() {
        let ledger = fed(b"\x1b[3;20r");

        assert_eq!(ledger.scroll_region(), Some((3, 20)));
        assert_eq!(ledger.replay(), b"");
        assert_eq!(ledger.reset(), b"\x1b7\x1b[r\x1b8");
    }

    #[test]
    fn a_later_scroll_region_replaces_the_earlier_one() {
        let ledger = fed(b"\x1b[3;20r\x1b[2;5r");

        assert_eq!(ledger.scroll_region(), Some((2, 5)));
    }

    #[test]
    fn omitted_scroll_region_bounds_stand_for_the_first_and_last_rows() {
        assert_eq!(fed(b"\x1b[;20r").scroll_region(), Some((1, 20)));
        assert_eq!(fed(b"\x1b[5r").scroll_region(), Some((5, u16::MAX)));
        assert_eq!(fed(b"\x1b[5;0r").scroll_region(), Some((5, u16::MAX)));
    }

    #[test]
    fn a_scroll_region_is_cleared_by_a_region_without_bounds() {
        for clear in [&b"\x1b[r"[..], b"\x1b[;r", b"\x1b[0;0r"] {
            let ledger = fed(&[&b"\x1b[3;20r"[..], clear].concat());

            assert_eq!(ledger.scroll_region(), None, "{clear:?}");
            assert_eq!(ledger.reset(), b"", "{clear:?}");
        }
    }

    #[test]
    fn a_scroll_region_is_cleared_by_a_full_and_a_soft_reset() {
        for clear in [&b"\x1bc"[..], b"\x1b[!p"] {
            let ledger = fed(&[&b"\x1b[3;20r"[..], clear].concat());

            assert_eq!(ledger.scroll_region(), None, "{clear:?}");
        }
    }

    #[test]
    fn clearing_the_scroll_region_forgets_it() {
        let mut ledger = fed(b"\x1b[3;20r");

        ledger.clear_scroll_region();

        assert_eq!(ledger.scroll_region(), None);
        assert_eq!(ledger.reset(), b"");
    }

    #[test]
    fn a_restore_of_private_modes_is_not_a_scroll_region() {
        let ledger = fed(b"\x1b[?2004r\x1b[>3;4r");

        assert_eq!(ledger.scroll_region(), None);
    }

    #[test]
    fn a_scroll_region_split_at_any_position_is_recognised() {
        let sequence = b"\x1b[12;34r";

        for split in 0..=sequence.len() {
            let mut ledger = ModeLedger::new();

            ledger.feed(&sequence[..split]);
            ledger.feed(&sequence[split..]);

            assert_eq!(ledger.scroll_region(), Some((12, 34)), "split at {split}");
        }
    }

    #[test]
    fn look_alikes_of_a_scroll_region_inside_strings_change_nothing() {
        let ledger = fed(b"\x1b]2;[3;20r\x07\x1b_[3;20r\x1b\\\x1bP[3;20r\x1b\\\x1bX[3;20r\x1b\\");

        assert_eq!(ledger.scroll_region(), None);
    }

    #[test]
    fn the_reset_ends_the_update_and_restores_the_region_before_leaving_the_alternate_screen() {
        let ledger = fed(b"\x1b[?1049h\x1b[3;20r\x1b[?2026h");

        assert_eq!(ledger.reset(), b"\x1b[?2026l\x1b7\x1b[r\x1b8\x1b[?1049l");
    }

    #[test]
    fn colour_scheme_reports_split_at_any_position_are_recognised() {
        let sequence = b"\x1b[?2031h";

        for split in 0..=sequence.len() {
            let mut ledger = ModeLedger::new();

            ledger.feed(&sequence[..split]);
            ledger.feed(&sequence[split..]);

            assert_eq!(ledger.replay(), sequence, "split at {split}");
        }
    }

    #[test]
    fn look_alikes_of_colour_scheme_reports_inside_strings_change_nothing() {
        let ledger = fed(b"\x1b_[?2031h\x1b\\\x1bP[?2031h\x1b\\\x1b^[?2031h\x1b\\");

        assert_eq!(ledger.replay(), b"");
    }

    #[test]
    fn bracketed_paste_is_reported_while_on() {
        let mut ledger = fed(b"\x1b[?2004h");

        assert!(ledger.bracketed_paste());

        ledger.feed(b"\x1b[?2004l");

        assert!(!ledger.bracketed_paste());
    }

    #[test]
    fn the_kitty_flags_are_zero_when_nothing_is_set() {
        assert_eq!(ModeLedger::new().kitty_flags(), 0);
    }

    #[test]
    fn the_kitty_flags_are_the_top_of_the_active_screens_stack() {
        let mut ledger = fed(b"\x1b[=2;1u");

        assert_eq!(ledger.kitty_flags(), 2);

        ledger.feed(b"\x1b[>1u\x1b[>5u");

        assert_eq!(ledger.kitty_flags(), 5);

        ledger.feed(b"\x1b[?1049h");

        assert_eq!(ledger.kitty_flags(), 0);

        ledger.feed(b"\x1b[>3u");

        assert_eq!(ledger.kitty_flags(), 3);

        ledger.feed(b"\x1b[?1049l");

        assert_eq!(ledger.kitty_flags(), 5);
    }

    #[test]
    fn the_fixed_reset_covers_every_reset_the_ledger_can_emit() {
        for screen in ["47", "1047", "1049"] {
            let everything = [
                ALL_MODES,
                format!("\x1b[?{screen}h").as_bytes(),
                REGION_AND_UPDATE,
            ]
            .concat();
            let mut ledger = fed(&everything);
            let reset = ledger.reset();

            ledger.feed(FIXED_RESET);

            assert_eq!(ledger.reset(), b"", "alternate screen {screen}");
            for body in reset
                .split(|&byte| byte == 0x1b)
                .filter(|body| !body.is_empty())
            {
                let sequence = [&b"\x1b"[..], body].concat();
                // Popping the whole kitty stack also clears its flags, and leaving 1049 leaves the
                // alternate screen whichever number entered it.
                let covering = if sequence.ends_with(b"u") {
                    b"\x1b[<99u".to_vec()
                } else if sequence == format!("\x1b[?{screen}l").as_bytes() {
                    b"\x1b[?1049l".to_vec()
                } else {
                    sequence.clone()
                };
                assert!(
                    contains(FIXED_RESET, &covering),
                    "alternate screen {screen}: {}",
                    String::from_utf8_lossy(&sequence)
                );
            }
        }
    }
}
