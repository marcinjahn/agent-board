//! How a whole message, a browser viewer's or the board server's own, reaches the program: as one
//! paste, then Enter.

const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";
/// The kitty keyboard flag that reports every key as an escape code, Enter included.
const REPORT_ALL_KEYS: u32 = 0b1000;
const ENTER_ESCAPE_CODE: &[u8] = b"\x1b[13u";
const ENTER: u8 = b'\r';

/// The input that delivers `text` to the program and presses Enter.
///
/// The text is wrapped in a bracketed paste when the program has turned that on, and Enter is sent
/// the way the program's keyboard mode asks for it.
pub(super) fn encode(text: &str, bracketed_paste: bool, kitty_flags: u32) -> Vec<u8> {
    let text = without_paste_end(text);
    let mut input = if bracketed_paste {
        format!("{PASTE_START}{text}{PASTE_END}").into_bytes()
    } else {
        text.into_bytes()
    };
    if kitty_flags & REPORT_ALL_KEYS == 0 {
        input.push(ENTER);
    } else {
        input.extend_from_slice(ENTER_ESCAPE_CODE);
    }
    input
}

/// `text` without the marker that ends a bracketed paste, so that it cannot end the paste early.
/// Removing a marker can join the bytes around it into a new one, so this repeats until none is
/// left.
fn without_paste_end(text: &str) -> String {
    let mut text = text.to_owned();
    while text.contains(PASTE_END) {
        text = text.replace(PASTE_END, "");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_in_bracketed_paste_gets_the_text_as_a_paste_and_then_enter() {
        assert_eq!(
            encode("hello", true, 0),
            b"\x1b[200~hello\x1b[201~\r".to_vec()
        );
    }

    #[test]
    fn a_program_without_bracketed_paste_gets_the_text_as_it_is_and_then_enter() {
        assert_eq!(encode("hello", false, 0), b"hello\r".to_vec());
    }

    #[test]
    fn lines_of_a_multi_line_text_are_kept() {
        assert_eq!(
            encode("one\ntwo\r\nthree", true, 0),
            b"\x1b[200~one\ntwo\r\nthree\x1b[201~\r".to_vec()
        );
        assert_eq!(encode("one\ntwo", false, 0), b"one\ntwo\r".to_vec());
    }

    #[test]
    fn an_empty_text_is_just_enter() {
        assert_eq!(encode("", false, 0), b"\r".to_vec());
        assert_eq!(encode("", true, 0), b"\x1b[200~\x1b[201~\r".to_vec());
    }

    #[test]
    fn enter_is_an_escape_code_when_every_key_is_reported_as_one() {
        for flags in [0b1000, 0b1001, 0b1111] {
            assert_eq!(
                encode("hi", true, flags),
                b"\x1b[200~hi\x1b[201~\x1b[13u".to_vec(),
                "{flags:#b}"
            );
            assert_eq!(
                encode("hi", false, flags),
                b"hi\x1b[13u".to_vec(),
                "{flags:#b}"
            );
        }
    }

    #[test]
    fn enter_stays_a_carriage_return_while_the_flag_for_all_keys_is_off() {
        for flags in [0b0001, 0b0010, 0b0100, 0b10000, 0b10111] {
            assert_eq!(encode("hi", false, flags), b"hi\r".to_vec(), "{flags:#b}");
        }
    }

    #[test]
    fn the_end_of_a_paste_is_removed_from_the_text_wherever_it_is() {
        assert_eq!(
            encode("a\x1b[201~b\x1b[201~", true, 0),
            b"\x1b[200~ab\x1b[201~\r".to_vec()
        );
        assert_eq!(encode("a\x1b[201~b", false, 0), b"ab\r".to_vec());
    }

    #[test]
    fn removing_an_end_of_a_paste_cannot_leave_a_new_one_behind() {
        assert_eq!(
            encode("\x1b[20\x1b[201~1~", true, 0),
            b"\x1b[200~\x1b[201~\r".to_vec()
        );
    }

    #[test]
    fn other_escape_sequences_in_the_text_are_left_alone() {
        assert_eq!(
            encode("\x1b[200~x\x1b[31m", true, 0),
            b"\x1b[200~\x1b[200~x\x1b[31m\x1b[201~\r".to_vec()
        );
    }
}
