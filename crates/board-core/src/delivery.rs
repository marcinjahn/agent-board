//! The board's side of the watcher protocol: which input a watcher is given, how the session
//! confirms it, and what the end of a watcher and the start of the next do to the board.
//!
//! A session runs one watcher at a time, which asks the server for what the user handed back or
//! requested and ends at its first report, waking its session. The board keeps, for every input,
//! how far it got as a [`Delivery`] filed under the input's key: `{ref, count, watcher,
//! confirmed, at, outcome?, shown?}`. Input with another `ref` on the same item starts a fresh
//! delivery. An input may also reach the session as a typed message, which leaves its own fields
//! there; see [`typed_delivery`](crate::typed_delivery). A watcher is never given an input that was
//! sent so, and forgets a send that failed. When a watcher asks, an input the session has not
//! confirmed is given to it as follows:
//!
//! 1. The input was reported to this same watcher, which asks again because it never got the
//!    reply: it is given again, with `at` refreshed and `count` unchanged, as `delivered_again`.
//! 2. It was reported to a watcher that has not ended since: that report was lost, so it is
//!    taken off `count` and the delivery's `outcome` becomes `lost`.
//! 3. The report woke the session (`outcome` is `reported`): the input is not given while the
//!    session has `redeliver_after` left to confirm it, nor ever again once it was given
//!    [`MAX_DELIVERIES`] times.
//! 4. Otherwise it is given: `count` goes up by one, the watcher is noted, `outcome` dropped and
//!    `at` set to now, in epoch seconds.
//!
//! When a watcher ends, every delivery it was last given and has no `outcome` yet is settled:
//! `reported` if its end woke the session, `lost` otherwise.
//!
//! Every operation here changes a loaded board and returns an [`Applied`], which says whether the
//! board changed and lists the events that tell of it. The caller holds the board-write lock,
//! saves a changed board and only then records the events. Nothing here reads a clock: the caller
//! passes the time.

use std::borrow::Borrow;
use std::str::FromStr;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Number, Value};

use crate::board::{
    Board, Delivery, Fields, Input, InputKind, Item, MAX_DELIVERIES, MalformedItem, NoSuchItem,
    TypedRecord, User, without,
};
use crate::events::{PendingEvent, PendingEvents};
use crate::json::{is_truthy, python_repr};

/// How many of a session's replaced watchers it remembers, so that none of them takes the
/// session back by starting again: a watcher resends its start until one reaches the server, and
/// a reply can be lost after the server took the start.
pub const SUPERSEDED_KEPT: usize = 20;

/// The longest `detail` a watcher's end is recorded with, in characters.
pub const DETAIL_MAX_CHARS: usize = 500;

/// What an operation did to a board: its result, whether the board changed and must be saved,
/// and the events to record once it is.
#[derive(Debug, Clone, PartialEq)]
#[must_use = "a changed board must be saved, and its events recorded after that"]
pub struct Applied<T = ()> {
    pub value: T,
    pub changed: bool,
    pub events: PendingEvents,
}

impl<T> Applied<T> {
    pub(crate) const fn unchanged(value: T) -> Self {
        Self {
            value,
            changed: false,
            events: PendingEvents::new(),
        }
    }
}

impl Applied {
    /// An operation that changed the board, which `event` tells of.
    pub(crate) fn changed(event: PendingEvent) -> Self {
        Self {
            value: (),
            changed: true,
            events: event.into(),
        }
    }
}

/// How the session can have seen an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// A watcher reported it.
    Watcher,
    /// `sb show` printed it.
    Show,
    /// It was typed into the session as a message.
    Typed,
}

impl Seen {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Watcher => "watcher",
            Self::Show => "show",
            Self::Typed => "typed",
        }
    }
}

impl<F: Borrow<Fields>> Delivery<F> {
    /// The delivery once its last report turned out not to have reached the session.
    #[must_use]
    pub fn lost(&self) -> Delivery {
        let mut lost = Delivery::new(self.fields().clone());
        lost.set("count", self.count() - 1);
        lost.set("outcome", "lost");
        lost
    }

    /// The delivery once the input is reported to `watcher` at `now`, in epoch seconds, or
    /// `None` while it is not to be reported. See the module documentation for the rules.
    #[must_use]
    pub fn reported_to(
        &self,
        watcher: &str,
        now: f64,
        redeliver_after: Duration,
    ) -> Option<Delivery> {
        if self.typed() == Some(TypedRecord::Sent) {
            return None;
        }
        if self.count() != 0 && self.watcher() == Some(watcher) {
            let mut again = Delivery::new(self.fields().clone());
            again.set("at", now);
            return Some(again);
        }
        let delivered = if self.count() != 0 && self.get("outcome").is_none() {
            self.lost()
        } else {
            Delivery::new(self.fields().clone())
        };
        if delivered.woke_session()
            && (delivered.count() >= MAX_DELIVERIES
                || now < delivered.redelivery_due(redeliver_after))
        {
            return None;
        }
        let mut next = delivered.untyped();
        next.remove("outcome");
        next.set("count", delivered.count() + 1);
        next.set("watcher", watcher);
        next.set("at", now);
        Some(next)
    }

    /// How the session can have seen the input, if it can have.
    #[must_use]
    pub fn how_seen(&self) -> Option<Seen> {
        if self.count() != 0 {
            Some(Seen::Watcher)
        } else if self.typed() == Some(TypedRecord::Sent) {
            Some(Seen::Typed)
        } else if self.shown() {
            Some(Seen::Show)
        } else {
            None
        }
    }

    /// Whether `sb show` printed the input.
    fn shown(&self) -> bool {
        self.get("shown").is_some_and(is_truthy)
    }

    /// Whether the input may not have reached the session: no watcher and no `sb show` had it,
    /// or its only report went to a watcher that never said how it ended while the session has
    /// had no watcher for `remind_after` since, as when that watcher was killed with the reply
    /// in hand. `unheard_for` tells how long that is, and is only asked when it matters. An input
    /// that was typed is not meant here: its item says what became of it.
    #[must_use]
    pub fn may_be_unseen(
        &self,
        remind_after: Duration,
        unheard_for: impl FnOnce() -> Duration,
    ) -> bool {
        if self.shown() || self.typed().is_some() {
            return false;
        }
        if self.count() == 0 {
            return true;
        }
        self.count() == 1 && self.outcome().is_none() && unheard_for() >= remind_after
    }
}

