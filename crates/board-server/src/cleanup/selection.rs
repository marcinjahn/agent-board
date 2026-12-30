//! The rule that decides what goes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, SystemTime};

use board_core::id::is_valid_id;
use board_core::pause;
use board_core::state_directory::{
    BOARDS, IMAGES, LAYOUTS, LIFELINES, RECENT_DIRECTORIES, SESSIONS, UNFINISHED_EXTENSION,
    WATCHER_STALE_AFTER, WATCHERS,
};
use board_core::store::Store;
use board_session_host::socket_dir::SessionName;
use serde::{Deserialize, Serialize};

use super::containment::{Contents, Directories, Found, Place, Type, UnreadableDirectory};
use super::entry::{Entry, Kind, Target};

/// Nothing that changed this recently ever goes: it may be being written right now.
const GRACE: Duration = Duration::from_mins(1);

/// What the entries of a directory look like, and which key each is kept under.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// A regular file, `<key><suffix>`.
    File { suffix: &'static str },
    /// A directory, `<key>`.
    Directory,
}

impl Shape {
    fn key(self, name: &str) -> Option<&str> {
        match self {
            Self::File { suffix } => name.strip_suffix(suffix),
            Self::Directory => Some(name),
        }
    }

    fn name(self, key: &str) -> String {
        match self {
            Self::File { suffix } => format!("{key}{suffix}"),
            Self::Directory => key.to_owned(),
        }
    }

    fn fits(self, found: &Found) -> bool {
        found.is(match self {
            Self::File { .. } => Type::File,
            Self::Directory => Type::Directory,
        })
    }
}

/// What something of a session is kept under.
#[derive(Debug, Clone, Copy)]
enum Key {
    SessionId,
    /// The name in the board's link, which is its session host's.
    LinkName,
}

impl Key {
    fn of(self, session: &Session) -> Option<&str> {
        match self {
            Self::SessionId => Some(&session.sid),
            Self::LinkName => session.link.as_ref().map(SessionName::as_str),
        }
    }

    fn is_valid(self, key: &str) -> bool {
        match self {
            Self::SessionId => is_valid_id(key),
            Self::LinkName => key.parse::<SessionName>().is_ok(),
        }
    }
}

/// Something the board keeps for each session in a directory of its own.
#[derive(Debug, Clone, Copy)]
struct Owned {
    /// What it is when it is left without a board.
    kind: Kind,
    directory: &'static str,
    shape: Shape,
    key: Key,
}

/// What goes with a dead session before its board does, in this order.
const OWNED: [Owned; 2] = [
    Owned {
        kind: Kind::REGISTRATION_RECORD,
        directory: SESSIONS,
        shape: Shape::File { suffix: ".json" },
        key: Key::SessionId,
    },
    Owned {
        kind: Kind::IMAGES,
        directory: IMAGES,
        shape: Shape::Directory,
        key: Key::LinkName,
    },
];

/// The lifeline, which goes last.
const LIFELINE: Owned = Owned {
    kind: Kind::LIFELINE,
    directory: LIFELINES,
    shape: Shape::File { suffix: "" },
    key: Key::SessionId,
};

const BOARD: Shape = Shape::File { suffix: ".json" };

/// Something the board keeps that belongs to no session.
struct Unowned {
    kind: Kind,
    directory: &'static str,
    shape: Shape,
    /// How long it is left alone whatever age is asked for.
    untouched_for: Duration,
}

const UNOWNED: [Unowned; 2] = [
    Unowned {
        kind: Kind::WATCHER,
        directory: WATCHERS,
        shape: Shape::Directory,
        untouched_for: WATCHER_STALE_AFTER,
    },
    Unowned {
        kind: Kind::LAYOUT,
        directory: LAYOUTS,
        shape: Shape::File { suffix: ".json" },
        untouched_for: Duration::ZERO,
    },
];

/// The subdirectories in which an interrupted write leaves its temporary file.
const WRITTEN_THROUGH_TEMPORARY_FILES: [&str; 3] = [BOARDS, SESSIONS, LAYOUTS];

/// How much is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    Everything,
    DeadSessionsOnly,
}

/// What is asked for.
#[derive(Debug, Clone, Copy)]
pub struct Criteria {
    /// How long ago something was last changed, at least, for it to go.
    pub older_than: Duration,
    pub now: SystemTime,
    pub extent: Extent,
}

