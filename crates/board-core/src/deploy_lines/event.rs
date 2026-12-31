//! What happens to a deployment that the hub is typed, for any pull request or run that is
//! followed.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::deploy_follow::{DeployReadings, Stop, StopKind};
use crate::deploy_queue::{DeployQueue, Entry};
use crate::time;

/// What a line about a reading tells of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingKind {
    ReadyToMerge,
    GateWaiting,
    RunFailed,
    Finished,
}

impl ReadingKind {
    pub(super) const fn words(self) -> &'static str {
        match self {
            Self::ReadyToMerge => "ready to merge",
            Self::GateWaiting => "gate waiting",
            Self::RunFailed => "run failed",
            Self::Finished => "finished",
        }
    }

    /// What an entry is said to need when this waits for a hub.
    pub(crate) const fn need(self) -> &'static str {
        match self {
            Self::ReadyToMerge => "ready_to_merge",
            Self::GateWaiting => "gate",
            Self::RunFailed => "failed",
            Self::Finished => "finished",
        }
    }

    /// How urgently it asks for someone to act, the lowest first, or `None` if it does not.
    pub(super) const fn urgency(self) -> Option<u8> {
        match self {
            Self::RunFailed => Some(0),
            Self::GateWaiting => Some(1),
            Self::ReadyToMerge => Some(2),
            Self::Finished => None,
        }
    }

    /// Whether what it asks for would take the deployment on, which a hold or a call-off forbids.
    pub(super) const fn goes_on(self) -> bool {
        matches!(self, Self::ReadyToMerge | Self::GateWaiting)
    }
}

/// One thing that happened, told apart from any other of its kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    ReadyToMerge {
        #[serde(with = "time::millis")]
        since: Timestamp,
    },
    GateWaiting {
        run: String,
        attempt: u64,
        gate: String,
    },
    RunFailed {
        run: String,
        attempt: u64,
    },
    Finished,
}

impl Event {
    pub(crate) const fn kind(&self) -> ReadingKind {
        match self {
            Self::ReadyToMerge { .. } => ReadingKind::ReadyToMerge,
            Self::GateWaiting { .. } => ReadingKind::GateWaiting,
            Self::RunFailed { .. } => ReadingKind::RunFailed,
            Self::Finished => ReadingKind::Finished,
        }
    }

    /// The address of the run it is about, if it is about one.
    pub(super) fn run(&self) -> Option<&str> {
        match self {
            Self::GateWaiting { run, .. } | Self::RunFailed { run, .. } => Some(run),
            Self::ReadyToMerge { .. } | Self::Finished => None,
        }
    }

    fn of_stop(stop: Stop) -> Self {
        let Stop { run, attempt, kind } = stop;
        match kind {
            StopKind::Failed => Self::RunFailed { run, attempt },
            StopKind::Gate(gate) => Self::GateWaiting { run, attempt, gate },
        }
    }
}

/// What stands of an entry now: ready to merge, then the gates, the failed runs and the end.
/// Nothing stands of a finished entry.
pub(super) fn standing(
    entry: &Entry,
    readings: &DeployReadings,
    ready_since: Option<Timestamp>,
) -> Vec<Event> {
    if entry.state.is_finished() {
        return Vec::new();
    }
    let ready = ready_since
        .filter(|_| entry.number.is_some() && !readings.has_left_review(entry))
        .map(|since| Event::ReadyToMerge { since });
    let mut stops: Vec<Event> = readings
        .stops_of(entry)
        .into_iter()
        .map(Event::of_stop)
        .collect();
    stops.sort_by_key(|event| event.kind() == ReadingKind::RunFailed);
    let finished = readings.is_settled(entry).then_some(Event::Finished);
    ready.into_iter().chain(stops).chain(finished).collect()
}

/// Whether the owner's hold or call-off keeps an event of this kind back.
pub(super) fn is_held_back(entry: &Entry, kind: ReadingKind) -> bool {
    kind.goes_on() && (entry.hold.is_some() || entry.is_called_off())
}

/// Whether a line about an event of this kind is not to be typed now.
pub(super) fn is_withheld(queue: &DeployQueue, entry: &Entry, kind: ReadingKind) -> bool {
    queue.is_unread(entry) || is_held_back(entry, kind)
}
