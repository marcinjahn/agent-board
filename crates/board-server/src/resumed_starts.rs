//! The ended sessions the server is starting again, how each resumed start went, and why a session
//! cannot be started again.
//!
//! This is not kept across restarts: after a restart of the server no session is resuming or has
//! failed, and the page shows the sessions as they are. A session whose resumed start was under way
//! then registers like one started by hand: it is typed no resume message, and one that registers
//! under another id gets a board of its own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use board_core::board::Link;
use board_core::config::StartSettings;
use board_core::paused_and_silenced::{RESUME_FAILED, RESUMING, ResumedStart};
use board_session_host::protocol::{SessionInfo, SessionLocation};
use board_session_host::socket_dir::SessionName;
use serde_json::{Value, json};

use crate::error::Error;
use crate::start::command::is_home;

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

/// The locations in which the conversation of a session that ran in `ran_in`, in `directory`, can
/// be opened: where it ran, and for one of the host also a cage, where the conversation lies at the
/// same path. That is not so for the home itself.
pub(crate) fn offered_locations(
    ran_in: SessionLocation,
    directory: &Path,
    settings: &StartSettings,
) -> &'static [SessionLocation] {
    match ran_in {
        SessionLocation::Host if is_home(directory, settings) => &[SessionLocation::Host],
        SessionLocation::Host => &[SessionLocation::Host, SessionLocation::Cage],
        SessionLocation::Cage => &[SessionLocation::Cage],
    }
}

/// Whether Claude Code can have a conversation of this id. The board takes an id that begins with
/// a hyphen, which `claude` would read as an option.
pub(crate) fn can_be_a_conversation(sid: &str) -> bool {
    !sid.starts_with('-')
}

/// A number nobody can have or guess, for a word made of it.
pub(crate) fn random_number() -> Result<u128, getrandom::Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(u128::from_ne_bytes(bytes))
}

/// A word nobody can have or guess, which the launcher can be given as the value of an option.
pub(crate) fn random_word() -> Result<String, getrandom::Error> {
    // Not base64, which may begin with a hyphen and so look like an option to the launcher.
    random_number().map(|number| format!("{number:032x}"))
}

/// What a resumed start is known by. Its launcher is given it and its session host tells it, so
/// that a session started by hand is never taken for the one of the start.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ResumedStartId(String);

impl ResumedStartId {
    pub fn random() -> Result<Self, getrandom::Error> {
        random_word().map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether a session host that tells `told` was started by this start. Nothing else says so:
    /// names are used again, and a session started by hand may have the name of the launcher.
    pub fn is_told_by(&self, told: Option<&str>) -> bool {
        told == Some(self.as_str())
    }
}

/// A program the board knows of a session that is not live, which may run without a lifeline.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum KnownProgram {
    /// The one of the session's link.
    Linked { name: SessionName, program_pid: u32 },
    /// The one of a resumed start that failed, whose launcher may run all the same.
    Launched {
        name: SessionName,
        resumed_start: ResumedStartId,
    },
}

impl KnownProgram {
    /// `None` for a link with a name that no session host can have.
    fn of_link(link: &Link) -> Option<Self> {
        Some(Self::Linked {
            name: link.name.parse().ok()?,
            program_pid: link.program_pid,
        })
    }

    /// The name of its session host.
    pub const fn name(&self) -> &SessionName {
        match self {
            Self::Linked { name, .. } | Self::Launched { name, .. } => name,
        }
    }

    /// Whether the session host that tells `info` runs this program, and not another one under
    /// the same name.
    pub fn is_told_by(&self, info: &SessionInfo) -> bool {
        match self {
            Self::Linked { program_pid, .. } => info.program_pid == *program_pid,
            Self::Launched { resumed_start, .. } => {
                resumed_start.is_told_by(info.resumed_start.as_deref())
            }
        }
    }
}

/// The launcher of a resumed start.
#[derive(Debug, Clone)]
struct Launcher {
    resumed_start: ResumedStartId,
    /// Its name, once that is claimed.
    name: Option<SessionName>,
}

#[derive(Debug)]
enum Entry {
    UnderWay {
        attempt: u64,
        launcher: Launcher,
    },
    /// The session has registered and is not live yet.
    Registered {
        attempt: u64,
        name: Option<SessionName>,
    },
    /// The launcher may run all the same, and its session register late.
    Failed {
        launcher: Launcher,
        reason: String,
        /// Whether the session was seen live since. The failure is over then, though it is kept
        /// until the session has ended.
        was_live: bool,
    },
}

