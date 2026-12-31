use std::str::FromStr;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;

use super::lines::{Line, LineKind};
use crate::deployments::{Address, REQUESTED, RowState, UnknownState};
use crate::time;

/// How far an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryState {
    /// No hub has said anything of it since it was requested.
    Requested,
    Taken(RowState),
}

impl EntryState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => REQUESTED,
            Self::Taken(state) => state.as_str(),
        }
    }

    /// The `status` of an item in this state.
    #[must_use]
    pub const fn status(self) -> &'static str {
        match self {
            Self::Requested => "open",
            Self::Taken(state) => state.status(),
        }
    }

    /// Whether nothing is left to do. A failed deployment is not finished: somebody has to act on
    /// it.
    #[must_use]
    pub fn is_finished(self) -> bool {
        self.status() != "open"
    }
}

impl FromStr for EntryState {
    type Err = UnknownState;

    fn from_str(word: &str) -> Result<Self, UnknownState> {
        if word == REQUESTED {
            Ok(Self::Requested)
        } else {
            word.parse().map(Self::Taken)
        }
    }
}

impl Serialize for EntryState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for EntryState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

/// Who put an entry into the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Requester {
    Owner,
    Hub,
}

/// What the owner asks of the hub for one deployment, as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeployNote {
    pub text: String,
    /// When it was last changed.
    #[serde(with = "time::millis")]
    pub at: Timestamp,
}

/// What the hub waits before until the owner lets it go on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    /// The hub's own short words.
    pub before: String,
    #[serde(with = "time::millis")]
    pub since: Timestamp,
}

/// A press that let the hub go on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signal {
    #[serde(with = "time::millis")]
    pub at: Timestamp,
    /// The words of the hold it lifted.
    pub before: String,
}

/// The decision item in which the hub asks something about a deployment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub sid: String,
    pub item: String,
}

/// One pull request or workflow run in the queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    /// The address in its normal form, which the three members after it are the parts of.
    pub url: String,
    pub owner: String,
    pub repo: String,
    /// A pull request's only.
    pub number: Option<u64>,
    pub title: Option<String>,
    pub order: u64,
    pub state: EntryState,
    pub requested_by: Requester,
    #[serde(with = "time::millis")]
    pub requested_at: Timestamp,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub finished_at: Option<Timestamp>,
    /// The session that offered the pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offered_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<DeployNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<Hold>,
    pub signals: Vec<Signal>,
    /// The workflow runs as the row of a board holds them.
    pub runs: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
    pub lines: Vec<Line>,
    /// When it came into the state it is in.
    #[serde(with = "time::millis")]
    pub(super) state_since: Timestamp,
    #[serde(with = "time::millis")]
    pub(super) updated_at: Timestamp,
    /// The queue's number of the entry's last change.
    pub(super) seq: i64,
}

impl Entry {
    pub(super) fn new(
        id: String,
        address: &Address,
        state: EntryState,
        requested_by: Requester,
        at: Timestamp,
    ) -> Self {
        Self {
            id,
            url: address.url(),
            owner: address.owner().to_owned(),
            repo: address.repository().to_owned(),
            number: address.number(),
            title: None,
            order: 0,
            state,
            requested_by,
            requested_at: at,
            finished_at: None,
            offered_by: None,
            note: None,
            hold: None,
            signals: Vec::new(),
            runs: Vec::new(),
            hub_note: None,
            question: None,
            lines: Vec::new(),
            state_since: at,
            updated_at: at,
            seq: 0,
        }
    }

    pub(super) fn is_of(&self, address: &Address) -> bool {
        Address::from_url(&self.url).as_ref() == Some(address)
    }

    /// Whether the id and the parts are those of the address. The id is typed into the hub, so a
    /// file in which it could be any text is not taken.
    pub(super) fn is_sound(&self) -> bool {
        Address::from_url(&self.url).is_some_and(|address| {
            is_id_of(&self.id, &address)
                && self.url == address.url()
                && self.owner == address.owner()
                && self.repo == address.repository()
                && self.number == address.number()
        }) && self.runs.iter().all(Value::is_object)
            && self
                .lines
                .iter()
                .all(|line| line.kind != LineKind::Unfinished)
    }

    /// The title, or that of the address for an entry without one.
    pub(super) fn shown_title(&self) -> String {
        self.title.clone().unwrap_or_else(|| {
            Address::from_url(&self.url).map_or_else(|| self.url.clone(), |of| of.title())
        })
    }

    pub(super) fn set_state(&mut self, state: EntryState, at: Timestamp) {
        if self.state != state {
            self.state = state;
            self.state_since = at;
        }
        if state != EntryState::Taken(RowState::NeedsYou) {
            self.hold = None;
            self.question = None;
        }
        self.finished_at = state.is_finished().then(|| self.finished_at.unwrap_or(at));
        if state.is_finished() {
            self.drop_due_lines(|_| true);
        }
    }

    /// Whether a hub has the entry: it said something of it, or was typed the request.
    pub(super) fn is_taken(&self) -> bool {
        self.state != EntryState::Requested
            || self
                .lines
                .iter()
                .any(|line| line.kind == LineKind::Requested && !line.is_due())
    }

    /// Whether the hub is told, or about to be told, to end the deployment, and has neither done so
    /// nor called for the owner again since.
    pub(crate) fn is_called_off(&self) -> bool {
        let calls_again = matches!(
            self.state,
            EntryState::Taken(RowState::Failed | RowState::NeedsYou)
        );
        !self.state.is_finished()
            && self.lines.last().is_some_and(|line| {
                line.kind == LineKind::CalledOff && !(calls_again && self.state_since > line.at)
            })
    }

    /// Adds a line that is due, in the place of one of the kind that was not typed yet.
    pub(super) fn add_line(&mut self, kind: LineKind, at: Timestamp) {
        self.drop_due_lines(|due| due == kind);
        self.lines.push(Line::due(kind, at));
    }

    pub(super) fn drop_due_lines(&mut self, dropped: impl Fn(LineKind) -> bool) {
        self.lines
            .retain(|line| !(line.is_due() && dropped(line.kind)));
    }
}

/// Whether an id is one the address has: that of the queue, or that of a board's row.
pub(super) fn is_id_of(id: &str, address: &Address) -> bool {
    [address.entry_id(), address.row_id()]
        .iter()
        .any(|known| known.eq_ignore_ascii_case(id))
}