/// A deploy request as a watcher is given it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportedRequest {
    pub id: String,
    pub url: Value,
}

/// The reply to a watcher.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// The answers and done marks the user handed back: `{id, answer}` for a decision, and
    /// `{id, done: true, ...}` with the rest of what the user gave for an action.
    pub handed_back: Vec<Fields>,
    pub requests: Vec<ReportedRequest>,
    /// How many things the session waits for: its items that wait for the user, and one more
    /// for a deploy hub, which waits for requests.
    pub watching: usize,
    /// Set when another watcher took the session over, which ends this one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub superseded: bool,
    /// How long the request was allowed to wait for input, in seconds, when it asked to wait.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<Number>,
}

impl Report {
    /// The reply to a watcher that another one replaced.
    #[must_use]
    pub fn superseded() -> Self {
        Self {
            superseded: true,
            ..Self::default()
        }
    }

    /// Whether the report gives the watcher any input.
    #[must_use]
    pub fn has_input(&self) -> bool {
        !self.handed_back.is_empty() || !self.requests.is_empty()
    }
}

/// Reports to `watcher` the pending inputs that are due to it at `now`, in epoch seconds, and
/// counts their deliveries.
///
/// The events are `delivered`, or `delivered_again` for a reply given again to the watcher that
/// lost it, requests first.
///
/// # Errors
///
/// Returns [`MalformedItem`] when the input of an item cannot be told; the board is unchanged.
pub fn report(
    board: &mut Board,
    sid: &str,
    watcher: &str,
    now: f64,
    redeliver_after: Duration,
) -> Result<Applied<Report>, MalformedItem> {
    let due: Vec<(Input, Delivery, &'static str)> = board
        .pending_inputs()?
        .into_iter()
        .filter_map(|(input, known)| {
            let delivered = known.reported_to(watcher, now, redeliver_after)?;
            let event = if known.count() != 0 && known.watcher() == Some(watcher) {
                "delivered_again"
            } else {
                "delivered"
            };
            Some((input, delivered, event))
        })
        .collect();

    let mut report = Report {
        watching: watching(board),
        ..Report::default()
    };
    for (input, _, _) in &due {
        let Some(item) = board.item(&input.item) else {
            continue;
        };
        match input.kind {
            InputKind::Request => report.requests.push(ReportedRequest {
                id: input.item.clone(),
                url: item.get("url").cloned().unwrap_or(Value::Null),
            }),
            InputKind::HandBack => report
                .handed_back
                .push(handed_back_entry(&input.item, &item)),
        }
    }

    let changed = !due.is_empty();
    let mut reported = Vec::with_capacity(due.len());
    for (input, delivered, event) in due {
        board.set_delivery(&input.key(), delivered);
        reported.push((input, event));
    }
    reported.sort_by_key(|(input, _)| input.kind != InputKind::Request);
    let events = reported
        .into_iter()
        .map(|(input, event)| {
            PendingEvent::new(
                event,
                [
                    ("session", sid.into()),
                    ("item", input.item.into()),
                    ("ref", reference(input.reference)),
                    ("input", input.kind.as_str().into()),
                    ("watcher", watcher.into()),
                ],
            )
        })
        .collect();

    Ok(Applied {
        value: report,
        changed,
        events,
    })
}

fn handed_back_entry(item_id: &str, item: &Item<&Fields>) -> Fields {
    let mut entry = Fields::new();
    entry.insert("id".to_owned(), item_id.into());
    let user = item.user();
    if item.kind() == Some("decision") {
        let answer = user.and_then(|user| user.get("answer").cloned());
        entry.insert("answer".to_owned(), answer.unwrap_or(Value::Null));
    } else {
        entry.insert("done".to_owned(), true.into());
        if let Some(user) = user {
            entry.extend(without(user.fields(), &["done", "at", "seq"]));
        }
    }
    entry
}

fn watching(board: &Board) -> usize {
    let waiting_for_user = board.items().filter(|(_, item)| item.awaits_user()).count();
    waiting_for_user + usize::from(board.session().accepts_deploy_requests())
}

pub(crate) fn reference(reference: Option<i64>) -> Value {
    reference.map_or(Value::Null, Value::from)
}

/// When the first of the inputs the session was woken with may be reported again, in epoch
/// seconds, or `None` if none may.
///
/// # Errors
///
/// Returns [`MalformedItem`] when the input of an item cannot be told.
pub fn next_redelivery(
    board: &Board,
    redeliver_after: Duration,
) -> Result<Option<f64>, MalformedItem> {
    Ok(board
        .pending_inputs()?
        .into_iter()
        .filter(|(_, delivered)| delivered.woke_session() && delivered.count() < MAX_DELIVERIES)
        .map(|(_, delivered)| delivered.redelivery_due(redeliver_after))
        .reduce(f64::min))
}

/// The event of a watcher's start, which is recorded before its board is read: a watcher that
/// starts on a session without a board is recorded too.
#[must_use]
pub fn watcher_started(sid: &str, watcher: &str, pid: Option<&Value>) -> PendingEvent {
    PendingEvent::new(
        "watcher_started",
        [
            ("session", sid.into()),
            ("watcher", watcher.into()),
            ("pid", pid.cloned().unwrap_or(Value::Null)),
        ],
    )
}

/// The event of the user being reminded on the desktop of an input that its session may not have
/// seen.
#[must_use]
pub fn reminded(sid: &str, input: &Input) -> PendingEvent {
    PendingEvent::new(
        "reminded",
        [
            ("session", sid.into()),
            ("item", input.item.as_str().into()),
            ("ref", reference(input.reference)),
            ("input", input.kind.as_str().into()),
        ],
    )
}

/// Makes a starting watcher the session's watcher, which supersedes the one before. A watcher
/// that was already superseded does not take the session back. Returns whether the board
/// changed.
pub fn take_over(board: &mut Board, watcher: &str) -> bool {
    let named = Value::from(watcher);
    if board.watcher() == Some(&named) || board.superseded().contains(&named) {
        return false;
    }
    if let Some(current) = board.watcher().filter(|current| is_truthy(current)) {
        let mut superseded = board.superseded().to_vec();
        superseded.push(current.clone());
        let forgotten = superseded.len().saturating_sub(SUPERSEDED_KEPT);
        superseded.drain(..forgotten);
        board.set_superseded(superseded);
    }
    board.set_watcher(watcher);
    true
}

/// Whether another watcher than `watcher` is the session's.
#[must_use]
pub fn is_superseded(board: &Board, watcher: &str) -> bool {
    match board.watcher() {
        None | Some(Value::Null) => false,
        Some(Value::String(current)) => current != watcher,
        Some(_) => true,
    }
}

/// Answers a watcher's request: `superseded` when another watcher took the session over, and a
/// [`report`] otherwise.
///
/// # Errors
///
/// Returns [`MalformedItem`] as [`report`] does.
pub fn claim(
    board: &mut Board,
    sid: &str,
    watcher: &str,
    now: f64,
    redeliver_after: Duration,
) -> Result<Applied<Report>, MalformedItem> {
    if is_superseded(board, watcher) {
        return Ok(Applied::unchanged(Report::superseded()));
    }
    report(board, sid, watcher, now, redeliver_after)
}

/// Why a watcher ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    HandedBack,
    Requested,
    NothingLeft,
    Superseded,
    Error,
    Signal,
}

