//! What the queue does not know itself and is handed in: how the sessions stand, and what the
//! sessions' boards hold for it.

use std::collections::BTreeSet;

use jiff::Timestamp;
use serde::Serialize;

use super::entry::Question;

/// How the accepted hub's session stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Standing {
    /// It ended, or no hub is accepted.
    #[default]
    Ended,
    Running,
    /// It lives and is paused, so nothing is typed into it.
    Paused,
    /// It lives and has no session key, so it cannot show that it is the hub.
    Keyless,
}

/// What a session is shown as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShownSession<'a> {
    pub title: Option<&'a str>,
    /// `host` or `cage`.
    pub location: Option<&'a str>,
}

/// A living session that says it is the hub and waits to be accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeclaredSession<'a> {
    pub sid: &'a str,
    pub shown: ShownSession<'a>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HubFacts<'a> {
    pub standing: Standing,
    /// The accepted hub's session.
    pub shown: ShownSession<'a>,
    /// Whether a start of a hub is under way.
    pub starting: bool,
    pub declared: Option<DeclaredSession<'a>>,
    /// Why the last start ended without a hub, in one sentence.
    pub failure: Option<&'a str>,
    /// What is missing for a start, in one sentence; `None` when a hub can be started.
    pub missing: Option<&'a str>,
}

impl HubFacts<'_> {
    /// Whether the accepted hub lives and can do its work, now or once it is resumed.
    #[must_use]
    pub const fn is_usable(&self) -> bool {
        matches!(self.standing, Standing::Running | Standing::Paused)
    }

    /// Whether a hub is to be had without a start: one starts, or one waits to be accepted.
    pub(super) const fn is_coming(&self) -> bool {
        self.starting || self.declared.is_some()
    }

    /// Whether a press that needs a hub starts one, and the owner is offered to.
    #[must_use]
    pub const fn may_start(&self) -> bool {
        !self.is_usable() && !self.is_coming() && self.missing.is_none()
    }

    /// Whether a request finds a hub, one that lives or one that can be started.
    #[must_use]
    pub const fn is_listening(&self) -> bool {
        self.is_usable() || self.missing.is_none()
    }

    /// Whether a request stays without a hub until the owner sees to one: none lives, none is
    /// coming and none can be started.
    #[must_use]
    pub const fn is_nobody_there(&self) -> bool {
        !self.is_listening() && !self.is_coming()
    }
}

/// An open pull request that its session offers for deploy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub sid: String,
    pub item: String,
    pub url: String,
    pub owner: String,
    pub repo: String,
    pub number: u64,
    pub title: String,
}

/// Everything an answer is made from beside the queue.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub hub: HubFacts<'a>,
    /// GitHub owners, lowercased, whose pull requests are taken.
    pub owners: &'a BTreeSet<String>,
    pub offers: &'a [Offer],
    /// Those of the entries' questions whose item is open.
    pub open_questions: &'a [Question],
    pub now: Timestamp,
}
