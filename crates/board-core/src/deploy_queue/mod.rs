//! The deploy queue: every pull request or workflow run that is to go to production, is on its
//! way there or got there lately, for the whole board.
//!
//! 1. An entry is requested by the owner or added by the hub, and there is one for each address.
//!    Its id has the owner of the repository in it; one [carried over](DeployQueue::carried_over)
//!    from a board keeps the id it had there.
//! 2. One session is the accepted hub. Only it writes how far the entries are, and it is told of
//!    the owner's presses by [lines](DueLine) typed into it.
//! 3. A deploy note is never typed. The hub reads it, so nothing of an entry with a note is typed
//!    into a hub that did not declare that it reads notes, and a note is not taken for an entry
//!    that such a hub already has.
//! 4. What the owner is shown and called for is decided by [`DeployQueue::answer`] alone.
//!
//! An operation answers what happened as [`Applied`](crate::delivery::Applied). The caller holds
//! the board-write lock, saves a changed queue and only then records the events, and passes the
//! time: nothing here reads a clock. A queue whose operation was refused did not change.

mod answer;
mod carry_over;
mod entry;
mod facts;
mod file;
mod hub;
mod items;
mod lines;
mod refusal;
mod requests;
#[cfg(test)]
pub(crate) mod test_support;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) use self::answer::Heard;
pub use self::answer::{
    Action, Call, CallKind, DeploysAnswer, DeploysSummary, EntryView, HubState, HubToAccept,
    HubView, LineState, LineView, Need, PullDeploy, Section, Waits,
};
pub use self::entry::{DeployNote, Entry, EntryState, Hold, Question, Requester, Signal};
pub use self::facts::{DeclaredSession, Facts, HubFacts, Offer, ShownSession, Standing};
pub use self::file::FileError;
pub use self::hub::{AcceptedHub, Declaration, Declared};
pub use self::lines::{DueLine, Line, LineKind, ShownKind};
pub use self::refusal::{KEYLESS, MAX_NOTE_CHARS, NOTE_UNREAD, QueueRefusal};
pub use self::requests::{CalledOff, DeployRequest, Outcome, Placed};

use crate::deployments::{Address, DeploymentError};
use crate::events::PendingEvent;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeployQueue {
    /// The number of the last change of an entry. It only rises, and starts above the numbers the
    /// carried rows had, so that a reader of the items sees every change.
    seq: i64,
    hub: Option<AcceptedHub>,
    /// The session that was accepted last, also after it ended.
    last_hub: Option<String>,
    /// The sessions that say they are the hub and are not accepted.
    declared: Vec<Declaration>,
    entries: Vec<Entry>,
}

impl DeployQueue {
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    #[must_use]
    pub const fn hub(&self) -> Option<&AcceptedHub> {
        self.hub.as_ref()
    }

    /// The session that is the accepted hub or was it last, whose board shows the entries as
    /// items.
    #[must_use]
    pub fn last_hub(&self) -> Option<&str> {
        self.last_hub.as_deref()
    }

    /// The sessions that say they are the hub and wait to be accepted.
    #[must_use]
    pub fn declared(&self) -> &[Declaration] {
        &self.declared
    }

    /// # Errors
    ///
    /// Returns [`DeploymentError::NoSuchRow`] when the queue has no entry of this id.
    pub fn entry(&self, id: &str) -> Result<&Entry, QueueRefusal> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| DeploymentError::NoSuchRow(id.to_owned()).into())
    }

    fn position(&self, id: &str) -> Result<usize, QueueRefusal> {
        self.entries
            .iter()
            .position(|entry| entry.id == id)
            .ok_or_else(|| DeploymentError::NoSuchRow(id.to_owned()).into())
    }

    /// The position of an entry that is not finished.
    fn open_position(&self, id: &str) -> Result<usize, QueueRefusal> {
        let position = self.position(id)?;
        if self.entries[position].state.is_finished() {
            return Err(QueueRefusal::Finished(id.to_owned()));
        }
        Ok(position)
    }

    fn position_of(&self, address: &Address) -> Option<usize> {
        self.entries.iter().position(|entry| entry.is_of(address))
    }

    fn next_order(&self) -> u64 {
        self.entries
            .iter()
            .map(|entry| entry.order)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// Notes that the entry at `position` changed at `at`.
    fn touch(&mut self, position: usize, at: Timestamp) {
        self.seq = self.seq.saturating_add(1);
        let entry = &mut self.entries[position];
        entry.seq = self.seq;
        entry.updated_at = at;
    }

    /// Whether the accepted hub declared itself without saying that it reads notes.
    fn hub_ignores_notes(&self) -> bool {
        self.hub
            .as_ref()
            .is_some_and(|hub| hub.declared && !hub.reads_notes)
    }

    /// Whether the entry has a note that the accepted hub does not read.
    pub(crate) fn is_unread(&self, entry: &Entry) -> bool {
        entry.note.is_some() && self.hub_ignores_notes()
    }
}

/// An event about one entry, which tells its id and address only.
fn entry_event(name: &'static str, entry: &Entry) -> PendingEvent {
    PendingEvent::new(
        name,
        [
            ("item", Value::from(entry.id.as_str())),
            ("url", entry.url.as_str().into()),
        ],
    )
}
