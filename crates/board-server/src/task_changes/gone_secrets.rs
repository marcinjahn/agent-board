//! Denied files that are gone, whose content must not come back under another name.
//!
//! `git` pairs a file that is gone with one other file at most, and only with one that is similar
//! enough. So the text of each diff is compared here with every such content, just before it is
//! shown. The contents are held in memory alone.

use std::collections::BTreeSet;

use board_core::task_changes::DenyList;

use super::comparison::Comparison;
use super::limits::Limits;
use super::listing::Entry;
use crate::repository_reads::{ChangeKind, MissingFile, ObjectId, ReadFailure, RepositoryPath};

/// How many bytes next to each other are compared as one.
const WINDOW: usize = 8;

/// Two texts resemble each other when they share one in this many windows of the smaller one.
const SHARED_PART: usize = 4;

/// The denied files that `comparison`, whose files are `entries`, has only on its older side.
pub async fn gone_files(
    comparison: Comparison<'_>,
    entries: &[Entry],
    deny: &DenyList,
) -> Result<Vec<MissingFile>, ReadFailure> {
    let mut gone = comparison.missing_files().await?;
    gone.extend(entries.iter().filter_map(|entry| {
        let change = entry.change()?;
        let is_gone = change.new.is_none()
            || matches!(change.kind, ChangeKind::Renamed | ChangeKind::TypeChanged);
        let old = change.old.as_ref()?;
        (is_gone && !old.is_submodule()).then(|| MissingFile {
            path: change.old_path.as_ref().unwrap_or(&change.path).clone(),
            id: old.id.clone(),
        })
    }));
    gone.retain(|file| deny.denies(file.path.as_bytes(), None));
    Ok(gone)
}

/// What is known of the contents of the denied files that are gone.
#[derive(Debug)]
pub enum GoneSecrets {
    Known(Vec<Windows>),
    /// There are such files, but not all could be read or compared.
    Uncertain,
}

impl GoneSecrets {
    pub async fn read(
        comparison: Comparison<'_>,
        gone: Vec<MissingFile>,
        limits: &Limits,
    ) -> Result<Self, ReadFailure> {
        if gone.is_empty() {
            return Ok(Self::Known(Vec::new()));
        }
        let mut paths = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for file in gone {
            let Some(id) = file.id else {
                return Ok(Self::Uncertain);
            };
            paths.insert(file.path);
            ids.insert(id);
        }
        if ids.len() > limits.gone_files || is_any_filtered(comparison, paths).await? {
            return Ok(Self::Uncertain);
        }
        let ids: Vec<_> = ids.into_iter().collect();
        match contents(comparison, &ids, limits.gone_bytes).await {
            Ok(Some(contents)) => Ok(Self::Known(contents)),
            Ok(None) | Err(ReadFailure::CannotBeRead | ReadFailure::Failed(_)) => {
                Ok(Self::Uncertain)
            }
            Err(failure) => Err(failure),
        }
    }

    pub const fn is_uncertain(&self) -> bool {
        matches!(self, Self::Uncertain)
    }

    /// Whether `patch` shows, or may show, one of the contents.
    pub fn may_be_in(&self, patch: &str) -> bool {
        match self {
            Self::Uncertain => true,
            Self::Known(contents) if contents.is_empty() => false,
            Self::Known(contents) => {
                let shown = Windows::of(shown_lines(patch));
                contents.iter().any(|content| content.resembles(&shown))
            }
        }
    }
}

/// Whether a filter transforms one of `paths`. What is committed of such a file is not what its
/// working file held.
async fn is_any_filtered(
    comparison: Comparison<'_>,
    paths: BTreeSet<RepositoryPath>,
) -> Result<bool, ReadFailure> {
    let paths: Vec<_> = paths.into_iter().collect();
    let attributes = comparison.attributes(&paths).await?;
    Ok(attributes.iter().any(|given| given.filter.is_some()))
}

