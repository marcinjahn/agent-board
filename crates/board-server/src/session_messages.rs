//! The messages the user wrote in the message boxes of the sessions, how far each got, and which is
//! to be typed next.
//!
//! They are kept in memory alone: a message is never written to disk, and none is known after a
//! restart of the server. A message is typed at most once, since it is recorded as sent before its
//! first byte is written, and its text is dropped then.
//!
//! Every change is made under the board-write lock, so that a message is ordered against the
//! answers the board holds. The lock in here only makes the type shareable.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

use board_core::delivery_mark::message_mark;
use board_core::events::{PendingEvent, PendingEvents};
use board_core::typed_delivery::{CONFIRMED_WITHIN, TypedState, user_message};
use jiff::Timestamp;
use serde::Serialize;

use crate::resumed_starts::random_word;

/// The most messages kept of one session, and so the most that may wait to be typed.
const KEPT_MAX: usize = 20;

/// What a message is known by: the last part of its delivery mark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct MessageId(String);

impl MessageId {
    /// An id nobody can guess, so that no other text holds the mark of the message.
    pub fn random() -> Result<Self, getrandom::Error> {
        random_word().map(|word| Self(format!("m{word}")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A message that was not typed yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unsent {
    pub id: MessageId,
    /// The number of the last write to the board when the message was accepted. An answer given
    /// before the message has none greater.
    pub accepted_after: i64,
}

/// A message as the API shows it, which is never with its text.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ShownMessage {
    id: MessageId,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

struct SessionMessage {
    id: MessageId,
    mark: String,
    accepted_after: i64,
    progress: Progress,
}

enum Progress {
    /// Waits to be typed as `typed`.
    Unsent {
        typed: String,
    },
    Sent {
        at: Timestamp,
    },
    Failed {
        reason: String,
    },
    Delivered,
}

impl SessionMessage {
    const fn is_unsent(&self) -> bool {
        matches!(self.progress, Progress::Unsent { .. })
    }

    fn shown(&self, now: Timestamp) -> ShownMessage {
        let (state, error) = match &self.progress {
            Progress::Unsent { .. } => (TypedState::Sending, None),
            Progress::Sent { at } if now.duration_since(*at).unsigned_abs() < CONFIRMED_WITHIN => {
                (TypedState::Sending, None)
            }
            Progress::Sent { .. } => (TypedState::Unconfirmed, None),
            Progress::Failed { reason } => (TypedState::Failed, Some(reason.clone())),
            Progress::Delivered => (TypedState::Delivered, None),
        };
        ShownMessage {
            id: self.id.clone(),
            state: state.as_str(),
            error,
        }
    }

    fn event(&self, name: &'static str, sid: &str) -> PendingEvent {
        PendingEvent::new(
            name,
            [
                ("session", sid.into()),
                ("message", self.id.as_str().into()),
            ],
        )
    }

    fn fail(&mut self, sid: &str, reason: String) -> PendingEvent {
        self.progress = Progress::Failed { reason };
        self.event("typed_failed", sid)
    }
}

/// The last messages of every session, oldest first.
#[derive(Default)]
pub(crate) struct SessionMessages {
    by_session: Mutex<HashMap<String, VecDeque<SessionMessage>>>,
}

impl SessionMessages {
    /// Whether the session can be given one more message: one that waits to be typed is never
    /// dropped for a newer one.
    pub fn has_room(&self, sid: &str) -> bool {
        self.lock()
            .get(sid)
            .is_none_or(|messages| unsent(messages).count() < KEPT_MAX)
    }

    /// Queues the message `text`, for which there must be [room](Self::has_room), and drops the
    /// oldest that is not waiting once there are too many.
    pub fn accept(&self, sid: &str, id: MessageId, text: &str, accepted_after: i64) {
        let mark = message_mark(sid, id.as_str());
        let mut sessions = self.lock();
        let messages = sessions.entry(sid.to_owned()).or_default();
        messages.push_back(SessionMessage {
            progress: Progress::Unsent {
                typed: user_message(text, &mark),
            },
            id,
            mark,
            accepted_after,
        });
        if messages.len() > KEPT_MAX
            && let Some(oldest) = messages.iter().position(|message| !message.is_unsent())
        {
            messages.remove(oldest);
        }
    }

    /// The message to type next, if any waits.
    pub fn next_unsent(&self, sid: &str) -> Option<Unsent> {
        self.lock()
            .get(sid)
            .and_then(|messages| unsent(messages).next())
            .map(|message| Unsent {
                id: message.id.clone(),
                accepted_after: message.accepted_after,
            })
    }

    /// Records that the message is sent at `now` and gives what is to be typed, `None` unless it
    /// still waits.
    pub fn take(
        &self,
        sid: &str,
        id: &MessageId,
        now: Timestamp,
    ) -> Option<(String, PendingEvents)> {
        self.change(sid, id, |message| {
            if !message.is_unsent() {
                return None;
            }
            let sent = Progress::Sent { at: now };
            let Progress::Unsent { typed } = std::mem::replace(&mut message.progress, sent) else {
                return None;
            };
            Some((typed, message.event("typed_sent", sid).into()))
        })
    }

    /// Records that the message could not be typed, unless its mark came back all the same.
    pub fn fail(&self, sid: &str, id: &MessageId, reason: String) -> PendingEvents {
        self.change(sid, id, |message| {
            matches!(
                message.progress,
                Progress::Unsent { .. } | Progress::Sent { .. }
            )
            .then(|| message.fail(sid, reason).into())
        })
        .unwrap_or_default()
    }

    /// Records that no message that still waits can be typed any more.
    pub fn fail_unsent(&self, sid: &str, reason: &str) -> PendingEvents {
        self.change_all(sid, |message| {
            message
                .is_unsent()
                .then(|| message.fail(sid, reason.to_owned()))
        })
    }

    /// Records that the messages whose mark is among `marks`, which a prompt of the session held,
    /// arrived: however late, and even if one seemed to fail.
    pub fn confirm(&self, sid: &str, marks: &[String]) -> PendingEvents {
        self.change_all(sid, |message| {
            let is_new = matches!(
                message.progress,
                Progress::Sent { .. } | Progress::Failed { .. }
            );
            (is_new && marks.contains(&message.mark)).then(|| {
                message.progress = Progress::Delivered;
                message.event("confirmed", sid)
            })
        })
    }

    /// The messages of the session as they stand at `now`.
    pub fn shown(&self, sid: &str, now: Timestamp) -> Vec<ShownMessage> {
        self.lock()
            .get(sid)
            .into_iter()
            .flatten()
            .map(|message| message.shown(now))
            .collect()
    }

    /// Moves the messages of a session to the id its board goes on under.
    pub fn hand_over(&self, from: &str, to: &str) {
        let mut sessions = self.lock();
        if let Some(messages) = sessions.remove(from) {
            sessions.insert(to.to_owned(), messages);
        }
    }

    pub fn forget(&self, sid: &str) {
        self.lock().remove(sid);
    }

    fn change<R>(
        &self,
        sid: &str,
        id: &MessageId,
        change: impl FnOnce(&mut SessionMessage) -> Option<R>,
    ) -> Option<R> {
        self.lock()
            .get_mut(sid)?
            .iter_mut()
            .find(|message| message.id == *id)
            .and_then(change)
    }

    fn change_all(
        &self,
        sid: &str,
        change: impl FnMut(&mut SessionMessage) -> Option<PendingEvent>,
    ) -> PendingEvents {
        let mut events = PendingEvents::new();
        for event in self
            .lock()
            .get_mut(sid)
            .into_iter()
            .flatten()
            .filter_map(change)
        {
            events.push(event);
        }
        events
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, VecDeque<SessionMessage>>> {
        // No change leaves a message half made.
        self.by_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn unsent(messages: &VecDeque<SessionMessage>) -> impl Iterator<Item = &SessionMessage> {
    messages.iter().filter(|message| message.is_unsent())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use board_core::delivery_mark::find;
    use serde_json::{Value, json};

    use super::*;

    const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn accepted(messages: &SessionMessages, text: &str) -> MessageId {
        let id = MessageId::random().unwrap();
        assert!(messages.has_room(SID));
        messages.accept(SID, id.clone(), text, 7);
        id
    }

    fn take(messages: &SessionMessages, id: &MessageId) -> String {
        take_at(messages, id, NOW)
    }

    fn take_at(messages: &SessionMessages, id: &MessageId, now: Timestamp) -> String {
        messages.take(SID, id, now).expect("it waits").0
    }

    fn states(messages: &SessionMessages, now: Timestamp) -> Vec<&'static str> {
        let shown = messages.shown(SID, now);
        shown.into_iter().map(|message| message.state).collect()
    }

    fn told(events: &PendingEvents) -> Vec<(&'static str, Value)> {
        events
            .iter()
            .map(|event| (event.name(), json!(event.fields())))
            .collect()
    }

    fn of(name: &'static str, id: &MessageId) -> Vec<(&'static str, Value)> {
        vec![(name, json!([["session", SID], ["message", id.as_str()]]))]
    }

    #[test]
    fn a_message_is_taken_once_and_its_events_name_only_the_session_and_the_id() {
        let messages = SessionMessages::default();
        let id = accepted(&messages, "made-up words");
        assert_eq!(states(&messages, NOW), ["sending"]);

        let (typed, sent) = messages.take(SID, &id, NOW).unwrap();

        let mark = message_mark(SID, id.as_str());
        assert!(typed.contains("made-up words"));
        assert_eq!(find(&typed), std::slice::from_ref(&mark));
        assert_eq!(told(&sent), of("typed_sent", &id));
        assert!(messages.take(SID, &id, NOW).is_none());
        assert_eq!(messages.next_unsent(SID), None);
        assert_eq!(told(&messages.confirm(SID, &[mark])), of("confirmed", &id));
    }

    #[test]
    fn a_message_is_sending_until_the_time_after_its_send_is_over() {
        let messages = SessionMessages::default();
        let id = accepted(&messages, "one");
        let much_later = NOW + Duration::from_secs(600);
        assert_eq!(states(&messages, much_later), ["sending"]);

        take_at(&messages, &id, much_later);

        let just_before = much_later + CONFIRMED_WITHIN - Duration::from_millis(1);
        assert_eq!(states(&messages, just_before), ["sending"]);
        assert_eq!(
            states(&messages, much_later + CONFIRMED_WITHIN),
            ["unconfirmed"]
        );
    }

    #[test]
    fn a_late_mark_makes_a_failed_and_an_unconfirmed_message_delivered() {
        let messages = SessionMessages::default();
        let (failed, unconfirmed) = (accepted(&messages, "one"), accepted(&messages, "two"));
        take(&messages, &failed);
        take(&messages, &unconfirmed);
        let events = messages.fail(SID, &failed, "it broke".to_owned());
        assert_eq!(told(&events), of("typed_failed", &failed));
        let later = NOW + CONFIRMED_WITHIN;
        assert_eq!(
            json!(messages.shown(SID, later)),
            json!([
                {"id": failed.as_str(), "state": "failed", "error": "it broke"},
                {"id": unconfirmed.as_str(), "state": "unconfirmed"},
            ])
        );

        let marks = [&failed, &unconfirmed].map(|id| message_mark(SID, id.as_str()));
        assert_eq!(messages.confirm(SID, &marks).iter().count(), 2);

        assert_eq!(states(&messages, later), ["delivered", "delivered"]);
        assert!(messages.confirm(SID, &marks).is_empty());
        assert!(messages.fail(SID, &failed, "again".to_owned()).is_empty());
        assert_eq!(states(&messages, later), ["delivered", "delivered"]);
    }

    #[test]
    fn a_mark_of_another_message_or_of_one_that_waits_confirms_nothing() {
        let messages = SessionMessages::default();
        let sent = accepted(&messages, "one");
        let waiting = accepted(&messages, "two");
        take(&messages, &sent);

        let marks = [
            message_mark(SID, waiting.as_str()),
            message_mark(SID, "m0"),
            "[[board:7d1f2c3e-7]]".to_owned(),
        ];

        assert!(messages.confirm(SID, &marks).is_empty());
        assert_eq!(states(&messages, NOW), ["sending", "sending"]);
    }

    #[test]
    fn only_what_still_waits_fails_with_the_end_of_the_session() {
        let messages = SessionMessages::default();
        let sent = accepted(&messages, "one");
        let waiting = accepted(&messages, "two");
        take(&messages, &sent);

        let events = messages.fail_unsent(SID, "it ended");

        assert_eq!(told(&events), of("typed_failed", &waiting));
        assert_eq!(states(&messages, NOW), ["sending", "failed"]);
    }

    #[test]
    fn twenty_messages_may_wait_and_no_more() {
        let messages = SessionMessages::default();
        let ids: Vec<MessageId> = (0..KEPT_MAX)
            .map(|number| accepted(&messages, &number.to_string()))
            .collect();
        assert!(!messages.has_room(SID));
        assert!(messages.has_room("another"));

        take(&messages, &ids[0]);

        assert!(messages.has_room(SID));
        assert_eq!(messages.next_unsent(SID).unwrap().id, ids[1]);
    }

    #[test]
    fn the_oldest_message_that_does_not_wait_goes_first_past_the_limit() {
        let messages = SessionMessages::default();
        let mut ids: Vec<MessageId> = (0..KEPT_MAX)
            .map(|number| accepted(&messages, &number.to_string()))
            .collect();
        for id in [&ids[2], &ids[4]] {
            take(&messages, id);
        }

        ids.push(accepted(&messages, "one more"));

        ids.remove(2);
        let kept: Vec<MessageId> = messages
            .shown(SID, NOW)
            .into_iter()
            .map(|message| message.id)
            .collect();
        assert_eq!(kept, ids);
    }

    #[test]
    fn messages_go_with_their_session_and_can_move_to_another_id() {
        let messages = SessionMessages::default();
        let id = accepted(&messages, "one");
        take(&messages, &id);

        messages.hand_over(SID, "another");

        assert_eq!(messages.shown(SID, NOW), []);
        assert_eq!(messages.shown("another", NOW).len(), 1);
        messages.forget("another");
        assert_eq!(messages.shown("another", NOW), []);
    }
}