impl Entry {
    const fn launcher(&self) -> Option<&Launcher> {
        match self {
            Self::UnderWay { launcher, .. } | Self::Failed { launcher, .. } => Some(launcher),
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

    /// Enters the start `resumed_start` of the session as under way, which also clears an earlier
    /// failure. `None` when one is under way already.
    pub fn begin(self: &Arc<Self>, sid: &str, resumed_start: ResumedStartId) -> Option<Attempt> {
        let mut entries = self.entries();
        if entries.is_under_way(sid) {
            return None;
        }
        let number = entries.next_attempt();
        entries.by_sid.insert(
            sid.to_owned(),
            Entry::UnderWay {
                attempt: number,
                launcher: Launcher {
                    resumed_start,
                    name: None,
                },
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

    /// The session whose resumed start has the id `told` by a session host, also when the start
    /// failed before its session registered.
    pub fn session_of(&self, told: Option<&str>) -> Option<String> {
        self.entries()
            .by_sid
            .iter()
            .find(|(_, entry)| {
                entry
                    .launcher()
                    .is_some_and(|launcher| launcher.resumed_start.is_told_by(told))
            })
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

    /// The programs the board knows of a session with the link `link` that is not live and has no
    /// resumed start under way: any of them that still runs may have its conversation open.
    pub fn known_programs(&self, sid: &str, link: Option<&Link>) -> Vec<KnownProgram> {
        let launched = match self.entries().by_sid.get(sid) {
            Some(Entry::Failed { launcher, .. }) => {
                launcher.name.clone().map(|name| KnownProgram::Launched {
                    name,
                    resumed_start: launcher.resumed_start.clone(),
                })
            }
            _ => None,
        };
        link.and_then(KnownProgram::of_link)
            .into_iter()
            .chain(launched)
            .collect()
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
            name: launcher.name.clone(),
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
            Entry::UnderWay { launcher, .. } => (ResumedStart::UnderWay, launcher.name.clone()),
            Entry::Registered { .. } if live => {
                entries.by_sid.remove(sid);
                return None;
            }
            Entry::Registered { name, .. } => (ResumedStart::UnderWay, name.clone()),
            Entry::Failed { was_live, .. } if live => {
                *was_live = true;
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
                launcher.name.clone(),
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
/// dropped: by then the session is live, or its program has ended or went on as another session.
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

/// One resumed start that is under way. It is failed when it is dropped, unless its session has
/// registered or it was failed with a reason: whatever ends its task ends its state.
#[derive(Debug)]
pub(crate) struct Attempt {
    starts: Arc<ResumedStarts>,
    sid: String,
    number: u64,
}

impl Attempt {
    /// What notes the launcher's name of this start.
    pub fn naming(&self) -> impl FnOnce(&SessionName) + Send + 'static {
        let (starts, sid, number) = (Arc::clone(&self.starts), self.sid.clone(), self.number);
        move |claimed| {
            if let Some(Entry::UnderWay { attempt, launcher }) =
                starts.entries().by_sid.get_mut(&sid)
                && *attempt == number
            {
                launcher.name = Some(claimed.clone());
            }
        }
    }

    /// Whether this start is still the one under way and has not registered.
    pub fn is_under_way(&self) -> bool {
        matches!(
            self.starts.entries().by_sid.get(&self.sid),
            Some(Entry::UnderWay { attempt, .. }) if *attempt == self.number
        )
    }

    pub fn fail(self, reason: String) {
        self.end(reason);
    }

    fn end(&self, reason: String) {
        let mut entries = self.starts.entries();
        if let Some(entry) = entries.by_sid.get_mut(&self.sid)
            && let Entry::UnderWay { attempt, launcher } = entry
            && *attempt == self.number
        {
            *entry = Entry::Failed {
                launcher: launcher.clone(),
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
        match starts.shown(SID, false)?.start {
            ResumedStart::Failed { reason } => Some(reason),
            ResumedStart::UnderWay => panic!("the start is under way"),
        }
    }

    fn id() -> ResumedStartId {
        ResumedStartId::random().unwrap()
    }

    #[test]
    fn a_later_launcher_of_the_same_name_is_not_taken_for_the_one_of_a_failed_start() {
        let starts = Arc::new(ResumedStarts::default());
        let name: SessionName = "app".parse().unwrap();
        let (first, second) = (id(), id());
        let failed = |resumed_start: &ResumedStartId| {
            let attempt = starts.begin(SID, resumed_start.clone()).unwrap();
            attempt.naming()(&name);
            attempt.fail("slow".to_owned());
        };

        failed(&first);
        assert_eq!(starts.session_of(None), None);
        assert_eq!(starts.session_of(Some(second.as_str())), None);
        assert_eq!(
            starts.session_of(Some(first.as_str())).as_deref(),
            Some(SID)
        );

        failed(&second);
        assert_eq!(starts.session_of(Some(first.as_str())), None);
        assert_eq!(
            starts.session_of(Some(second.as_str())).as_deref(),
            Some(SID)
        );
    }

    #[test]
    fn a_start_whose_task_panics_has_failed() {
        let starts = Arc::new(ResumedStarts::default());
        let attempt = starts.begin(SID, id()).unwrap();

        let task = std::thread::spawn(move || {
            let _attempt = attempt;
            panic!("the start panics");
        });

        assert!(task.join().is_err());
        assert_eq!(shown_reason(&starts).as_deref(), Some(NOT_FINISHED));
        assert!(starts.begin(SID, id()).is_some(), "it can be tried again");
    }

    #[test]
    fn a_failure_is_over_once_the_session_was_live() {
        let starts = Arc::new(ResumedStarts::default());
        starts.begin(SID, id()).unwrap().fail("no".to_owned());
        assert_eq!(shown_reason(&starts).as_deref(), Some("no"));

        assert_eq!(starts.shown(SID, true), None);
        assert_eq!(starts.shown(SID, false), None);
        assert_eq!(starts.forget_failure(SID), None);
    }
}
