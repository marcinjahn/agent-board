//! The ended sessions the server is starting again, how each resumed start went, and why a session
//! cannot be started again.
//!
//! This is not kept across restarts: after a restart of the server no session is resuming or has
//! failed, and the page shows the sessions as they are. A session whose resumed start was under way
//! then registers like one started by hand: it is typed no resume message, and one that registers
//! under another id gets a board of its own.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use board_core::board::Link;
use board_core::paused_and_silenced::{RESUME_FAILED, RESUMING, ResumedStart};
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::SessionName;
use serde_json::{Value, json};

use crate::error::Error;
use crate::starting::HostIdentity;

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

/// The launcher of a resumed start.
#[derive(Debug, Clone)]
struct Launcher {
    name: SessionName,
    /// The program its session host runs, once that is known.
    program_pid: Option<u32>,
    /// Whether its program may still register. Names are used again, so without this the session of
    /// a later launcher could be taken for that of this one.
    may_register: bool,
}

impl Launcher {
    fn runs(&self, link: &Link) -> bool {
        self.may_register
            && self.name.as_str() == link.name
            && self.program_pid.is_none_or(|pid| pid == link.program_pid)
    }
}

#[derive(Debug)]
enum Entry {
    UnderWay {
        attempt: u64,
        /// The launcher, once its name is claimed.
        launcher: Option<Launcher>,
    },
    /// The session has registered and is not live yet.
    Registered { attempt: u64, name: SessionName },
    Failed {
        launcher: Option<Launcher>,
        reason: String,
        /// Whether the session was seen live since. The failure is over then, though it is kept
        /// until the session has ended.
        was_live: bool,
    },
}

impl Entry {
    const fn launcher(&self) -> Option<&Launcher> {
        match self {
            Self::UnderWay { launcher, .. } | Self::Failed { launcher, .. } => launcher.as_ref(),
            Self::Registered { .. } => None,
        }
    }

    const fn launcher_mut(&mut self) -> Option<&mut Launcher> {
        match self {
            Self::UnderWay { launcher, .. } | Self::Failed { launcher, .. } => launcher.as_mut(),
            Self::Registered { .. } => None,
        }
    }
}

/// What a session that is not live shows of its resumed start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub start: ResumedStart,
    /// The launcher's name, once it is claimed.
    name: Option<SessionName>,
}

impl Shown {
    /// The member of the session's answer that tells of it.
    pub fn member(&self) -> (&'static str, Value) {
        let words = self.start.words();
        match &self.start {
            ResumedStart::UnderWay => (
                RESUMING,
                json!({"name": self.name.as_ref().map(SessionName::as_str), "words": words}),
            ),
            ResumedStart::Failed { reason } => {
                (RESUME_FAILED, json!({"reason": reason, "words": words}))
            }
        }
    }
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
        if entries.is_under_way(sid) {
            return None;
        }
        let number = entries.next_attempt();
        entries.by_sid.insert(
            sid.to_owned(),
            Entry::UnderWay {
                attempt: number,
                launcher: None,
            },
        );
        Some(Attempt {
            starts: Arc::clone(self),
            sid: sid.to_owned(),
            number,
        })
    }

    /// Whether the session is being started again, up to the moment it is live.
    pub fn is_under_way(&self, sid: &str) -> bool {
        self.entries().is_under_way(sid)
    }

    /// Notes that a start claimed the launcher's name `name`: an earlier launcher of this name is
    /// gone, and its program can no longer register.
    pub fn name_claimed(&self, name: &SessionName) {
        for entry in self.entries().by_sid.values_mut() {
            if let Some(launcher) = entry.launcher_mut()
                && launcher.name == *name
            {
                launcher.may_register = false;
            }
        }
    }

    /// The session whose resumed start runs the program of `link`, also when the start was given up
    /// before its program registered.
    pub fn session_of(&self, link: &Link) -> Option<String> {
        self.entries()
            .by_sid
            .iter()
            .find(|(_, entry)| entry.launcher().is_some_and(|launcher| launcher.runs(link)))
            .map(|(sid, _)| sid.clone())
    }

    /// Notes that the resumed start of the session `from` has registered, as the session `sid`,
    /// which has the start from then on.
    pub fn registered(self: &Arc<Self>, from: &str, sid: &str) -> Option<RegisteredStart> {
        let mut entries = self.entries();
        let name = entries.by_sid.get(from)?.launcher()?.name.clone();
        entries.by_sid.remove(from);
        let number = entries.next_attempt();
        entries.by_sid.insert(
            sid.to_owned(),
            Entry::Registered {
                attempt: number,
                name,
            },
        );
        Some(RegisteredStart {
            starts: Arc::clone(self),
            sid: sid.to_owned(),
            number,
        })
    }

    /// Whether the session has registered through its resumed start and was not seen live since.
    pub fn has_registered(&self, sid: &str) -> bool {
        matches!(
            self.entries().by_sid.get(sid),
            Some(Entry::Registered { .. })
        )
    }

    /// Forgets the resumed start of the session, however it stands.
    pub fn forget(&self, sid: &str) {
        self.entries().by_sid.remove(sid);
    }

    /// Forgets that the last start of the session failed, and returns what was known of it.
    pub fn forget_failure(&self, sid: &str) -> Option<Failure> {
        let mut entries = self.entries();
        let Some(Entry::Failed { launcher, .. }) = entries.by_sid.get(sid) else {
            return None;
        };
        let failure = Failure {
            name: launcher.as_ref().map(|launcher| launcher.name.clone()),
        };
        entries.by_sid.remove(sid);
        Some(failure)
    }

    /// What a session shows of its resumed start, if it shows anything. `live` is whether the
    /// session runs: then it shows nothing.
    pub fn shown(&self, sid: &str, live: bool) -> Option<Shown> {
        let mut entries = self.entries();
        let (start, name) = match entries.by_sid.get_mut(sid)? {
            Entry::UnderWay { .. } if live => return None,
            Entry::UnderWay { launcher, .. } => (
                ResumedStart::UnderWay,
                launcher.as_ref().map(|launcher| launcher.name.clone()),
            ),
            Entry::Registered { .. } if live => {
                entries.by_sid.remove(sid);
                return None;
            }
            Entry::Registered { name, .. } => (ResumedStart::UnderWay, Some(name.clone())),
            Entry::Failed {
                launcher, was_live, ..
            } if live => {
                *was_live = true;
                // The session runs in another terminal, so a name alone no longer tells whose
                // registration comes.
                if let Some(launcher) = launcher
                    && launcher.program_pid.is_none()
                {
                    launcher.may_register = false;
                }
                return None;
            }
            Entry::Failed { was_live: true, .. } => {
                entries.by_sid.remove(sid);
                return None;
            }
            Entry::Failed {
                launcher, reason, ..
            } => (
                ResumedStart::Failed {
                    reason: reason.clone(),
                },
                launcher.as_ref().map(|launcher| launcher.name.clone()),
            ),
        };
        Some(Shown { start, name })
    }
}