impl EndReason {
    pub const ALL: [Self; 6] = [
        Self::HandedBack,
        Self::Requested,
        Self::NothingLeft,
        Self::Superseded,
        Self::Error,
        Self::Signal,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HandedBack => "handed_back",
            Self::Requested => "requested",
            Self::NothingLeft => "nothing_left",
            Self::Superseded => "superseded",
            Self::Error => "error",
            Self::Signal => "signal",
        }
    }

    /// Whether a watcher that ended so woke its session with what it was given.
    #[must_use]
    pub const fn wakes_session(self) -> bool {
        matches!(self, Self::HandedBack | Self::Requested)
    }
}

impl FromStr for EndReason {
    type Err = WatcherEndError;

    fn from_str(reason: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|known| known.as_str() == reason)
            .ok_or(WatcherEndError::UnknownReason)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WatcherEndError {
    #[error(
        "reason must be one of handed_back, requested, nothing_left, superseded, error, signal"
    )]
    UnknownReason,
}

/// How a watcher said it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatcherEnd {
    pub reason: EndReason,
    /// What the watcher added, cut to [`DETAIL_MAX_CHARS`].
    pub detail: String,
}

impl WatcherEnd {
    /// Reads a watcher's end from the `reason` and `detail` of its request. A `detail` that is no
    /// string is kept as Python's `str` of it.
    ///
    /// # Errors
    ///
    /// Returns [`WatcherEndError::UnknownReason`] unless `reason` names an [`EndReason`].
    pub fn from_request(
        reason: Option<&Value>,
        detail: Option<&Value>,
    ) -> Result<Self, WatcherEndError> {
        let reason = reason
            .and_then(Value::as_str)
            .ok_or(WatcherEndError::UnknownReason)?
            .parse()?;
        let detail = match detail {
            Some(Value::String(text)) => text.chars().take(DETAIL_MAX_CHARS).collect(),
            Some(other) if is_truthy(other) => {
                python_repr(other).chars().take(DETAIL_MAX_CHARS).collect()
            }
            _ => String::new(),
        };
        Ok(Self { reason, detail })
    }
}

/// Settles the deliveries last given to a watcher that ended and records its end. `board` is
/// `None` for a session whose board cannot be read, whose watcher's end is recorded all the same.
pub fn watcher_ended(
    board: Option<&mut Board>,
    sid: &str,
    watcher: &str,
    end: &WatcherEnd,
) -> Applied {
    let changed = board.is_some_and(|board| settle_deliveries(board, watcher, end.reason));
    let event = PendingEvent::new(
        "watcher_ended",
        [
            ("session", sid.into()),
            ("watcher", watcher.into()),
            ("reason", end.reason.as_str().into()),
            ("detail", end.detail.as_str().into()),
        ],
    );
    Applied {
        value: (),
        changed,
        events: event.into(),
    }
}

/// Notes on the inputs last given to a watcher that ended whether its end woke the session with
/// them. Returns whether the board changed.
pub fn settle_deliveries(board: &mut Board, watcher: &str, reason: EndReason) -> bool {
    let settled: Vec<(String, Delivery)> = board
        .stored_deliveries()
        .filter(|(_, delivered)| {
            delivered.watcher() == Some(watcher)
                && delivered.count() != 0
                && delivered.get("outcome").is_none()
        })
        .map(|(key, delivered)| {
            let settled = if reason.wakes_session() {
                let mut reported = Delivery::new(delivered.fields().clone());
                reported.set("outcome", "reported");
                reported
            } else {
                delivered.lost()
            };
            (key.to_owned(), settled)
        })
        .collect();
    let changed = !settled.is_empty();
    for (key, delivered) in settled {
        board.set_delivery(&key, delivered);
    }
    changed
}

/// Notes that a write of the session to an item confirmed the input the item held before it,
/// `held`; `held_now` is the input the item holds after it.
///
/// A write that ends the input confirms it: one that closes the item, or takes a deploy request
/// out of `requested`. A write that leaves a hand-back in place, to say in a `note` why,
/// confirms it only when the session can have seen it; otherwise the write is about something
/// else, such as an answer the user has replaced since. A message that was typed is no reason to
/// take it as seen: the message may still wait behind other work, and its mark tells when it
/// arrived.
pub fn confirm(board: &mut Board, sid: &str, held: &Input, held_now: Option<&Input>) -> Applied {
    let delivered = board.delivery(held);
    if delivered.confirmed()
        || (held_now == Some(held)
            && (held.kind == InputKind::Request || (delivered.count() == 0 && !delivered.shown())))
    {
        return Applied::unchanged(());
    }
    let seen = delivered.how_seen();
    Applied::changed(confirm_as_seen(board, sid, held, delivered, seen))
}

