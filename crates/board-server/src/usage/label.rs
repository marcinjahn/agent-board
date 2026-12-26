//! The name an account is shown by.

use std::fmt;

const MAX_CHARACTERS: usize = 24;

/// An alias that passed the checks of [`Label::new`], or "Account N".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label(String);

impl Label {
    /// The alias of the account in slot `number` if it may be shown, else "Account N". `private`
    /// are the names the alias must not repeat.
    pub fn new(number: u64, alias: Option<&str>, private: [Option<&str>; 2]) -> Self {
        let alias = alias.map(str::trim).filter(|alias| {
            is_plain(alias)
                && !is_slot_name(alias)
                && !private
                    .into_iter()
                    .flatten()
                    .any(|name| is_same_name(alias, name))
        });
        Self(alias.map_or_else(|| format!("Account {number}"), str::to_owned))
    }
}

impl fmt::Display for Label {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

fn is_plain(alias: &str) -> bool {
    !alias.is_empty()
        && alias.chars().count() <= MAX_CHARACTERS
        && alias.chars().all(|character| {
            character.is_alphabetic()
                || character.is_ascii_digit()
                || matches!(character, ' ' | '-' | '_' | '.')
        })
}

/// Whether the alias reads like the label of a slot, which may be another account's.
fn is_slot_name(alias: &str) -> bool {
    let mut words = alias.split_whitespace();
    words
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("account"))
        && words
            .next()
            .is_some_and(|word| word.chars().all(|character| character.is_ascii_digit()))
        && words.next().is_none()
}

fn is_same_name(alias: &str, name: &str) -> bool {
    alias.to_lowercase() == name.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(alias: &str) -> String {
        Label::new(3, Some(alias), [None, None]).to_string()
    }

    #[test]
    fn a_plain_alias_is_the_label() {
        for alias in [
            "example-one",
            "Example_2.b c",
            "Żółty przykład",
            "7",
            "Account",
            "Account three",
            "Account 3 b",
            "My account 3",
        ] {
            assert_eq!(label(alias), alias);
        }
    }

    #[test]
    fn an_alias_is_trimmed() {
        assert_eq!(label("  example-one\n"), "example-one");
    }

    #[test]
    fn an_account_without_an_alias_is_named_by_its_slot() {
        assert_eq!(Label::new(3, None, [None, None]).to_string(), "Account 3");
        assert_eq!(label(""), "Account 3");
        assert_eq!(label(" \t "), "Account 3");
    }

    #[test]
    fn an_alias_has_at_most_24_characters() {
        let longest = "ż".repeat(24);
        assert_eq!(label(&longest), longest);
        assert_eq!(label(&format!("  {longest}  ")), longest);
        assert_eq!(label(&"ż".repeat(25)), "Account 3");
    }

    #[test]
    fn an_alias_with_any_other_character_is_not_shown() {
        for alias in [
            "one@example.invalid",
            "<b>one</b>",
            "one/two",
            "one\ttwo",
            "one\ntwo",
            "one\u{a0}two",
            "one\u{202e}two",
            "one\u{1f600}",
        ] {
            assert_eq!(label(alias), "Account 3", "{alias:?}");
        }
    }

    #[test]
    fn an_alias_that_reads_like_a_slot_is_not_shown() {
        for alias in ["Account 7", "account 7", "ACCOUNT 07", "Account  7"] {
            assert_eq!(label(alias), "Account 3", "{alias:?}");
        }
    }

    #[test]
    fn an_alias_that_repeats_a_private_name_is_not_shown() {
        let cases = [
            ("Example Org", "Example Org"),
            (" example org ", "Example Org"),
            ("Example Org", "  EXAMPLE ORG "),
            ("PRZYKŁAD", "przykład"),
        ];

        for (alias, name) in cases {
            for private in [[Some(name), None], [None, Some(name)]] {
                assert_eq!(
                    Label::new(3, Some(alias), private).to_string(),
                    "Account 3",
                    "{alias:?} {private:?}"
                );
            }
        }
    }

    #[test]
    fn other_and_empty_private_names_leave_the_alias() {
        for private in [
            [Some(""), Some("  ")],
            [Some("one@example.invalid"), Some("Example Org")],
        ] {
            assert_eq!(
                Label::new(3, Some("Example"), private).to_string(),
                "Example"
            );
        }
    }
}
