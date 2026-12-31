//! The lines that tell the accepted hub what was read of the deployments, and what calls the owner
//! for them while there is no hub.
//!
//! 1. Only a hub that [declared](DeployLines::declare) that it takes them is typed them.
//! 2. [`DeployLines::update`] keeps one record for each event and round of an entry, so that each is
//!    typed once. It is to be called after every change of the queue, the readings, a declaration or
//!    [what is ready](DeployLines::note_ready).
//! 3. [`Deployments`] is the queue, the readings and these lines as one: what is due in which order
//!    and what the owner is shown. The queue's own [lines](crate::deploy_queue::Line) about the
//!    owner's presses go through it too.
//! 4. A typed line says fixed words, a parsed address and the id of the deployment, and nothing
//!    else that GitHub gave.
//! 5. Nothing here reads a clock, a file or the network. The caller passes the time and saves the
//!    lines when they changed.

mod event;
mod file;
mod ready;
mod send;
#[cfg(test)]
mod tests;
mod update;
mod view;

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub(crate) use self::event::Event;
pub use self::event::ReadingKind;
pub use self::file::FileError;
pub use self::ready::{is_ready, pulls_to_read};
pub use self::send::{SentAgain, send_again};
pub use self::view::Deployments;
use crate::deploy_queue::{DeployQueue, Entry};
use crate::hub_message::HubMessage;
use crate::time;

/// What the board keeps to type the hub what was read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeployLines {
    /// The sessions that say they take these lines.
    declared: BTreeSet<String>,
    /// Since when each pull request that is ready to merge has been so, by its address.
    ready: BTreeMap<String, ReadySince>,
    records: Vec<Record>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct ReadySince(#[serde(with = "time::millis")] Timestamp);

/// An event of one round of an entry, and the line that tells of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    entry: String,
    /// When the entry was requested, which tells one round from the next.
    #[serde(with = "time::millis")]
    requested: Timestamp,
    /// The hub it counts as typed for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hub: Option<String>,
    line: HubMessage<Event>,
}

impl Record {
    fn is_of(&self, entry: &Entry) -> bool {
        self.entry == entry.id
            && self.requested.as_millisecond() == entry.requested_at.as_millisecond()
    }
}

/// The time as the file holds it, so that what is read back equals what was written.
fn to_millis(time: Timestamp) -> Timestamp {
    Timestamp::from_millisecond(time.as_millisecond()).unwrap_or(time)
}

impl DeployLines {
    /// Notes whether a session that says it is the hub takes these lines, and returns whether that
    /// changed anything.
    pub fn declare(&mut self, sid: &str, takes_lines: bool) -> bool {
        if takes_lines {
            self.declared.insert(sid.to_owned())
        } else {
            self.declared.remove(sid)
        }
    }

    /// The hub goes on under a new session id. To be called before
    /// [`update`](Self::update) sees the queue with the new id.
    pub fn move_session(&mut self, from: &str, to: &str) -> bool {
        let mut changed = self.declared.remove(from);
        if changed {
            self.declared.insert(to.to_owned());
        }
        for record in &mut self.records {
            if record.hub.as_deref() == Some(from) {
                record.hub = Some(to.to_owned());
                changed = true;
            }
        }
        changed
    }

    /// Notes what a successful read said of a pull request: whether it [is ready](is_ready) to
    /// merge. A read that failed says nothing and is not to be noted.
    pub fn note_ready(&mut self, url: &str, is_ready: bool, now: Timestamp) -> bool {
        if !is_ready {
            return self.ready.remove(url).is_some();
        }
        if self.ready.contains_key(url) {
            return false;
        }
        self.ready
            .insert(url.to_owned(), ReadySince(to_millis(now)));
        true
    }

    /// The accepted hub, if it is one that takes these lines.
    fn lines_hub<'a>(&self, queue: &'a DeployQueue) -> Option<&'a str> {
        queue
            .hub()
            .filter(|hub| hub.declared && self.declared.contains(&hub.sid))
            .map(|hub| hub.sid.as_str())
    }

    fn ready_since(&self, entry: &Entry) -> Option<Timestamp> {
        self.ready.get(&entry.url).map(|since| since.0)
    }

    fn records_of<'a>(&'a self, entry: &'a Entry) -> impl Iterator<Item = &'a Record> {
        self.records.iter().filter(|record| record.is_of(entry))
    }
}