impl Criteria {
    /// How long ago `modified` was; a time in the future is no time ago.
    fn age(&self, modified: SystemTime) -> Duration {
        self.now.duration_since(modified).unwrap_or_default()
    }

    fn is_settled(&self, modified: SystemTime) -> bool {
        self.age(modified) > GRACE
    }

    fn is_due(&self, modified: SystemTime) -> bool {
        self.is_settled(modified) && self.age(modified) >= self.older_than
    }
}

/// The session hosts that are there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionHosts {
    There(BTreeSet<SessionName>),
    /// There is no telling, for this reason.
    CannotTell(String),
}

/// What is in use while the selection is made.
#[derive(Debug, Clone)]
pub struct Present {
    /// The sessions whose lifeline is held.
    pub live: BTreeSet<String>,
    /// The sessions whose lifeline could not be probed, with the reason.
    pub unprobed: BTreeMap<String, String>,
    pub session_hosts: SessionHosts,
    /// The names of the starts the server remembers, whether or not their session hosts answer.
    pub starting: BTreeSet<SessionName>,
}

/// A board of which something could not be told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unclear {
    /// The session's id.
    pub name: String,
    pub reason: String,
}

/// What is kept under the names of session hosts and would go, if it could be told that nothing
/// uses those names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldBack {
    pub names: BTreeSet<String>,
    /// The boards that may link any session host, as their links cannot be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boards: Vec<Unclear>,
    /// Why it cannot be told which session hosts are there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_hosts: Option<String>,
    /// Why it cannot be told which boards there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boards_directory: Option<String>,
}

impl HeldBack {
    /// Whether anything stands in the way of telling which names are in use.
    fn has_cause(&self) -> bool {
        !self.boards.is_empty() || self.session_hosts.is_some() || self.boards_directory.is_some()
    }
}

/// What can go: the dead sessions, the one changed longest ago first, and then the leftovers by
/// kind and name.
#[derive(Debug, Clone)]
pub struct Selection {
    entries: Vec<Entry>,
    unclear: Vec<Unclear>,
    held_back: Option<HeldBack>,
    paused_kept: usize,
}

impl Selection {
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The boards that are old enough to go and stay because something could not be told.
    #[must_use]
    pub fn unclear(&self) -> &[Unclear] {
        &self.unclear
    }

    /// `None` when nothing stays for such a reason.
    #[must_use]
    pub const fn held_back(&self) -> Option<&HeldBack> {
        self.held_back.as_ref()
    }

    /// How many sessions stay only because they have a pause.
    #[must_use]
    pub const fn paused_kept(&self) -> usize {
        self.paused_kept
    }

    /// The size of all entries together.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.entries.iter().map(Entry::bytes).sum()
    }
}

/// Selects what can go, and changes nothing on disk.
///
/// # Errors
///
/// Returns [`UnreadableDirectory`] when the boards cannot be listed. Any other directory that
/// cannot be read is logged, and nothing that depends on it goes.
pub fn select(
    directories: &Directories,
    criteria: &Criteria,
    present: &Present,
) -> Result<Selection, UnreadableDirectory> {
    let boards = match directories.subdirectory(BOARDS) {
        Contents::Unreadable(error) => return Err(error),
        boards => boards,
    };
    let selector = Selector {
        criteria,
        present,
        owned: OWNED.map(|owned| (owned, look_into(directories, owned.directory))),
        lifelines: look_into(directories, LIFELINE.directory),
        has_runtime_directory: directories.runtime().is_some(),
    };

    let mut in_use = selector.in_use(&boards);
    let mut dead = Vec::new();
    let mut unclear = Vec::new();
    let mut paused_kept = 0;
    for (sid, board) in keyed(&boards, BOARD, Key::SessionId) {
        let (link, verdict) = selector.judge(&directories.store(), sid, board);
        match verdict {
            Verdict::Dead(session) => dead.push(session),
            Verdict::Stays => in_use.add_board(sid, link),
            Verdict::Paused => {
                paused_kept += 1;
                in_use.add_board(sid, link);
            }
            Verdict::Unclear(reason) => {
                let board_in_doubt = Unclear {
                    name: sid.to_owned(),
                    reason,
                };
                if matches!(link, LinkedName::Unknown) {
                    in_use.held_back.boards.push(board_in_doubt.clone());
                }
                in_use.add_board(sid, link);
                if criteria.is_due(board.modified()) {
                    unclear.push(board_in_doubt);
                }
            }
        }
    }
    dead.sort_by(|a, b| (a.board.modified(), &a.sid).cmp(&(b.board.modified(), &b.sid)));

    let mut taken = Taken::default();
    let mut entries: Vec<_> = dead
        .into_iter()
        .filter_map(|session| selector.session_entry(session, &mut in_use, &mut taken))
        .collect();
    if criteria.extent == Extent::Everything {
        entries.extend(selector.without_a_board(&mut in_use, &taken));
        entries.extend(unowned(directories, criteria));
        entries.extend(unfinished_writes(directories, criteria));
        entries.extend(host_files(directories, criteria, &mut in_use));
        entries.extend(opening_marks(directories, criteria));
    }
    Ok(Selection {
        entries,
        unclear,
        held_back: in_use.into_held_back(),
        paused_kept,
    })
}