/// Files `delivered`, the delivery of `input`, as confirmed, and returns the event that tells of
/// it.
pub(crate) fn confirm_as_seen(
    board: &mut Board,
    sid: &str,
    input: &Input,
    delivered: Delivery,
    seen: Option<Seen>,
) -> PendingEvent {
    let mut confirmed = delivered;
    confirmed.set("confirmed", true);
    let event = PendingEvent::new(
        "confirmed",
        [
            ("session", sid.into()),
            ("item", input.item.as_str().into()),
            ("ref", reference(input.reference)),
            ("input", input.kind.as_str().into()),
            ("deliveries", confirmed.count().into()),
            (
                "seen",
                seen.map_or(Value::Null, |seen| seen.as_str().into()),
            ),
        ],
    );
    board.set_delivery(&input.key(), confirmed);
    event
}

/// Stores what the user `given` back on an item, at `at`, the ISO time of the write, under `seq`,
/// the number `Store::touch` gave the write. The board always changes; it is recorded as
/// `handed_back` when it answers a decision or marks an action done.
///
/// # Errors
///
/// Returns [`NoSuchItem`] when the board holds no such item.
pub fn hand_back(
    board: &mut Board,
    sid: &str,
    item_id: &str,
    given: Fields,
    at: &str,
    seq: i64,
) -> Result<Applied, NoSuchItem> {
    let mut item = board
        .item_mut(item_id)
        .ok_or_else(|| NoSuchItem(item_id.to_owned()))?;
    let by = given.get("by").cloned();
    let mut user = given;
    user.insert("at".to_owned(), at.into());
    user.insert("seq".to_owned(), seq.into());
    let user = User::new(user);
    let completes = user.completes(item.kind());
    item.set("user", Value::Object(user.into_fields()));

    let mut events = PendingEvents::new();
    if completes {
        let mut fields = vec![
            ("session", sid.into()),
            ("item", item_id.into()),
            ("ref", seq.into()),
            ("kind", item.get("kind").cloned().unwrap_or(Value::Null)),
        ];
        fields.extend(by.map(|by| ("by", by)));
        events.push(PendingEvent::new("handed_back", fields));
    }
    Ok(Applied {
        value: (),
        changed: true,
        events,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const REDELIVER_AFTER: Duration = Duration::from_secs(300);
    const NOW: f64 = 1000.0;

    fn board(value: Value) -> Board {
        Board::from_value(value).expect("test input is a session board")
    }

    fn object(value: Value) -> Fields {
        let Value::Object(fields) = value else {
            panic!("test input is an object");
        };
        fields
    }

    fn delivery(value: Value) -> Delivery {
        Delivery::new(object(value))
    }

    fn stored(board: &Board, key: &str) -> Value {
        Value::Object(board.stored_delivery(key).expect("stored").fields().clone())
    }

    fn keys(delivery: &Delivery) -> Vec<&str> {
        delivery.fields().keys().map(String::as_str).collect()
    }

    fn names(events: &PendingEvents) -> Vec<&'static str> {
        events.iter().map(PendingEvent::name).collect()
    }

    #[test]
    fn a_granted_wait_is_reported_last_and_only_when_granted() {
        let plain = serde_json::to_string(&Report::superseded()).expect("serialises");
        assert_eq!(
            plain,
            r#"{"handedBack":[],"requests":[],"watching":0,"superseded":true}"#
        );

        let waited = Report {
            wait: Some(Number::from(30)),
            ..Report::superseded()
        };
        assert_eq!(
            serde_json::to_string(&waited).expect("serialises"),
            r#"{"handedBack":[],"requests":[],"watching":0,"superseded":true,"wait":30}"#
        );
    }

    fn hand_back_input(item: &str, reference: i64) -> Input {
        Input {
            item: item.into(),
            kind: InputKind::HandBack,
            reference: Some(reference),
        }
    }

    /// A session with an answered decision, an action marked done by an agent and a deploy
    /// request, none of them reported yet.
    fn board_with_input() -> Board {
        board(json!({
            "version": 1,
            "seq": 9,
            "session": {"title": "S"},
            "items": {
                "pick": {
                    "kind": "decision", "status": "open",
                    "user": {"answer": "A", "at": "2026-12-15T10:00:00Z", "seq": 3},
                },
                "todo": {
                    "kind": "action", "status": "open",
                    "user": {"done": true, "by": "agent", "note": "did it", "at": "2026-12-15T10:00:00Z", "seq": 4},
                },
                "deploy-r-1": {
                    "kind": "deploy", "status": "open", "deployState": "requested",
                    "requestSeq": 5, "url": "https://github.com/o/r/pull/1",
                },
                "waiting": {"kind": "action", "status": "open"},
            },
            "deliveries": {},
        }))
    }

    #[test]
    fn a_watcher_that_asks_again_is_given_the_same_delivery_again() {
        let known = delivery(
            json!({"ref": 3, "count": 2, "watcher": "w1", "confirmed": false, "at": 500.0}),
        );

        let again = known
            .reported_to("w1", NOW, REDELIVER_AFTER)
            .expect("given again");

        assert_eq!(
            Value::Object(again.fields().clone()),
            json!({"ref": 3, "count": 2, "watcher": "w1", "confirmed": false, "at": NOW})
        );
    }

    #[test]
    fn a_report_to_a_watcher_that_never_ended_is_lost_and_given_at_once() {
        let known = delivery(
            json!({"ref": 3, "count": 1, "watcher": "w1", "confirmed": false, "at": 999.0}),
        );

        let lost = known.lost();
        assert_eq!(lost.count(), 0);
        assert_eq!(lost.outcome(), Some("lost"));

        let given = known
            .reported_to("w2", NOW, REDELIVER_AFTER)
            .expect("given at once");
        assert_eq!(
            Value::Object(given.fields().clone()),
            json!({"ref": 3, "count": 1, "watcher": "w2", "confirmed": false, "at": NOW})
        );
    }

    #[test]
    fn a_woken_session_is_not_given_the_input_again_before_the_delay() {
        let woken = delivery(json!({
            "ref": 3, "count": 1, "watcher": "w1", "confirmed": false, "at": 700.5, "outcome": "reported",
        }));

        assert_eq!(woken.reported_to("w2", 1000.4, REDELIVER_AFTER), None);
        let given = woken
            .reported_to("w2", 1000.5, REDELIVER_AFTER)
            .expect("due again");
        assert_eq!(given.count(), 2);
        assert_eq!(given.watcher(), Some("w2"));
        assert_eq!(given.outcome(), None);
    }

    #[test]
    fn a_woken_session_is_given_the_input_three_times_at_most() {
        let woken = |count: i64| {
            delivery(json!({
                "ref": 3, "count": count, "watcher": "w1", "confirmed": false, "at": 0.0, "outcome": "reported",
            }))
        };

        assert!(woken(2).reported_to("w2", NOW, REDELIVER_AFTER).is_some());
        assert_eq!(woken(3).reported_to("w2", NOW, REDELIVER_AFTER), None);
        assert_eq!(woken(3).reported_to("w2", 1.0e9, REDELIVER_AFTER), None);
    }

    #[test]
    fn an_input_due_is_counted_given_to_the_watcher_and_stamped() {
        let fresh = Delivery::fresh(&hand_back_input("a", 3));
        let given = fresh
            .reported_to("w1", NOW, REDELIVER_AFTER)
            .expect("given");
        assert_eq!(
            Value::Object(given.fields().clone()),
            json!({"ref": 3, "count": 1, "watcher": "w1", "confirmed": false, "at": NOW})
        );
        assert_eq!(keys(&given), ["ref", "count", "watcher", "confirmed", "at"]);

        let lost = delivery(json!({
            "ref": 3, "count": 0, "watcher": "w1", "outcome": "lost", "confirmed": false, "at": 999.0,
        }));
        let given = lost.reported_to("w2", NOW, REDELIVER_AFTER).expect("given");
        assert_eq!(keys(&given), ["ref", "count", "watcher", "confirmed", "at"]);
        assert_eq!(given.count(), 1);
    }

    #[test]
    fn a_report_gives_hand_backs_and_requests_and_counts_their_deliveries() {
        let mut board = board_with_input();

        let applied =
            report(&mut board, "s1", "w1", NOW, REDELIVER_AFTER).expect("well-formed items");

        assert!(applied.changed);
        assert_eq!(
            serde_json::to_string(&applied.value).expect("serializes"),
            concat!(
                r#"{"handedBack":[{"id":"pick","answer":"A"},"#,
                r#"{"id":"todo","done":true,"by":"agent","note":"did it"}],"#,
                r#""requests":[{"id":"deploy-r-1","url":"https://github.com/o/r/pull/1"}],"#,
                r#""watching":3}"#
            )
        );
        assert_eq!(
            stored(&board, "pick"),
            json!({"ref": 3, "count": 1, "watcher": "w1", "confirmed": false, "at": NOW})
        );
        assert_eq!(stored(&board, "todo")["count"], 1);
        assert_eq!(stored(&board, "deploy-r-1#request")["ref"], 5);
        let delivery_keys: Vec<_> = board.stored_deliveries().map(|(key, _)| key).collect();
        assert_eq!(delivery_keys, ["pick", "todo", "deploy-r-1#request"]);
    }

    #[test]
    fn report_events_name_the_input_and_come_requests_first() {
        let mut board = board_with_input();

        let events = report(&mut board, "s1", "w1", NOW, REDELIVER_AFTER)
            .expect("well-formed items")
            .events;

        let delivered = |item: &str, reference: i64, input: &str| {
            PendingEvent::new(
                "delivered",
                [
                    ("session", json!("s1")),
                    ("item", json!(item)),
                    ("ref", json!(reference)),
                    ("input", json!(input)),
                    ("watcher", json!("w1")),
                ],
            )
        };
        assert_eq!(
            events,
            [
                delivered("deploy-r-1", 5, "request"),
                delivered("pick", 3, "hand_back"),
                delivered("todo", 4, "hand_back"),
            ]
            .into_iter()
            .collect()
        );
    }

    #[test]
    fn the_same_watcher_asking_again_is_delivered_again() {
        let mut board = board_with_input();
        drop(report(&mut board, "s1", "w1", NOW, REDELIVER_AFTER).expect("well-formed items"));

        let again =
            report(&mut board, "s1", "w1", NOW + 1.0, REDELIVER_AFTER).expect("well-formed items");

        assert_eq!(
            names(&again.events),
            ["delivered_again", "delivered_again", "delivered_again"]
        );
        assert!(again.value.has_input());
        assert_eq!(
            stored(&board, "pick"),
            json!({"ref": 3, "count": 1, "watcher": "w1", "confirmed": false, "at": NOW + 1.0})
        );
    }

    #[test]
    fn a_session_woken_with_its_input_waits_for_the_redelivery_delay() {
        let mut board = board_with_input();
        drop(report(&mut board, "s1", "w1", NOW, REDELIVER_AFTER).expect("well-formed items"));
        assert!(settle_deliveries(&mut board, "w1", EndReason::HandedBack));

        let early = report(&mut board, "s1", "w2", NOW + 299.0, REDELIVER_AFTER)
            .expect("well-formed items");
        assert!(!early.changed);
        assert!(!early.value.has_input());
        assert!(early.events.is_empty());
        assert_eq!(early.value.watching, 3);

        let due = report(&mut board, "s1", "w2", NOW + 300.0, REDELIVER_AFTER)
            .expect("well-formed items");
        assert!(due.changed);
        assert_eq!(names(&due.events), ["delivered", "delivered", "delivered"]);
        assert_eq!(stored(&board, "pick")["count"], 2);
    }

    #[test]
    fn a_changed_ref_starts_a_fresh_delivery() {
        let mut board = board(json!({
            "session": {},
            "items": {"pick": {"kind": "decision", "status": "open", "user": {"answer": "B", "seq": 7}}},
            "deliveries": {"pick": {
                "ref": 3, "count": 3, "watcher": "w0", "confirmed": false, "at": NOW, "outcome": "reported",
            }},
        }));

        let applied =
            report(&mut board, "s1", "w1", NOW, REDELIVER_AFTER).expect("well-formed items");

        assert_eq!(names(&applied.events), ["delivered"]);
        assert_eq!(
            stored(&board, "pick"),
            json!({"ref": 7, "count": 1, "watcher": "w1", "confirmed": false, "at": NOW})
        );
    }

    #[test]
    fn watching_counts_items_waiting_for_the_user_and_one_for_a_deploy_hub() {
        let mut items = json!({
            "session": {"acceptsDeployRequests": false},
            "items": {
                "a": {"kind": "action", "status": "open"},
                "d": {"kind": "decision", "status": "blocked"},
                "closed": {"kind": "action", "status": "done"},
                "pr": {"kind": "pr", "status": "open"},
            },
        });
        let watching = |value: &Value| {
            report(&mut board(value.clone()), "s", "w", NOW, REDELIVER_AFTER)
                .expect("well-formed items")
                .value
                .watching
        };
        assert_eq!(watching(&items), 2);

        items["session"]["acceptsDeployRequests"] = json!(true);
        assert_eq!(watching(&items), 3);

        let idle_hub = json!({"session": {"acceptsDeployRequests": true}, "items": {}});
        assert_eq!(watching(&idle_hub), 1);
    }

    #[test]
    fn an_item_whose_hand_back_cannot_be_told_fails_the_report_and_leaves_the_board() {
        let mut board = board(json!({
            "session": {},
            "items": {
                "fine": {"kind": "action", "status": "open", "user": {"done": true, "seq": 1}},
                "odd": {"kind": "action", "status": "open", "user": "not an object"},
            },
        }));
        let before = board.clone();
        let malformed = MalformedItem("odd".into());

        let reported = report(&mut board, "s", "w", NOW, REDELIVER_AFTER);

        assert_eq!(reported.err(), Some(malformed.clone()));
        assert_eq!(board, before);
        assert_eq!(next_redelivery(&board, REDELIVER_AFTER), Err(malformed));
    }

    #[test]
    fn the_next_redelivery_is_the_earliest_of_the_woken_inputs_below_the_cap() {
        let mut board = board(json!({
            "session": {},
            "items": {
                "a": {"kind": "action", "status": "open", "user": {"done": true, "seq": 1}},
                "b": {"kind": "action", "status": "open", "user": {"done": true, "seq": 2}},
                "c": {"kind": "action", "status": "open", "user": {"done": true, "seq": 3}},
                "d": {"kind": "action", "status": "open", "user": {"done": true, "seq": 4}},
            },
            "deliveries": {
                "a": {"ref": 1, "count": 1, "watcher": "w", "confirmed": false, "at": 900.0, "outcome": "reported"},
                "b": {"ref": 2, "count": 2, "watcher": "w", "confirmed": false, "at": 800.0, "outcome": "reported"},
                "c": {"ref": 3, "count": 3, "watcher": "w", "confirmed": false, "at": 100.0, "outcome": "reported"},
                "d": {"ref": 4, "count": 1, "watcher": "w", "confirmed": false, "at": 50.0},
            },
        }));
        assert_eq!(
            next_redelivery(&board, REDELIVER_AFTER).expect("well-formed items"),
            Some(1100.0)
        );

        let none_woken = json!({"ref": 1, "count": 0, "watcher": null, "confirmed": false});
        board.set_delivery("a", delivery(none_woken.clone()));
        board.set_delivery("b", delivery(none_woken));
        assert_eq!(
            next_redelivery(&board, REDELIVER_AFTER).expect("well-formed items"),
            None
        );
    }

    /// A board whose deliveries were last given to `w1`, apart from one each that is settled
    /// already, was given to another watcher, or was taken off as lost.
    fn board_given_to_w1() -> Board {
        board(json!({
            "session": {},
            "items": {},
            "deliveries": {
                "a": {"ref": 1, "count": 1, "watcher": "w1", "confirmed": false, "at": 10.0},
                "b#request": {"ref": 2, "count": 2, "watcher": "w1", "confirmed": false, "at": 10.0},
                "settled": {"ref": 3, "count": 1, "watcher": "w1", "confirmed": false, "at": 5.0, "outcome": "reported"},
                "other": {"ref": 4, "count": 1, "watcher": "w2", "confirmed": false, "at": 10.0},
                "uncounted": {"ref": 5, "count": 0, "watcher": "w1", "confirmed": false, "outcome": "lost"},
            },
        }))
    }

    #[test]
    fn a_watcher_that_ended_by_reporting_settles_its_deliveries_as_reported() {
        for reason in [EndReason::HandedBack, EndReason::Requested] {
            let mut board = board_given_to_w1();
            let untouched = board.clone();

            assert!(settle_deliveries(&mut board, "w1", reason));

            assert_eq!(
                stored(&board, "a"),
                json!({"ref": 1, "count": 1, "watcher": "w1", "confirmed": false, "at": 10.0, "outcome": "reported"})
            );
            assert_eq!(stored(&board, "b#request")["outcome"], "reported");
            assert_eq!(stored(&board, "b#request")["count"], 2);
            for key in ["settled", "other", "uncounted"] {
                assert_eq!(stored(&board, key), stored(&untouched, key), "{key}");
            }
        }
    }

    #[test]
    fn a_watcher_that_ended_otherwise_settles_its_deliveries_as_lost() {
        for reason in [
            EndReason::NothingLeft,
            EndReason::Superseded,
            EndReason::Error,
            EndReason::Signal,
        ] {
            let mut board = board_given_to_w1();

            assert!(settle_deliveries(&mut board, "w1", reason));

            assert_eq!(
                stored(&board, "a"),
                json!({"ref": 1, "count": 0, "watcher": "w1", "confirmed": false, "at": 10.0, "outcome": "lost"})
            );
            assert_eq!(stored(&board, "b#request")["count"], 1);
            assert_eq!(stored(&board, "b#request")["outcome"], "lost");
        }
    }

    #[test]
    fn a_watcher_with_nothing_to_settle_leaves_the_board_unchanged() {
        let mut board = board_given_to_w1();
        let untouched = board.clone();
        assert!(!settle_deliveries(&mut board, "w3", EndReason::HandedBack));
        assert_eq!(board, untouched);
    }

    #[test]
    fn a_watchers_end_is_recorded_with_its_reason_and_detail() {
        let end =
            WatcherEnd::from_request(Some(&json!("error")), Some(&json!("boom"))).expect("valid");
        let mut board = board_given_to_w1();

        let applied = watcher_ended(Some(&mut board), "s1", "w1", &end);

        assert!(applied.changed);
        assert_eq!(stored(&board, "a")["outcome"], "lost");
        assert_eq!(
            applied.events,
            PendingEvent::new(
                "watcher_ended",
                [
                    ("session", json!("s1")),
                    ("watcher", json!("w1")),
                    ("reason", json!("error")),
                    ("detail", json!("boom")),
                ],
            )
            .into()
        );

        let without_board = watcher_ended(None, "s1", "w1", &end);
        assert!(!without_board.changed);
        assert_eq!(names(&without_board.events), ["watcher_ended"]);
    }

    #[test]
    fn a_watchers_detail_is_python_str_of_it_cut_to_500_characters() {
        let detail = |value: Option<Value>| {
            WatcherEnd::from_request(Some(&json!("signal")), value.as_ref())
                .expect("valid")
                .detail
        };
        assert_eq!(detail(None), "");
        assert_eq!(detail(Some(json!(null))), "");
        assert_eq!(detail(Some(json!(0))), "");
        assert_eq!(detail(Some(json!(42))), "42");
        assert_eq!(detail(Some(json!(true))), "True");
        assert_eq!(detail(Some(json!({"a": [1]}))), "{'a': [1]}");
        let long = "ż".repeat(DETAIL_MAX_CHARS + 10);
        assert_eq!(detail(Some(json!(long))), "ż".repeat(DETAIL_MAX_CHARS));
    }

    #[test]
    fn an_unknown_end_reason_is_refused() {
        for reason in EndReason::ALL {
            let end = WatcherEnd::from_request(Some(&json!(reason.as_str())), None);
            assert_eq!(end.map(|end| end.reason), Ok(reason));
        }
        for invalid in [
            None,
            Some(json!("finished")),
            Some(json!(1)),
            Some(json!(null)),
        ] {
            let error = WatcherEnd::from_request(invalid.as_ref(), None).expect_err("invalid");
            assert_eq!(
                error.to_string(),
                "reason must be one of handed_back, requested, nothing_left, superseded, error, signal"
            );
        }
    }

    #[test]
    fn a_hand_back_seen_by_a_watcher_is_confirmed_by_a_note() {
        let mut board = board_with_input();
        drop(report(&mut board, "s1", "w1", NOW, REDELIVER_AFTER).expect("well-formed items"));
        let held = hand_back_input("pick", 3);

        let applied = confirm(&mut board, "s1", &held, Some(&held));

        assert!(applied.changed);
        assert_eq!(stored(&board, "pick")["confirmed"], true);
        assert_eq!(
            applied.events,
            PendingEvent::new(
                "confirmed",
                [
                    ("session", json!("s1")),
                    ("item", json!("pick")),
                    ("ref", json!(3)),
                    ("input", json!("hand_back")),
                    ("deliveries", json!(1)),
                    ("seen", json!("watcher")),
                ],
            )
            .into()
        );
        let again = confirm(&mut board, "s1", &held, None);
        assert!(!again.changed);
        assert!(again.events.is_empty());
    }

    #[test]
    fn a_hand_back_shown_to_the_session_is_confirmed_by_a_note() {
        let mut board = board_with_input();
        board.set_delivery(
            "pick",
            delivery(
                json!({"ref": 3, "count": 0, "watcher": null, "confirmed": false, "shown": true}),
            ),
        );
        let held = hand_back_input("pick", 3);

        let applied = confirm(&mut board, "s1", &held, Some(&held));

        assert!(applied.changed);
        let event = applied.events.iter().next().expect("event");
        assert_eq!(event.fields()[4], ("deliveries", json!(0)));
        assert_eq!(event.fields()[5], ("seen", json!("show")));
    }

    #[test]
    fn a_hand_back_never_seen_is_confirmed_only_by_a_write_that_ends_it() {
        let mut board = board_with_input();
        let held = hand_back_input("pick", 3);

        let note = confirm(&mut board, "s1", &held, Some(&held));
        assert!(!note.changed);
        assert!(board.stored_delivery("pick").is_none());

        let closed = confirm(&mut board, "s1", &held, None);
        assert!(closed.changed);
        assert_eq!(
            stored(&board, "pick"),
            json!({"ref": 3, "count": 0, "watcher": null, "confirmed": true})
        );
        let event = closed.events.iter().next().expect("event");
        assert_eq!(event.fields()[5], ("seen", Value::Null));
    }

    #[test]
    fn a_deploy_request_is_confirmed_only_by_a_write_that_ends_it() {
        let mut board = board_with_input();
        drop(report(&mut board, "s1", "w1", NOW, REDELIVER_AFTER).expect("well-formed items"));
        let held = Input {
            item: "deploy-r-1".into(),
            kind: InputKind::Request,
            reference: Some(5),
        };

        assert!(!confirm(&mut board, "s1", &held, Some(&held)).changed);
        assert_eq!(stored(&board, "deploy-r-1#request")["confirmed"], false);

        let ended = confirm(&mut board, "s1", &held, None);
        assert!(ended.changed);
        assert_eq!(stored(&board, "deploy-r-1#request")["confirmed"], true);
        let event = ended.events.iter().next().expect("event");
        assert_eq!(event.fields()[3], ("input", json!("request")));
    }

    #[test]
    fn a_starting_watcher_takes_the_session_over() {
        let mut board = board(json!({"session": {}, "items": {}}));

        assert!(take_over(&mut board, "w1"));
        assert_eq!(board.watcher(), Some(&json!("w1")));
        assert_eq!(board.superseded(), Vec::<Value>::new());
        assert!(!take_over(&mut board, "w1"));

        assert!(take_over(&mut board, "w2"));
        assert_eq!(board.watcher(), Some(&json!("w2")));
        assert_eq!(board.superseded(), [json!("w1")]);
        assert!(is_superseded(&board, "w1"));
        assert!(!is_superseded(&board, "w2"));
    }

    #[test]
    fn a_session_remembers_its_last_20_superseded_watchers() {
        let mut board = board(json!({"session": {}, "items": {}}));
        for n in 0..=25 {
            assert!(take_over(&mut board, &format!("w{n}")));
        }

        let expected: Vec<Value> = (5..25).map(|n| json!(format!("w{n}"))).collect();
        assert_eq!(board.superseded(), expected);
        assert_eq!(board.superseded().len(), SUPERSEDED_KEPT);
        assert_eq!(board.watcher(), Some(&json!("w25")));
    }

    #[test]
    fn a_superseded_watcher_that_starts_again_does_not_take_the_session_back() {
        let mut board = board_with_input();
        assert!(take_over(&mut board, "w1"));
        assert!(take_over(&mut board, "w2"));

        assert!(!take_over(&mut board, "w1"));
        assert_eq!(board.watcher(), Some(&json!("w2")));

        let applied =
            claim(&mut board, "s1", "w1", NOW, REDELIVER_AFTER).expect("well-formed items");
        assert!(!applied.changed);
        assert!(applied.events.is_empty());
        assert_eq!(
            serde_json::to_string(&applied.value).expect("serializes"),
            r#"{"handedBack":[],"requests":[],"watching":0,"superseded":true}"#
        );
        assert_eq!(board.stored_deliveries().count(), 0);

        let current =
            claim(&mut board, "s1", "w2", NOW, REDELIVER_AFTER).expect("well-formed items");
        assert!(current.value.has_input());
        assert!(!current.value.superseded);
    }

    #[test]
    fn a_session_without_a_watcher_is_claimed_by_any() {
        let mut board = board_with_input();
        assert!(!is_superseded(&board, "w1"));
        let applied =
            claim(&mut board, "s1", "w1", NOW, REDELIVER_AFTER).expect("well-formed items");
        assert!(applied.changed);
        assert!(board.watcher().is_none());
    }

    #[test]
    fn a_watchers_start_names_its_process() {
        assert_eq!(
            watcher_started("s1", "w1", Some(&json!(42))),
            PendingEvent::new(
                "watcher_started",
                [
                    ("session", json!("s1")),
                    ("watcher", json!("w1")),
                    ("pid", json!(42)),
                ],
            )
        );
        assert_eq!(
            watcher_started("s1", "w1", None).fields()[2],
            ("pid", Value::Null)
        );
    }

    #[test]
    fn a_hand_back_is_stored_with_its_time_and_number_and_recorded() {
        let mut board = board(json!({
            "session": {},
            "items": {"todo": {"kind": "action", "status": "open", "user": {"done": false}, "title": "T"}},
        }));
        let given = object(json!({"done": true, "by": "agent", "note": "n"}));

        let applied = hand_back(&mut board, "s1", "todo", given, "2026-12-15T10:00:00Z", 12)
            .expect("item exists");

        assert!(applied.changed);
        let item = board.item("todo").expect("item");
        assert_eq!(
            Value::Object(item.fields().clone()),
            json!({
                "kind": "action", "status": "open",
                "user": {"done": true, "by": "agent", "note": "n", "at": "2026-12-15T10:00:00Z", "seq": 12},
                "title": "T",
            })
        );
        assert_eq!(
            applied.events,
            PendingEvent::new(
                "handed_back",
                [
                    ("session", json!("s1")),
                    ("item", json!("todo")),
                    ("ref", json!(12)),
                    ("kind", json!("action")),
                    ("by", json!("agent")),
                ],
            )
            .into()
        );
    }

    #[test]
    fn taking_a_hand_back_back_is_stored_but_not_recorded() {
        let mut board = board(json!({
            "session": {},
            "items": {"pick": {"kind": "decision", "status": "open"}},
        }));

        let applied = hand_back(
            &mut board,
            "s1",
            "pick",
            object(json!({"answer": ""})),
            "2026-12-15T10:00:00Z",
            3,
        )
        .expect("item exists");

        assert!(applied.changed);
        assert!(applied.events.is_empty());
        assert_eq!(
            board
                .item("pick")
                .expect("item")
                .user()
                .expect("user")
                .seq(),
            Some(3)
        );
        assert_eq!(
            hand_back(&mut board, "s1", "missing", Fields::new(), "t", 4),
            Err(NoSuchItem("missing".into()))
        );
    }

    #[test]
    fn an_input_may_be_unseen_until_a_watcher_or_show_had_it() {
        let after = Duration::from_secs(180);
        let never = || -> Duration { panic!("asked how long the session went unheard") };
        let unheard = |seconds| move || Duration::from_secs(seconds);

        assert!(delivery(json!({"count": 0})).may_be_unseen(after, never));
        assert!(!delivery(json!({"count": 0, "shown": true})).may_be_unseen(after, never));
        assert!(!delivery(json!({"count": 2})).may_be_unseen(after, never));

        let reported_once = delivery(json!({"count": 1}));
        assert!(!reported_once.may_be_unseen(after, unheard(179)));
        assert!(reported_once.may_be_unseen(after, unheard(180)));
        assert!(
            !delivery(json!({"count": 1, "shown": true})).may_be_unseen(after, unheard(999)),
            "shown wins over a silent watcher"
        );
        assert!(
            !delivery(json!({"count": 1, "outcome": "lost"})).may_be_unseen(after, unheard(999))
        );
    }

    #[test]
    fn a_reminder_names_the_input_like_every_other_event_about_one() {
        let input = Input {
            item: "pick".to_owned(),
            kind: InputKind::HandBack,
            reference: Some(7),
        };
        let event = reminded("s", &input);
        assert_eq!(event.name(), "reminded");
        assert_eq!(
            event.fields(),
            [
                ("session", json!("s")),
                ("item", json!("pick")),
                ("ref", json!(7)),
                ("input", json!("hand_back")),
            ]
        );
    }
}
