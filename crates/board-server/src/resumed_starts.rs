//! The ended sessions the server is starting again, how each resumed start went, and why a session
//! cannot be started again.
//!
//! This is not kept across restarts: after a restart of the server no session is resuming or has
//! failed, and the page shows the sessions as they are.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use board_core::paused_and_silenced::ResumedStart;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::SessionName;
use serde_json::{Value, json};

use crate::error::Error;

/// The members of a session's answer that tell of its resumed start.
pub(crate) const RESUMING: &str = "resuming";
pub(crate) const RESUME_FAILED: &str = "resumeFailed";

/// Why a start failed that was given up without a reason of its own.
const NOT_FINISHED: &str = "the board server did not finish the start";

/// Why a session cannot be started again, in the order it is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotResumable {
    Running,
    Resuming,
    NoRecord,
    OtherLocation,
    DirectoryGone,
    NoConversation,
}

impl NotResumable {
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Resuming => "resuming",
            Self::NoRecord => "no_record",
            Self::OtherLocation => "other_location",
            Self::DirectoryGone => "directory_gone",
            Self::NoConversation => "no_conversation",
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::Running => "this session is running",
            Self::Resuming => "this session is being resumed already",
            Self::NoRecord => "the board has no record of where it ran",
            Self::OtherLocation => "its conversation can be opened only where it ran",
            Self::DirectoryGone => "its directory is no longer there",
            Self::NoConversation => "its conversation is no longer on this PC",
        }
    }
}

impl From<NotResumable> for Error {
    fn from(why: NotResumable) -> Self {
        Self::Refused {
            kind: why.kind(),
            message: why.message(),
        }
    }
}

/// The locations in which the conversation of a session that ran in `ran_in` can be opened.
pub(crate) const fn offered_locations(ran_in: SessionLocation) -> [SessionLocation; 1] {
    [ran_in]
}

/// Whether Claude Code can have a conversation of this id. The board takes an id that begins with
/// a hyphen, which `claude` would read as an option.
pub(crate) fn can_be_a_conversation(sid: &str) -> bool {
    !sid.starts_with('-')
}

#[derive(Debug)]
enum Entry {
    UnderWay {
        attempt: u64,
        /// The launcher's name, once it is claimed.
        name: Option<SessionName>,
    },
    Failed {
        name: Option<SessionName>,
        reason: String,
        /// Whether the session was seen live since. The failure is over then, though it is kept
        /// until the session has ended.
        was_live: bool,
    },
}

/// A resumed start that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    /// The launcher's name, if it was claimed before the start failed.
    pub name: Option<SessionName>,
}

#[derive(Debug, Default)]
struct Entries {
    by_sid: HashMap<String, Entry>,
    last_attempt: u64,
}

/// The resumed start of every session that has one, behind a lock of its own. It is never held
/// across an await and never takes the board-write lock, so that lock may be held while taking it.
#[derive(Debug, Default)]
pub(crate) struct ResumedStarts(Mutex<Entries>);

impl ResumedStarts {
    fn entries(&self) -> MutexGuard<'_, Entries> {
        // Every change to the map leaves it whole, so a request that panicked leaves nothing
        // half-done behind.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Enters a start of the session as under way, which also clears an earlier failure. `None`
    /// when one is under way already.
    pub fn begin(self: &Arc<Self>, sid: &str) -> Option<Attempt> {
        let mut entries = self.entries();
        if matches!(entries.by_sid.get(sid), Some(Entry::UnderWay { .. })) {
            return None;
        }
        entries.last_attempt += 1;
        let number = entries.last_attempt;
        entries.by_sid.insert(
            sid.to_owned(),
            Entry::UnderWay {
                attempt: number,
                name: None,
            },
        );
        Some(Attempt {
            starts: Arc::clone(self),
            sid: sid.to_owned(),
            number,
        })
    }

    pub fn is_under_way(&self, sid: &str) -> bool {
        matches!(
            self.entries().by_sid.get(sid),
            Some(Entry::UnderWay { .. })
        )
    }

    /// Forgets that the last start of the session failed, and returns what was known of it.
    pub fn forget_failure(&self, sid: &str) -> Option<Failure> {
        let mut entries = self.entries();
        let Some(Entry::Failed { name, .. }) = entries.by_sid.get(sid) else {
            return None;
        };
        let failure = Failure { name: name.clone() };
        entries.by_sid.remove(sid);
        Some(failure)
    }