fn look_into(directories: &Directories, name: &str) -> Contents {
    let contents = directories.subdirectory(name);
    if let Err(reason) = contents.entries() {
        tracing::warn!("nothing in the state directory's {name} is cleaned up: {reason}");
    }
    contents
}

/// The entries with a name of the shape and a valid key, whatever type they are.
fn keyed(contents: &Contents, shape: Shape, key: Key) -> impl Iterator<Item = (&str, &Found)> {
    contents
        .entries()
        .into_iter()
        .flatten()
        .filter_map(move |(name, found)| {
            let value = shape.key(name).filter(|value| key.is_valid(value))?;
            Some((value, found))
        })
}

/// A session as its board tells it.
struct Session {
    sid: String,
    archived: bool,
    link: Option<SessionName>,
    board: Found,
}

/// What the link of a board that stays names.
enum LinkedName {
    Nothing,
    Name(SessionName),
    /// The session would go, if it could be told that this session host is not there.
    InDoubt(SessionName),
    /// The board could not be read, or its link could not.
    Unknown,
}

enum Verdict {
    Dead(Session),
    Stays,
    /// Dead and old enough to go, but the user may still resume it.
    Paused,
    Unclear(String),
}

/// The keys under which nothing goes.
#[derive(Default)]
struct InUse {
    keys: BTreeSet<String>,
    any_session: bool,
    /// The names that only [`LinkedName::InDoubt`] links.
    names_in_doubt: BTreeSet<String>,
    /// Any name may be in use while this has a cause.
    held_back: HeldBack,
}

impl InUse {
    /// Whether what is kept under `value` can go. To be asked only of what goes otherwise, as a
    /// name that stays merely because its use cannot be told is noted as held back.
    fn lets_go(&mut self, key: Key, value: &str) -> bool {
        if self.keys.contains(value) {
            return false;
        }
        match key {
            Key::SessionId => !self.any_session && !self.names_in_doubt.contains(value),
            Key::LinkName if self.held_back.has_cause() => {
                self.held_back.names.insert(value.to_owned());
                false
            }
            Key::LinkName => true,
        }
    }

    fn into_held_back(self) -> Option<HeldBack> {
        Some(self.held_back).filter(|held_back| !held_back.names.is_empty())
    }

    fn add_board(&mut self, sid: &str, link: LinkedName) {
        self.keys.insert(sid.to_owned());
        match link {
            LinkedName::Nothing | LinkedName::Unknown => {}
            LinkedName::Name(name) => {
                self.keys.insert(name.into());
            }
            LinkedName::InDoubt(name) => {
                self.names_in_doubt.insert(name.into());
            }
        }
    }
}

