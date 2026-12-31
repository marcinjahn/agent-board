//! A message that the board types into a session of its own accord, whatever it tells of, and how
//! far it got: the lines of the deploy hub and the [answers of a wait](crate::deployment_wait).
//!
//! 1. A send is recorded before its first byte is written, so a message is not typed twice whatever
//!    stops in between. One that failed or stays unconfirmed is typed again only when the owner
//!    asks for it or another session is the hub.
//! 2. The number in its mark comes from the caller, who takes it from the numbering of the hub's
//!    board, so that a message and an input of the board never have one mark.
//! 3. It says fixed words, a parsed address and the id of the deployment. That there is a deploy
//!    note is said, and never what it says.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::delivery::reference;
use crate::delivery_mark::mark;
use crate::events::PendingEvent;
use crate::time;
use crate::typed_delivery::{CONFIRMED_WITHIN, TypedState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Progress {
    Due,
    Sent,
    Failed,
    Confirmed,
}

/// A message for the hub, which tells of a `K`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HubMessage<K> {
    pub kind: K,
    /// When that happened.
    #[serde(with = "time::millis")]
    pub at: Timestamp,
    /// The number in its mark, once it was typed.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<i64>,
    /// The session it was typed into, whose id is the other part of the mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sid: Option<String>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) sent_at: Option<Timestamp>,
    pub(crate) progress: Progress,
}

impl<K> HubMessage<K> {
    pub(crate) const fn due(kind: K, at: Timestamp) -> Self {
        Self {
            kind,
            at,
            reference: None,
            sid: None,
            sent_at: None,
            progress: Progress::Due,
        }
    }

    pub(crate) fn is_due(&self) -> bool {
        self.progress == Progress::Due
    }

    pub(crate) fn is_confirmed(&self) -> bool {
        self.progress == Progress::Confirmed
    }

    /// How far it got at `now`, or `None` while it is due.
    pub(crate) fn typed_state(&self, now: Timestamp) -> Option<TypedState> {
        let is_on_its_way = |sent: Timestamp| {
            now.duration_since(sent).as_secs_f64() < CONFIRMED_WITHIN.as_secs_f64()
        };
        match self.progress {
            Progress::Due => None,
            Progress::Sent if self.sent_at.is_some_and(is_on_its_way) => Some(TypedState::Sending),
            Progress::Sent => Some(TypedState::Unconfirmed),
            Progress::Failed => Some(TypedState::Failed),
            Progress::Confirmed => Some(TypedState::Delivered),
        }
    }

    /// Whether it was typed and no sign of it came back in time.
    pub(crate) fn is_unconfirmed(&self, now: Timestamp) -> bool {
        matches!(
            self.typed_state(now),
            Some(TypedState::Failed | TypedState::Unconfirmed)
        )
    }

    /// The number it was typed under into the session `sid`, under which it is typed there again.
    pub(crate) fn reference_in(&self, sid: &str) -> Option<i64> {
        self.reference.filter(|_| self.sid.as_deref() == Some(sid))
    }

    /// Notes that it is sent into the session `sid` under `reference`.
    pub(crate) fn send(&mut self, sid: &str, reference: i64, at: Timestamp) {
        self.progress = Progress::Sent;
        self.reference = Some(reference);
        self.sid = Some(sid.to_owned());
        self.sent_at = Some(at);
    }

    pub(crate) fn fail(&mut self) {
        self.progress = Progress::Failed;
    }

    pub(crate) fn confirm(&mut self) {
        self.progress = Progress::Confirmed;
    }

    /// Makes it due for the session `sid`. It keeps its mark in the session it was typed into,
    /// where the mark can still come back.
    pub(crate) fn make_due(&mut self, sid: Option<&str>) {
        self.progress = Progress::Due;
        self.sent_at = None;
        if sid.is_none() || self.sid.as_deref() != sid {
            self.sid = None;
            self.reference = None;
        }
    }

    /// Whether it stands as sent into the session `sid` under `reference` and unconfirmed.
    pub(crate) fn is_typed_as(&self, sid: &str, reference: i64) -> bool {
        self.progress == Progress::Sent
            && self.reference == Some(reference)
            && self.sid.as_deref() == Some(sid)
    }

    /// Whether one of `marks` confirms it.
    pub(crate) fn is_marked_by(&self, marks: &[String]) -> bool {
        !self.is_confirmed()
            && self
                .sid
                .as_deref()
                .zip(self.reference)
                .is_some_and(|(sid, reference)| marks.contains(&mark(sid, reference)))
    }

    pub(crate) fn event(&self, name: &'static str, entry: Option<&str>) -> PendingEvent {
        PendingEvent::new(
            name,
            [
                (
                    "session",
                    self.sid.as_deref().map_or(Value::Null, Value::from),
                ),
                ("item", entry.map_or(Value::Null, Value::from)),
                ("ref", reference(self.reference)),
            ],
        )
    }
}
