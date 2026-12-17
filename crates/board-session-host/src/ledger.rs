//! The mode ledger: the terminal modes the program has switched on, followed through its output.

use std::collections::BTreeSet;

use vte::{Params, Parser, Perform};

/// The most entries a kitty keyboard flag stack holds; pushing onto a full stack drops the oldest.
const KITTY_STACK_LIMIT: usize = 16;

const MOUSE_MODES: [u16; 7] = [1000, 1002, 1003, 1005, 1006, 1015, 1016];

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
    #[must_use]
    pub fn replay(&self) -> Vec<u8> {
        self.modes.replay()
    }

    /// Bytes that return a terminal in the recorded modes to defaults. Empty when every mode is at its default.
    #[must_use]
    pub fn reset(&self) -> Vec<u8> {
        self.modes.reset()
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

#[derive(Default)]
struct Modes {
    cursor: Cursor,
    keyboard: Keyboard,
    /// Mouse tracking and encoding modes that are on. Every tracking mode numbers below every
    /// encoding mode, so iterating the set lists tracking first.
    mouse: BTreeSet<u16>,
    focus_reporting: bool,
    bracketed_paste: bool,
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
            1004 => self.focus_reporting = on,
            2004 => self.bracketed_paste = on,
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
        if self.focus_reporting {
            push_str(&mut out, "\x1b[?1004h");
        }
        if self.bracketed_paste {
            push_str(&mut out, "\x1b[?2004h");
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
        if self.focus_reporting {
            push_str(&mut out, "\x1b[?1004l");
        }
        if self.bracketed_paste {
            push_str(&mut out, "\x1b[?2004l");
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
        \x1b[?1h\x1b=\x1b[?25l\x1b[4 q\x1b[?1003;1006h\x1b[?1004h\x1b[?2004h\x1b[>4;2m\
        \x1b]2;a title\x07";

    const ALL_MODES_REPLAY: &[u8] = b"\x1b[=2;1u\x1b[>5u\x1b[>9u\x1b[?1049h\x1b[>3u\
        \x1b[?1h\x1b=\x1b[?25l\x1b[4 q\x1b[?1003h\x1b[?1006h\x1b[?1004h\x1b[?2004h\x1b[>4;2m\
        \x1b]2;a title\x1b\\";

    const ALL_MODES_RESET: &[u8] = b"\x1b[?1l\x1b>\x1b[?25h\x1b[0 q\x1b[?1003l\x1b[?1006l\
        \x1b[?1004l\x1b[?2004l\x1b[>4m\x1b[<1u\x1b[?1049l\x1b[<2u\x1b[=0;1u";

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
        let ledger = fed(b"\x1b[?7l\x1b[?12h\x1b[?1048h\x1b[?2026h\x1b[4h\x1b[1;31m");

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
}