/// What already goes with a dead session, by directory and key.
#[derive(Default)]
struct Taken(BTreeSet<(&'static str, String)>);

struct Selector<'a> {
    criteria: &'a Criteria,
    present: &'a Present,
    owned: [(Owned, Contents); OWNED.len()],
    lifelines: Contents,
    has_runtime_directory: bool,
}

impl Selector<'_> {
    /// What is in use whatever the boards say.
    fn in_use(&self, boards: &Contents) -> InUse {
        let present = self.present;
        let mut in_use = InUse::default();
        in_use
            .keys
            .extend(present.live.iter().chain(present.unprobed.keys()).cloned());
        in_use
            .keys
            .extend(present.starting.iter().map(ToString::to_string));
        match &present.session_hosts {
            SessionHosts::There(names) => {
                in_use.keys.extend(names.iter().map(ToString::to_string));
                if !self.has_runtime_directory {
                    in_use.held_back.session_hosts =
                        Some("there is no runtime directory".to_owned());
                }
            }
            SessionHosts::CannotTell(reason) => {
                in_use.held_back.session_hosts = Some(reason.clone());
            }
        }
        if let Err(reason) = boards.entries() {
            tracing::warn!("nothing of any session is cleaned up without the boards: {reason}");
            in_use.any_session = true;
            in_use.held_back.boards_directory = Some(reason);
        }
        in_use.any_session |= self.lifelines.entries().is_err();
        in_use
    }

    fn judge(&self, store: &Store, sid: &str, board: &Found) -> (LinkedName, Verdict) {
        if !board.is(Type::File) {
            let reason = "its board is no regular file".to_owned();
            return (LinkedName::Unknown, Verdict::Unclear(reason));
        }
        let content = match store.load(sid) {
            Ok(content) => content,
            Err(error) => return (LinkedName::Unknown, Verdict::Unclear(error.to_string())),
        };
        let link = match content.link().map(|link| link.name.parse::<SessionName>()) {
            Some(Ok(name)) => Some(name),
            // No session host can have such a name, so nothing is kept under it.
            Some(Err(error)) => {
                let reason = format!("its link cannot be read: {error}");
                return (LinkedName::Nothing, Verdict::Unclear(reason));
            }
            None if content.get("link").is_some() => {
                let reason = "its link cannot be read".to_owned();
                return (LinkedName::Unknown, Verdict::Unclear(reason));
            }
            None => None,
        };
        let session = Session {
            sid: sid.to_owned(),
            archived: content.session().is_archived(),
            link: link.clone(),
            board: board.clone(),
        };
        let verdict = match self.is_dead_and_due(&session) {
            Ok(true) if pause::exists(&content) => Verdict::Paused,
            Ok(true) => Verdict::Dead(session),
            Ok(false) => Verdict::Stays,
            Err(reason) => Verdict::Unclear(reason),
        };
        let link = match (link, &verdict, &self.present.session_hosts) {
            (None, ..) => LinkedName::Nothing,
            (Some(name), Verdict::Unclear(_), SessionHosts::CannotTell(_)) => {
                LinkedName::InDoubt(name)
            }
            (Some(name), ..) => LinkedName::Name(name),
        };
        (link, verdict)
    }

    /// Whether the session goes, or why there is no telling.
    fn is_dead_and_due(&self, session: &Session) -> Result<bool, String> {
        let present = self.present;
        if present.live.contains(&session.sid) || !self.criteria.is_due(session.board.modified()) {
            return Ok(false);
        }
        if let Some(name) = &session.link {
            if present.starting.contains(name) {
                return Ok(false);
            }
            match &present.session_hosts {
                SessionHosts::There(names) if names.contains(name) => return Ok(false),
                SessionHosts::There(_) if self.has_runtime_directory => {}
                SessionHosts::There(_) => {
                    return Err(format!(
                        "whether the session host {name} is there cannot be told without a runtime directory"
                    ));
                }
                SessionHosts::CannotTell(reason) => {
                    return Err(format!(
                        "whether the session host {name} is there cannot be told: {reason}"
                    ));
                }
            }
        }
        if let Some(reason) = present.unprobed.get(&session.sid) {
            return Err(format!("its lifeline cannot be probed: {reason}"));
        }
        for (owned, contents) in self.everything_owned() {
            let part = part(owned, contents, session)?;
            if part.is_some_and(|part| !self.criteria.is_settled(part.modified())) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn everything_owned(&self) -> impl Iterator<Item = (Owned, &Contents)> {
        self.owned
            .iter()
            .map(|(owned, contents)| (*owned, contents))
            .chain([(LIFELINE, &self.lifelines)])
    }

    /// The entry of a dead session. What is kept under its link's name stays while something else
    /// uses that name, and goes with the first of several dead sessions that name it.
    fn session_entry(
        &self,
        session: Session,
        in_use: &mut InUse,
        taken: &mut Taken,
    ) -> Option<Entry> {
        let mut take = |owned: Owned, contents: &Contents| {
            let key = owned.key.of(&session)?;
            // The link's name is content of a file, so it names no place unless something is there.
            if matches!(owned.key, Key::LinkName)
                && (part(owned, contents, &session).ok().flatten().is_none()
                    || !in_use.lets_go(owned.key, key))
            {
                return None;
            }
            taken
                .0
                .insert((owned.directory, key.to_owned()))
                .then(|| contents.place(&owned.shape.name(key)))
                .flatten()
        };
        let owned = self
            .owned
            .iter()
            .filter_map(|(owned, contents)| take(*owned, contents))
            .collect();
        let lifeline = take(LIFELINE, &self.lifelines)?;
        Some(Entry {
            kind: Kind::SESSION,
            last_changed: session.board.modified(),
            name: session.sid,
            archived: session.archived,
            target: Target::Session {
                link: session.link,
                owned,
                board: Place::of(session.board),
                lifeline,
            },
        })
    }

    /// What is kept for sessions that have no board.
    fn without_a_board(&self, in_use: &mut InUse, taken: &Taken) -> Vec<Entry> {
        let mut entries = Vec::new();
        for (owned, contents) in self.everything_owned() {
            for (key, found) in keyed(contents, owned.shape, owned.key) {
                if owned.shape.fits(found)
                    && self.criteria.is_due(found.modified())
                    && !taken.0.contains(&(owned.directory, key.to_owned()))
                    && in_use.lets_go(owned.key, key)
                {
                    entries.push(Entry::leftover(owned.kind, key, found.clone()));
                }
            }
        }
        entries
    }
}

/// What the session has in the directory of `owned`, or why there is no telling.
fn part<'a>(
    owned: Owned,
    contents: &'a Contents,
    session: &Session,
) -> Result<Option<&'a Found>, String> {
    let Some(key) = owned.key.of(session) else {
        return Ok(None);
    };
    let directory = owned.directory;
    let entries = contents
        .entries()
        .map_err(|reason| format!("the state directory's {directory} cannot be used: {reason}"))?;
    let name = owned.shape.name(key);
    match entries.get(&name) {
        Some(found) if !owned.shape.fits(found) => {
            Err(format!("{directory}/{name} is not what the board makes"))
        }
        found => Ok(found),
    }
}

