//! What can go, one entry for each thing the user is told about.

use std::fmt;
use std::time::SystemTime;

use board_session_host::socket_dir::{HostFile, SessionName};

use super::containment::{Found, Place};

/// What an entry is, by the name its id starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Kind(&'static str);

impl Kind {
    /// A dead session with everything the board keeps for it.
    pub const SESSION: Self = Self("session");
    /// A registration record without a board.
    pub const REGISTRATION_RECORD: Self = Self("registration-record");
    /// A lifeline file without a board.
    pub const LIFELINE: Self = Self("lifeline");
    /// The directory of a watcher that was killed.
    pub const WATCHER: Self = Self("watcher");
    /// The note of the width of a terminal window.
    pub const LAYOUT: Self = Self("layout");
    /// The temporary file of an interrupted write.
    pub const UNFINISHED_WRITE: Self = Self("unfinished-write");
    /// What a session host that is gone left in the runtime directory under its name.
    pub const SESSION_HOST: Self = Self("session-host");

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    #[cfg(test)]
    pub(super) const fn for_test(name: &'static str) -> Self {
        Self(name)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

/// The files and directories an entry stands for.
#[derive(Debug, Clone)]
pub(super) enum Target {
    Session {
        /// The name of its session host.
        link: Option<SessionName>,
        /// What the session owns beside its board and lifeline, in the order it goes in. A place
        /// can be empty: something written there meanwhile tells that the session is in use.
        owned: Vec<Place>,
        board: Place,
        lifeline: Place,
    },
    Leftover(Place),
    /// Files in the runtime directory.
    HostFiles {
        host: SessionName,
        files: Vec<HostFile>,
    },
}

/// One thing that can go. It comes from a selection only, and what it would delete is not told.
#[derive(Debug, Clone)]
pub struct Entry {
    pub(super) kind: Kind,
    pub(super) name: String,
    pub(super) title: Option<String>,
    pub(super) archived: bool,
    pub(super) last_changed: SystemTime,
    pub(super) target: Target,
}

impl Entry {
    pub(super) fn leftover(kind: Kind, name: impl Into<String>, found: Found) -> Self {
        Self {
            kind,
            name: name.into(),
            title: None,
            archived: false,
            last_changed: found.modified(),
            target: Target::Leftover(Place::of(found.measured())),
        }
    }

    /// `<kind>/<name>`, which no other entry of a selection has.
    #[must_use]
    pub fn id(&self) -> String {
        format!("{}/{}", self.kind, self.name)
    }

    #[must_use]
    pub const fn kind(&self) -> Kind {
        self.kind
    }

    /// The session's id, or the name the leftover is found under.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The title of a session that has one.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Whether it is a session that was archived on the board.
    #[must_use]
    pub const fn is_archived(&self) -> bool {
        self.archived
    }

    /// When a session's board, or the leftover, was last written.
    #[must_use]
    pub const fn last_changed(&self) -> SystemTime {
        self.last_changed
    }

    /// The sum of the lengths of the regular files that go with it.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        match &self.target {
            Target::Session {
                owned,
                board,
                lifeline,
                ..
            } => owned
                .iter()
                .chain([board, lifeline])
                .map(Place::bytes)
                .sum(),
            Target::Leftover(place) => place.bytes(),
            Target::HostFiles { files, .. } => files.iter().map(|file| file.bytes).sum(),
        }
    }
}
