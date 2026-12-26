//! The names of the paired devices. A name is shown in a terminal and written to the event log,
//! and whoever redeems a pairing code can choose it.

const MAX_CHARS: usize = 40;
const DEFAULT: &str = "device";

/// The part of `text` that can be a name: its printable characters, on one line and not too long.
/// `None` when nothing is left.
pub(super) fn cleaned(text: &str) -> Option<String> {
    let mut name = String::new();
    for word in text.split_whitespace() {
        let mut printable = word
            .chars()
            .filter(|&letter| is_printable(letter))
            .peekable();
        if printable.peek().is_some() && !name.is_empty() {
            name.push(' ');
        }
        name.extend(printable);
    }
    let name = shortened(&name, MAX_CHARS);
    (!name.is_empty()).then(|| name.to_owned())
}

/// The name of a new device: `wanted` or a plain default, with a number behind it when one of the
/// `taken` has it already.
pub(super) fn unused(wanted: Option<String>, taken: &[&str]) -> String {
    let wanted = wanted.unwrap_or_else(|| DEFAULT.to_owned());
    if !taken.contains(&wanted.as_str()) {
        return wanted;
    }
    let mut number = 2_usize;
    loop {
        let ending = format!(" {number}");
        let name = format!("{}{ending}", shortened(&wanted, MAX_CHARS - ending.len()));
        if !taken.contains(&name.as_str()) {
            return name;
        }
        number += 1;
    }
}

/// Whether `letter` shows as itself. A character without a shape of its own, like one that turns
/// the direction of the text around, could make one name look like another.
fn is_printable(letter: char) -> bool {
    matches!(letter, '\'' | '"' | '\\') || letter.escape_debug().len() == 1
}

fn shortened(name: &str, chars: usize) -> &str {
    let end = name
        .char_indices()
        .nth(chars)
        .map_or(name.len(), |(index, _)| index);
    name[..end].trim_end()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_paired_device_is_one_line_of_printable_characters() {
        for (text, name) in [
            ("Phone", "Phone"),
            ("  Anna's   \"small\" tablet\n", "Anna's \"small\" tablet"),
            ("Phone\u{1b}[31m\u{7}", "Phone[31m"),
            ("Pho\u{202e}ne", "Phone"),
            ("one \u{200b} two", "one two"),
            ("a\u{a0}b\tc", "a b c"),
            ("Żółw 🐢", "Żółw 🐢"),
        ] {
            assert_eq!(cleaned(text).as_deref(), Some(name), "{text:?}");
        }
        for text in ["", " \n", "\u{1b}", "\u{200b}"] {
            assert_eq!(cleaned(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_name_of_a_paired_device_is_cut_at_its_longest() {
        let name = cleaned(&"ż".repeat(60)).unwrap();

        assert_eq!(name, "ż".repeat(MAX_CHARS));
    }

    #[test]
    fn a_paired_device_whose_name_is_taken_gets_a_number() {
        let wanted = |name: &str| Some(name.to_owned());

        assert_eq!(unused(wanted("Phone"), &["Tablet"]), "Phone");
        assert_eq!(unused(wanted("Phone"), &["Phone"]), "Phone 2");
        assert_eq!(unused(wanted("Phone"), &["Phone", "Phone 2"]), "Phone 3");
        assert_eq!(unused(None, &[]), "device");
        assert_eq!(unused(None, &["device"]), "device 2");
        let long = "x".repeat(MAX_CHARS);
        assert_eq!(
            unused(wanted(&long), &[&long]),
            format!("{} 2", "x".repeat(MAX_CHARS - 2))
        );
    }
}
