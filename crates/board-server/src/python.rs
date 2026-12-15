//! Python's text rules, where the board's behaviour depends on them.

/// Python's `str.strip()`: it also strips the four information separators, which `char` does not
/// count as whitespace.
pub(crate) fn strip(text: &str) -> &str {
    text.trim_matches(|character: char| {
        character.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&character)
    })
}

#[cfg(test)]
mod tests {
    use super::strip;

    #[test]
    fn strips_what_python_strips() {
        assert_eq!(strip(" \t\u{a0}a b\u{1c}\u{3000}\n"), "a b");
        assert_eq!(strip("\u{200b}a"), "\u{200b}a");
        assert_eq!(strip("  "), "");
    }
}