fn unowned(directories: &Directories, criteria: &Criteria) -> Vec<Entry> {
    UNOWNED
        .iter()
        .flat_map(|unowned| {
            let contents = look_into(directories, unowned.directory);
            keyed(&contents, unowned.shape, Key::SessionId)
                .filter(|(_, found)| {
                    unowned.shape.fits(found)
                        && criteria.is_due(found.modified())
                        && criteria.age(found.modified()) >= unowned.untouched_for
                })
                .map(|(key, found)| Entry::leftover(unowned.kind, key, found.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn unfinished_writes(directories: &Directories, criteria: &Criteria) -> Vec<Entry> {
    let entry = |name: String, found: Found| {
        criteria
            .is_due(found.modified())
            .then(|| Entry::leftover(Kind::UNFINISHED_WRITE, name, found))
    };
    let mut entries = Vec::new();
    for directory in WRITTEN_THROUGH_TEMPORARY_FILES {
        let contents = directories.subdirectory(directory);
        for (name, found) in contents.entries().into_iter().flatten() {
            let is_temporary = Path::new(name)
                .extension()
                .is_some_and(|extension| extension == UNFINISHED_EXTENSION);
            if is_temporary && is_valid_id(name) && found.is(Type::File) {
                entries.extend(entry(format!("{directory}/{name}"), found.clone()));
            }
        }
    }
    let recent = Path::new(RECENT_DIRECTORIES).with_extension(UNFINISHED_EXTENSION);
    let recent = recent.to_string_lossy();
    if let Some(found) = directories.state_file(&recent) {
        entries.extend(entry(recent.into_owned(), found));
    }
    entries
}

fn host_files(directories: &Directories, criteria: &Criteria, in_use: &mut InUse) -> Vec<Entry> {
    directories
        .host_files()
        .into_iter()
        .filter_map(|(name, mut files)| {
            files.retain(|file| criteria.is_due(file.modified));
            let last_changed = files.iter().map(|file| file.modified).max()?;
            in_use.lets_go(Key::LinkName, name.as_str()).then(|| Entry {
                kind: Kind::SESSION_HOST,
                name: name.to_string(),
                archived: false,
                last_changed,
                target: Target::HostFiles { host: name, files },
            })
        })
        .collect()
}

fn opening_marks(directories: &Directories, criteria: &Criteria) -> Vec<Entry> {
    directories
        .opening_marks()
        .into_iter()
        .filter(|(_, found)| criteria.is_due(found.modified()))
        .map(|(word, found)| Entry::leftover(Kind::OPENING_MARK, word.to_string(), found))
        .collect()
}

#[cfg(test)]
mod tests;
