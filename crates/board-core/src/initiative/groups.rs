//! Sorts the phases of a plan into the groups that the page shows them in.
//!
//! The page sorts them by itself too, so both must agree: `groupOf` in
//! `web/src/rules/initiative-section.ts` is the same rule, and the tests of both read the cases in
//! `web/tests/fixtures/initiative-groups.json`.

use serde::Serialize;

use super::plan::{COMPLETED, IN_PROGRESS};
use super::sentences::{Mark, Says};

const FOR_USER: &str = "waits for you";
/// How the sentences begin that tell of work on a phase, whatever its status is.
const UNDER_WAY: [&str; 4] = [
    "waits for CI: ",
    "no checks reported yet",
    "you did ",
    "you answered ",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(test, serde(rename_all = "lowercase"))]
pub(super) enum Group {
    /// Those that wait for the user.
    Waiting,
    Work,
    Next,
    Completed,
}

impl Group {
    /// The group of a phase with this status that says `says`.
    pub fn of(status: Option<&str>, says: &Says) -> Self {
        let is_completed = status == Some(COMPLETED);
        if is_completed && says.mark != Mark::Warn {
            Self::Completed
        } else if waits_for_user(says) {
            Self::Waiting
        } else if is_completed || status == Some(IN_PROGRESS) || is_under_way(says) {
            Self::Work
        } else {
            Self::Next
        }
    }
}

/// How many phases of a plan are in each group.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(super) struct Groups {
    waiting: usize,
    work: usize,
    next: usize,
    completed: usize,
}

impl Groups {
    pub fn count(phases: impl Iterator<Item = Group>) -> Self {
        let mut groups = Self::default();
        for group in phases {
            *match group {
                Group::Waiting => &mut groups.waiting,
                Group::Work => &mut groups.work,
                Group::Next => &mut groups.next,
                Group::Completed => &mut groups.completed,
            } += 1;
        }
        groups
    }
}

/// The mark alone does not tell: a phase that waits for another or for a check has the same one.
fn waits_for_user(says: &Says) -> bool {
    let goes_on_with_word = |rest: &str| {
        rest.starts_with(|next: char| next.is_ascii_alphanumeric() || next == '_')
    };
    says.mark == Mark::Waiting
        && says
            .text
            .strip_prefix(FOR_USER)
            .is_some_and(|rest| !goes_on_with_word(rest))
}

fn is_under_way(says: &Says) -> bool {
    says.mark == Mark::Running || UNDER_WAY.iter().any(|start| says.text.starts_with(start))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        name: String,
        status: Option<String>,
        #[serde(flatten)]
        says: Says,
        group: Group,
    }

    #[test]
    fn every_case_is_in_the_group_that_the_page_puts_it_in() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web/tests/fixtures/initiative-groups.json");
        let text = fs::read_to_string(path).unwrap();
        let cases: Vec<Case> = serde_json::from_str(&text).unwrap();

        assert!(!cases.is_empty());
        for case in &cases {
            let group = Group::of(case.status.as_deref(), &case.says);
            assert_eq!(group, case.group, "{}", case.name);
        }
    }
}