    /// The member a session shows of its resumed start, if it shows any. `live` is whether the
    /// session runs: then it shows none.
    pub fn shown(&self, sid: &str, live: bool) -> Option<(&'static str, Value)> {
        let mut entries = self.entries();
        match entries.by_sid.get_mut(sid)? {
            Entry::UnderWay { .. } if live => None,
            Entry::UnderWay { name, .. } => Some((
                RESUMING,
                json!({
                    "name": name.as_ref().map(SessionName::as_str),
                    "words": ResumedStart::UnderWay.words(),
                }),
            )),
            Entry::Failed { was_live, .. } if live => {
                *was_live = true;
                None
            }
            Entry::Failed { was_live: true, .. } => {
                entries.by_sid.remove(sid);
                None
            }
            Entry::Failed { reason, .. } => Some((
                RESUME_FAILED,
                json!({
                    "reason": reason,
                    "words": ResumedStart::Failed { reason }.words(),
                }),
            )),
        }
    }
}

/// One resumed start that is under way. It is failed when it is dropped, unless it is
/// [over](Self::over) or was failed with a reason: whatever ends its task ends its state.
#[derive(Debug)]
pub(crate) struct Attempt {
    starts: Arc<ResumedStarts>,
    sid: String,
    number: u64,
}

impl Attempt {
    pub fn sid(&self) -> &str {
        &self.sid
    }

    /// What notes the launcher's name of this start.
    pub fn naming(&self) -> impl FnOnce(&SessionName) + Send + 'static {
        let (starts, sid, number) = (Arc::clone(&self.starts), self.sid.clone(), self.number);
        move |claimed| {
            if let Some(Entry::UnderWay { attempt, name }) =
                starts.entries().by_sid.get_mut(&sid)
                && *attempt == number
            {
                *name = Some(claimed.clone());
            }
        }
    }

    /// Whether this start is still the one under way.
    pub fn is_under_way(&self) -> bool {
        self.is_in(&self.starts.entries())
    }

    /// Notes that the session registered.
    pub fn over(self) {
        let mut entries = self.starts.entries();
        if self.is_in(&entries) {
            entries.by_sid.remove(&self.sid);
        }
    }

    pub fn fail(self, reason: String) {
        self.end(reason);
    }

    fn is_in(&self, entries: &Entries) -> bool {
        matches!(
            entries.by_sid.get(&self.sid),
            Some(Entry::UnderWay { attempt, .. }) if *attempt == self.number
        )
    }

    fn end(&self, reason: String) {
        let mut entries = self.starts.entries();
        if let Some(entry) = entries.by_sid.get_mut(&self.sid)
            && let Entry::UnderWay { attempt, name } = entry
            && *attempt == self.number
        {
            *entry = Entry::Failed {
                name: name.take(),
                reason,
                was_live: false,
            };
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.end(NOT_FINISHED.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "sid";

    fn shown_reason(starts: &ResumedStarts) -> Option<String> {
        let (member, value) = starts.shown(SID, false)?;
        assert_eq!(member, RESUME_FAILED);
        value["reason"].as_str().map(str::to_owned)
    }

    #[test]
    fn a_start_whose_task_panics_has_failed() {
        let starts = Arc::new(ResumedStarts::default());
        let attempt = starts.begin(SID).unwrap();

        let task = std::thread::spawn(move || {
            let _attempt = attempt;
            panic!("the start panics");
        });

        assert!(task.join().is_err());
        assert_eq!(shown_reason(&starts).as_deref(), Some(NOT_FINISHED));
        assert!(starts.begin(SID).is_some(), "it can be tried again");
    }

    #[test]
    fn a_failure_is_over_once_the_session_was_live() {
        let starts = Arc::new(ResumedStarts::default());
        starts.begin(SID).unwrap().fail("no".to_owned());
        assert_eq!(shown_reason(&starts).as_deref(), Some("no"));

        assert_eq!(starts.shown(SID, true), None);
        assert_eq!(starts.shown(SID, false), None);
        assert_eq!(starts.forget_failure(SID), None);
    }
}
