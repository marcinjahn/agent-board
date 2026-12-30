//! The sessions that the model of the terminal's size recorded in
//! `web/tests/fixtures/terminal-size-sessions.json`, as the server's tests replay them.

use board_session_host::Size;
use serde::Deserialize;

use super::frames::{SizeFact, Want};

const SESSIONS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../web/tests/fixtures/terminal-size-sessions.json"
));

/// One session, as the relays of its pages saw it.
#[derive(Deserialize)]
pub(super) struct Recorded {
    pub name: String,
    pub relays: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Entry {
    #[serde(flatten)]
    pub event: Event,
    /// What follows from the event, in order.
    #[serde(default)]
    pub does: Vec<Done>,
}

/// What happened, `at` so many milliseconds after the start.
#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub(super) enum Event {
    Read {
        relay: u64,
        at: u64,
        frame: Frame,
    },
    Asked {
        relay: u64,
        at: u64,
        asked: Asked,
    },
    /// The page's own message went to the session host.
    PassedOn {
        relay: u64,
        at: u64,
        message: PassedOn,
    },
    /// The size request whose confirmation has this number was written to the session host.
    Written {
        relay: u64,
        at: u64,
        number: u64,
    },
    /// A request was without an answer for too long.
    Limit {
        relay: u64,
        at: u64,
    },
    /// The connection to the session host ended.
    Left {
        relay: u64,
        at: u64,
    },
    PageGone {
        relay: u64,
        at: u64,
    },
    /// The relay ended.
    Closed {
        relay: u64,
        at: u64,
    },
    /// The server started anew.
    Restarted,
}

impl Event {
    /// The relay it happened at.
    pub(super) const fn relay(&self) -> Option<u64> {
        match self {
            Self::Read { relay, .. }
            | Self::Asked { relay, .. }
            | Self::PassedOn { relay, .. }
            | Self::Written { relay, .. }
            | Self::Limit { relay, .. }
            | Self::Left { relay, .. }
            | Self::PageGone { relay, .. }
            | Self::Closed { relay, .. } => Some(*relay),
            Self::Restarted => None,
        }
    }

    /// How many milliseconds after the start it happened.
    pub(super) const fn at(&self) -> Option<u64> {
        match self {
            Self::Read { at, .. }
            | Self::Asked { at, .. }
            | Self::PassedOn { at, .. }
            | Self::Written { at, .. }
            | Self::Limit { at, .. }
            | Self::Left { at, .. }
            | Self::PageGone { at, .. }
            | Self::Closed { at, .. } => Some(*at),
            Self::Restarted => None,
        }
    }
}

/// What a relay read from the session host.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(super) enum Frame {
    Info { shell: bool, claims: bool },
    Resync,
    Size(Size),
    Snapshot,
    Responder { is: bool },
    Handled { number: u64 },
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub(super) struct Asked {
    pub want: Want,
    pub seq: u64,
    #[serde(flatten)]
    pub room: Size,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(super) enum PassedOn {
    Input,
    Fit(Size),
    Release,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub(super) struct Done {
    pub relay: u64,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum What {
    Request(Request),
    Withdraw(bool),
    Show(SizeFact),
}

/// What the session host is asked for. The number is that of the request to confirm it.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(super) enum Request {
    Take {
        number: Option<u64>,
        #[serde(flatten)]
        size: Size,
    },
    Confirm {
        number: u64,
    },
}

pub(super) fn sessions() -> Vec<Recorded> {
    serde_json::from_str(SESSIONS).unwrap()
}