/// `None` when they have more than `most` bytes.
async fn contents(
    comparison: Comparison<'_>,
    ids: &[ObjectId],
    most: u64,
) -> Result<Option<Vec<Windows>>, ReadFailure> {
    let sizes = comparison.sizes(ids).await?;
    if sizes.into_iter().fold(0, u64::saturating_add) > most {
        return Ok(None);
    }
    let mut contents = Vec::with_capacity(ids.len());
    for id in ids {
        let content = comparison.content(id).await?;
        // A diff is made text in the same way.
        contents.push(Windows::of([&*String::from_utf8_lossy(&content)]));
    }
    Ok(Some(contents))
}

/// The lines of the files in `patch`, without the marks before them.
fn shown_lines(patch: &str) -> impl Iterator<Item = &str> {
    patch
        .split_inclusive('\n')
        .skip_while(|line| !line.starts_with("@@ "))
        .filter_map(|line| line.strip_prefix([' ', '+', '-']))
}

/// The pieces of a text, white space left out.
#[derive(Debug)]
pub struct Windows {
    /// Each run of `WINDOW` bytes once, in order. A shorter text has none.
    sorted: Vec<[u8; WINDOW]>,
    text: Vec<u8>,
}

impl Windows {
    fn of<'a>(parts: impl IntoIterator<Item = &'a str>) -> Self {
        let text: Vec<u8> = parts
            .into_iter()
            .flat_map(str::bytes)
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        let mut sorted: Vec<[u8; WINDOW]> = text.array_windows().copied().collect();
        sorted.sort_unstable();
        sorted.dedup();
        Self { sorted, text }
    }

    fn resembles(&self, other: &Self) -> bool {
        let (small, large) = if self.sorted.len() <= other.sorted.len() {
            (self, other)
        } else {
            (other, self)
        };
        if small.sorted.is_empty() {
            let (short, long) = if self.text.len() <= other.text.len() {
                (&self.text, &other.text)
            } else {
                (&other.text, &self.text)
            };
            return !short.is_empty() && long.windows(short.len()).any(|part| part == short);
        }
        let shared = small
            .sorted
            .iter()
            .filter(|window| large.sorted.binary_search(window).is_ok())
            .count();
        shared * SHARED_PART >= small.sorted.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "USER=somebody\nPASSWORD=correct horse battery\nHOST=example.com\n";

    fn resembles(one: &str, other: &str) -> bool {
        let (one, other) = (Windows::of([one]), Windows::of([other]));
        let answer = one.resembles(&other);
        assert_eq!(answer, other.resembles(&one), "it depends on the order");
        answer
    }

    #[test]
    fn a_text_resembles_one_that_holds_a_good_part_of_it() {
        let around = "a line of something else\n".repeat(200);
        for other in [
            SECRET.to_owned(),
            SECRET.replace("somebody", "nobody"),
            SECRET.replace('\n', "\r\n    "),
            "PASSWORD=correct horse battery\n".to_owned(),
            format!("{around}{SECRET}{around}"),
        ] {
            assert!(resembles(SECRET, &other), "{other}");
        }
    }

    #[test]
    fn a_text_does_not_resemble_another_one() {
        for other in [
            "",
            "\n",
            "fn main() {}\n",
            "a list of the users of a host\n",
        ] {
            assert!(!resembles(SECRET, other), "{other}");
        }
    }

    #[test]
    fn a_short_text_is_looked_for_as_a_whole() {
        assert!(resembles("a=1\n", "let a = 1;\n"));
        assert!(!resembles("a=1\n", "let a = 2;\n"));
        assert!(!resembles("", "let a = 1;\n"));
    }

    #[test]
    fn only_the_lines_of_a_patch_are_compared() {
        let secrets = GoneSecrets::Known(vec![Windows::of(["index.txt"])]);
        let patch = "diff --git a/index.txt b/index.txt\n--- a/index.txt\n+++ b/index.txt\n\
                     @@ -1 +1 @@\n-old\n+";
        assert!(!secrets.may_be_in(&format!("{patch}new\n")));
        assert!(secrets.may_be_in(&format!("{patch}index.txt\n")));
        assert!(GoneSecrets::Uncertain.may_be_in(patch));
    }
}
