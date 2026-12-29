//! A cleanup as it is asked for and answered over `POST /api/cleanup`. The answers are also what a
//! caller makes of its own [`Selection`] and [`Outcome`], so that both read the same.

use std::path::PathBuf;
use std::time::SystemTime;

use board_core::time::format_seconds;
use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};

use super::entry::Entry;
use super::removal::{Failed, Kept, Outcome};
use super::selection::{HeldBack, Selection, Unclear};

/// Asks what can go or, with `remove`, removes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CleanupRequest {
    /// The state directory the caller means, as an absolute path. A server with another one
    /// refuses.
    pub state_dir: PathBuf,
    /// How long ago something was last changed, at least, for it to go.
    pub older_than_seconds: u64,
    /// The ids of the listed entries to remove; `None` asks for the listing.
    #[serde(
        default,
        deserialize_with = "ids",
        skip_serializing_if = "Option::is_none"
    )]
    pub remove: Option<Vec<String>>,
}

/// A list that is there, so that `null` is not taken for a request to list.
fn ids<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<String>>, D::Error> {
    Vec::deserialize(deserializer).map(Some)
}

/// An [`Entry`] as it is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedEntry {
    pub id: String,
    pub kind: String,
    pub name: String,
    /// Only a session can be.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// In the form of the times on a board.
    pub last_changed: String,
    pub bytes: u64,
}

impl From<&Entry> for ListedEntry {
    fn from(entry: &Entry) -> Self {
        Self {
            id: entry.id(),
            kind: entry.kind().to_string(),
            name: entry.name().to_owned(),
            archived: entry.is_archived(),
            last_changed: stamp(entry.last_changed()),
            bytes: entry.bytes(),
        }
    }
}

/// A file time that is out of range can only be an ancient one, as a time in the future is never
/// selected.
fn stamp(time: SystemTime) -> String {
    format_seconds(Timestamp::try_from(time).unwrap_or(Timestamp::MIN))
}

/// What can go.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub entries: Vec<ListedEntry>,
    /// The size of all entries together.
    pub bytes: u64,
    pub unclear: Vec<Unclear>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_back: Option<HeldBack>,
    /// How many sessions stay only because they have a pause.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub paused_kept: usize,
}

impl From<&Selection> for Listing {
    fn from(selection: &Selection) -> Self {
        Self {
            entries: selection.entries().iter().map(ListedEntry::from).collect(),
            bytes: selection.bytes(),
            unclear: selection.unclear().to_vec(),
            held_back: selection.held_back().cloned(),
            paused_kept: selection.paused_kept(),
        }
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands a reference")]
const fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// The line that says how many sessions stay only because they have a pause, `None` for none.
#[must_use]
pub fn paused_kept_line(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 paused session kept".to_owned()),
        _ => Some(format!("{count} paused sessions kept")),
    }
}

/// What became of the entries that were to go.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovalReport {
    pub removed: Vec<ListedEntry>,
    /// The size of everything removed.
    pub bytes: u64,
    pub kept: Vec<Kept>,
    pub failed: Vec<Failed>,
    /// How many sessions stay only because they have a pause.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub paused_kept: usize,
}

impl RemovalReport {
    /// The report of the removal from `selection` that had this `outcome`.
    #[must_use]
    pub fn new(selection: &Selection, outcome: &Outcome) -> Self {
        Self {
            removed: outcome.removed.iter().map(ListedEntry::from).collect(),
            bytes: outcome.bytes(),
            kept: outcome.kept.clone(),
            failed: outcome.failed.clone(),
            paused_kept: selection.paused_kept(),
        }
    }
}
