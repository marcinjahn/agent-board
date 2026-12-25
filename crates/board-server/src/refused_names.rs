//! Which of the host names the `Host` guard refused are still to be logged. The callers choose the
//! names, so what is remembered of them, and with it what is logged, is bounded.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

const MAX_NAMES: usize = 32;
/// The length of the longest name DNS allows.
const MAX_NAME_LENGTH: usize = 253;

/// The refused names seen so far.
#[derive(Debug, Default)]
pub(crate) struct RefusedNames(Mutex<HashSet<String>>);

impl RefusedNames {
    /// `name` in lower case, if this is the first time it is noted and it is within the bounds on
    /// the length of a name and on the number of names; `None` otherwise.
    pub fn note(&self, name: &str) -> Option<String> {
        if name.len() > MAX_NAME_LENGTH {
            return None;
        }
        let name = name.to_ascii_lowercase();
        // A name is added by one call, so a request that panicked leaves nothing half-done behind.
        let mut names = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        (names.len() < MAX_NAMES && names.insert(name.clone())).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_new_once_whatever_its_letter_case() {
        let names = RefusedNames::default();

        assert_eq!(names.note("Board.LAN").as_deref(), Some("board.lan"));
        for again in ["board.lan", "BOARD.LAN", "Board.LAN"] {
            assert_eq!(names.note(again), None, "{again}");
        }
        assert_eq!(names.note("pc.lan").as_deref(), Some("pc.lan"));
    }

    #[test]
    fn no_name_is_new_after_32_names() {
        let names = RefusedNames::default();
        for number in 0..32 {
            assert!(names.note(&format!("pc{number}.lan")).is_some(), "{number}");
        }

        assert_eq!(names.note("board.lan"), None);
        assert_eq!(names.note("pc0.lan"), None);
    }

    #[test]
    fn a_name_longer_than_253_characters_is_never_new() {
        let names = RefusedNames::default();

        assert!(names.note(&"a".repeat(253)).is_some());
        assert_eq!(names.note(&"a".repeat(254)), None);
    }
}
