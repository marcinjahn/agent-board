use std::fmt;

/// The full id of a commit: 40 or 64 lower-case hexadecimal digits. Being nothing else, it can be
/// handed to `git` and put into an address as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CommitId(String);

impl CommitId {
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        (matches!(text.len(), 40 | 64) && text.bytes().all(is_digit))
            .then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_lower_case_hash_is_a_commit_id() {
        for length in [40, 64] {
            let text = "0a".repeat(length / 2);
            let id = CommitId::from_text(&text).expect("an id");
            assert_eq!(id.as_str(), text);
            assert_eq!(id.to_string(), text);
        }
        for text in [
            String::new(),
            "a".repeat(39),
            "a".repeat(41),
            "a".repeat(63),
            "a".repeat(65),
            "A".repeat(40),
            "g".repeat(40),
            format!("{}\n", "a".repeat(39)),
        ] {
            assert_eq!(CommitId::from_text(&text), None, "{text:?}");
        }
    }
}