impl Entries {
    fn is_under_way(&self, sid: &str) -> bool {
        matches!(
            self.by_sid.get(sid),
            Some(Entry::UnderWay { .. } | Entry::Registered { .. })
        )
    }

    const fn next_attempt(&mut self) -> u64 {
        self.last_attempt += 1;
        self.last_attempt
    }
}

/// A resumed start whose session has registered and is not live yet. It is forgotten when this is
/// dropped: by then the session is live, or its program has ended.
#[derive(Debug)]
pub(crate) struct RegisteredStart {
    starts: Arc<ResumedStarts>,
    sid: String,
    number: u64,
}

impl RegisteredStart {
    /// The session, by the id it registered with.
    pub fn sid(&self) -> &str {
        &self.sid
    }
}

impl Drop for RegisteredStart {
    fn drop(&mut self) {
        let mut entries = self.starts.entries();
        if matches!(
            entries.by_sid.get(&self.sid),
            Some(Entry::Registered { attempt, .. }) if *attempt == self.number
        ) {
            entries.by_sid.remove(&self.sid);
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
            if let Some(Entry::UnderWay { attempt, launcher }) =
                starts.entries().by_sid.get_mut(&sid)
                && *attempt == number
            {
                *launcher = Some(Launcher {
                    name: claimed.clone(),
                    program_pid: None,
                    may_register: true,
                });
            }
        }
    }

    /// Notes the session host that came up, by which its session is told from one of a later
    /// launcher of the same name.
    pub fn identified(&self, identity: HostIdentity) {
        let mut entries = self.starts.entries();
        if self.is_in(&entries)
            && let Some(launcher) = entries
                .by_sid
                .get_mut(&self.sid)
                .and_then(Entry::launcher_mut)
        {
            launcher.program_pid = Some(identity.program_pid);
        }
    }

    /// Whether this start is still the one under way and has not registered.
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

    /// Fails the start, whose program is gone or never ran.
    pub fn fail(self, reason: String) {
        self.end(reason, false);
    }

    /// Fails the start though its program may still run, and register late.
    pub fn give_up(self, reason: String) {
        self.end(reason, true);
    }

    fn is_in(&self, entries: &Entries) -> bool {
        matches!(
            entries.by_sid.get(&self.sid),
            Some(Entry::UnderWay { attempt, .. }) if *attempt == self.number
        )
    }

    fn end(&self, reason: String, may_register: bool) {
        let mut entries = self.starts.entries();
        if let Some(entry) = entries.by_sid.get_mut(&self.sid)
            && let Entry::UnderWay { attempt, launcher } = entry
            && *attempt == self.number
        {
            let launcher = launcher.take().map(|launcher| Launcher {
                may_register: launcher.may_register && may_register,
                ..launcher
            });
            *entry = Entry::Failed {
                launcher,
                reason,
                was_live: false,
            };
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.end(NOT_FINISHED.to_owned(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "sid";

    fn shown_reason(starts: &ResumedStarts) -> Option<String> {
        match starts.shown(SID, false)?.start {
            ResumedStart::Failed { reason } => Some(reason),
            ResumedStart::UnderWay => panic!("the start is under way"),
        }
    }

    fn link(name: &str, program_pid: u32) -> Link {
        Link {
            name: name.to_owned(),
            program_pid,
            location: "host".to_owned(),
            cwd: "/work/app".to_owned(),
            takes_deliveries: true,
        }
    }

    #[test]
    fn a_later_launcher_of_the_same_name_is_not_taken_for_the_one_of_a_failed_start() {
        let starts = Arc::new(ResumedStarts::default());
        let name: SessionName = "app".parse().unwrap();
        let named = || {
            let attempt = starts.begin(SID).unwrap();
            attempt.naming()(&name);
            attempt
        };

        named().give_up("slow".to_owned());
        assert_eq!(starts.session_of(&link("app", 7)).as_deref(), Some(SID));
        assert_eq!(starts.session_of(&link("other", 7)), None);
        starts.name_claimed(&name);
        assert_eq!(starts.session_of(&link("app", 7)), None);

        named().fail("it ended".to_owned());
        assert_eq!(starts.session_of(&link("app", 7)), None);

        let attempt = named();
        attempt.identified(HostIdentity {
            session_host_pid: 6,
            program_pid: 7,
        });
        attempt.give_up("slow".to_owned());
        assert_eq!(starts.session_of(&link("app", 8)), None);
        assert_eq!(starts.session_of(&link("app", 7)).as_deref(), Some(SID));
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
