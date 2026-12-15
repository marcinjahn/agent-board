//! The rule for session and item ids.

/// Whether `value` is a valid session or item id: `[A-Za-z0-9_-][A-Za-z0-9_.-]*`. The first
/// character cannot be a dot, so no id is a path of its own.
#[must_use]
pub fn is_valid_id(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric() || matches!(first, '_' | '-'))
        && characters.all(|next| next.is_ascii_alphanumeric() || matches!(next, '_' | '-' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_matched_as_the_pattern_says() {
        for valid in ["a", "_", "-", "-a", "a.b", "A-1_z.9", "a..b", "a."] {
            assert!(is_valid_id(valid), "{valid}");
        }
        for invalid in [
            "", ".", "..", ".a", "a/b", "a%2Fb", "a b", "é", "a\n", "a\0", "a:b",
        ] {
            assert!(!is_valid_id(invalid), "{invalid:?}");
        }
    }
}
