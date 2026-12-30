//! The lines that tell the accepted hub of the owner's presses, and how far each got.
//!
//! 1. A send is recorded before its first byte is written, so a line is not typed twice whatever
//!    stops in between. One that failed or stays unconfirmed is typed again only when the owner
//!    asks for it or another hub is accepted.
//! 2. The number in a line's mark comes from the caller, who takes it from the numbering of the
//!    hub's board, so that a line and an input of the board never have one mark.
//! 3. A line says fixed words, the parsed address and the id. That there is a note is said, and
//!    never what it says.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::DeployQueue;
use super::entry::Entry;
use super::facts::{HubFacts, Standing};
use super::hub::AcceptedHub;
use super::refusal::QueueRefusal;
use crate::delivery::{Applied, reference};
use crate::delivery_mark::mark;
use crate::events::{PendingEvent, PendingEvents};
use crate::time;
use crate::typed_delivery::{CONFIRMED_WITHIN, DEPLOY_REQUESTED, TypedState, deployment_text};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Requested,
    NoteChanged,
    GoOn,
    CalledOff,
    /// How many deployments a hub before this one left. It is about no single entry.
    Unfinished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Progress {
    Due,
    Sent,
    Failed,
    Confirmed,
}

/// A message for the hub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Line {
    pub kind: LineKind,
    /// When the press was made that it tells of.
    #[serde(with = "time::millis")]
    pub at: Timestamp,
    /// The number in its mark, once it was typed.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<i64>,
    /// The session it was typed into, whose id is the other part of the mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) sid: Option<String>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) sent_at: Option<Timestamp>,
    pub(super) progress: Progress,
}

impl Line {
    pub(super) const fn due(kind: LineKind, at: Timestamp) -> Self {
        Self {
            kind,
            at,
            reference: None,
            sid: None,
            sent_at: None,
            progress: Progress::Due,
        }
    }

    pub(super) fn is_due(&self) -> bool {
        self.progress == Progress::Due
    }

    pub(super) fn is_confirmed(&self) -> bool {
        self.progress == Progress::Confirmed
    }

    /// How far it got at `now`, or `None` while it is due.
    pub(super) fn typed_state(&self, now: Timestamp) -> Option<TypedState> {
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
    pub(super) fn is_unconfirmed(&self, now: Timestamp) -> bool {
        matches!(
            self.typed_state(now),
            Some(TypedState::Failed | TypedState::Unconfirmed)
        )
    }

    pub(super) fn confirm(&mut self) {
        self.progress = Progress::Confirmed;
    }

    /// Makes it due for the session `sid`. It keeps its mark in the session it was typed into,
    /// where the mark can still come back.
    fn make_due(&mut self, sid: Option<&str>) {
        self.progress = Progress::Due;
        self.sent_at = None;
        if sid.is_none() || self.sid.as_deref() != sid {
            self.sid = None;
            self.reference = None;
        }
    }

    /// Makes it due for a hub that replaces the one it was typed into, unless that one had it.
    pub(super) fn hand_over(&mut self) {
        if !self.is_confirmed() {
            self.make_due(None);
        }
    }

    fn is_typed_as(&self, sid: &str, reference: i64) -> bool {
        self.progress == Progress::Sent
            && self.reference == Some(reference)
            && self.sid.as_deref() == Some(sid)
    }

    fn is_marked_by(&self, marks: &[String]) -> bool {
        !self.is_confirmed()
            && self
                .sid
                .as_deref()
                .zip(self.reference)
                .is_some_and(|(sid, reference)| marks.contains(&mark(sid, reference)))
    }

    pub(super) fn event(&self, name: &'static str, entry: Option<&str>) -> PendingEvent {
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

/// A line that is to be typed into the accepted hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueLine {
    /// The entry it is about, if it is about one.
    pub entry: Option<String>,
    pub kind: LineKind,
    /// The number it was typed under before, which it is typed under again.
    pub reference: Option<i64>,
    text: String,
}

impl DueLine {
    fn of_entry(entry: &Entry, line: &Line, hub: &AcceptedHub) -> Self {
        let with_note;
        let what = match line.kind {
            LineKind::Requested if entry.note.is_some() => {
                with_note = format!("{DEPLOY_REQUESTED}, with a note");
                &with_note
            }
            LineKind::Requested => DEPLOY_REQUESTED,
            LineKind::NoteChanged => "note changed",
            LineKind::GoOn => "go on",
            LineKind::CalledOff => "called off",
            LineKind::Unfinished => "left unfinished",
        };
        Self {
            entry: Some(entry.id.clone()),
            kind: line.kind,
            reference: line
                .reference
                .filter(|_| line.sid.as_deref() == Some(hub.sid.as_str())),
            text: deployment_text(what, &entry.url, &entry.id),
        }
    }

    /// The message to type into the session `sid`, with the delivery mark at its end. `reference`
    /// is the line's own if it has one, else a new number of the session's board.
    #[must_use]
    pub fn message(&self, sid: &str, reference: i64) -> String {
        format!("{} {}", self.text, mark(sid, reference))
    }
}

impl DeployQueue {
    /// What is to be typed into the accepted hub, in this order: that there are deployments a hub
    /// before it left, then each press of the owner in the order they were made. Nothing is due
    /// while the hub is paused, is not running or has not declared itself, and nothing of an entry
    /// whose note it does not read.
    #[must_use]
    pub fn due(&self, hub: &HubFacts<'_>) -> Vec<DueLine> {
        if hub.standing == Standing::Running {
            self.due_once_running()
        } else {
            Vec::new()
        }
    }

    fn due_once_running(&self) -> Vec<DueLine> {
        let Some(hub) = self.hub.as_ref().filter(|hub| hub.declared) else {
            return Vec::new();
        };
        let mut lines: Vec<(&Entry, &Line)> = self
            .entries
            .iter()
            .filter(|entry| !self.is_unread(entry))
            .flat_map(|entry| entry.lines.iter().map(move |line| (entry, line)))
            .filter(|(_, line)| line.is_due())
            .collect();
        lines.sort_by_key(|(entry, line)| (line.at, entry.order));
        self.due_unfinished(hub)
            .into_iter()
            .chain(
                lines
                    .into_iter()
                    .map(|(entry, line)| DueLine::of_entry(entry, line, hub)),
            )
            .collect()
    }

    fn due_unfinished(&self, hub: &AcceptedHub) -> Option<DueLine> {
        let line = hub.unfinished.as_ref().filter(|line| line.is_due())?;
        let left = self.left_unfinished();
        (left > 0).then(|| DueLine {
            entry: None,
            kind: LineKind::Unfinished,
            reference: line
                .reference
                .filter(|_| line.sid.as_deref() == Some(hub.sid.as_str())),
            text: format!("Board: deployments left unfinished: {left}"),
        })
    }

    /// How many entries a hub was told of that are not finished. One whose request is still to be
    /// typed has a line of its own.
    pub(super) fn left_unfinished(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| {
                !entry.state.is_finished() && entry.is_taken() && !self.is_unread(entry)
            })
            .count()
    }

    /// Records that `line` is sent under `reference` at `at`, as `typed_sent`. The queue is
    /// unchanged, and nothing may be sent, when the line is not due any more.
    pub fn record_sent(&mut self, line: &DueLine, reference: i64, at: Timestamp) -> Applied {
        if !self.due_once_running().contains(line) {
            return Applied::unchanged(());
        }
        let sid = self.hub.as_ref().map(|hub| hub.sid.clone());
        self.change_line(line, "typed_sent", Line::is_due, |sent| {
            sent.progress = Progress::Sent;
            sent.reference = Some(reference);
            sent.sid = sid;
            sent.sent_at = Some(at);
        })
    }

    /// Records that sending `line` into the session `sid` under `reference` failed, as
    /// `typed_failed`. The queue is unchanged unless the line stands as sent and unconfirmed: its
    /// mark may have come back all the same.
    pub fn record_failed(&mut self, line: &DueLine, sid: &str, reference: i64) -> Applied {
        self.change_line(
            line,
            "typed_failed",
            |known| known.is_typed_as(sid, reference),
            |failed| failed.progress = Progress::Failed,
        )
    }

    /// Changes the line of the kind and entry of `line` that `is_it` finds.
    fn change_line(
        &mut self,
        line: &DueLine,
        event: &'static str,
        is_it: impl Fn(&Line) -> bool,
        change: impl FnOnce(&mut Line),
    ) -> Applied {
        let found = self.all_lines_mut().find(|(entry, known)| {
            entry.as_deref() == line.entry.as_deref() && known.kind == line.kind && is_it(known)
        });
        let Some((entry, known)) = found else {
            return Applied::unchanged(());
        };
        change(known);
        Applied::changed(known.event(event, entry.as_deref()))
    }

    /// Confirms the lines whose mark is among `marks`, which a prompt of a session held, however
    /// late. Each is recorded as `confirmed`.
    pub fn confirm_by_marks(&mut self, marks: &[String]) -> Applied {
        let events: PendingEvents = self
            .all_lines_mut()
            .filter(|(_, line)| line.is_marked_by(marks))
            .map(|(entry, line)| {
                line.confirm();
                line.event("confirmed", entry.as_deref())
            })
            .collect();
        Applied {
            value: (),
            changed: !events.is_empty(),
            events,
        }
    }

    /// Makes the lines of an entry that failed or stayed unconfirmed due again. Each is recorded
    /// as `sent_again`.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] when there is no such line, or no such entry that is not finished.
    pub fn resend(&mut self, id: &str, now: Timestamp) -> Result<Applied, QueueRefusal> {
        let position = self.open_position(id)?;
        let hub = self.hub.as_ref().map(|hub| hub.sid.as_str());
        let events: PendingEvents = self.entries[position]
            .lines
            .iter_mut()
            .filter(|line| line.is_unconfirmed(now))
            .map(|line| {
                let event = line.event("sent_again", Some(id));
                line.make_due(hub);
                event
            })
            .collect();
        if events.is_empty() {
            return Err(QueueRefusal::NothingToSendAgain(id.to_owned()));
        }
        Ok(Applied {
            value: (),
            changed: true,
            events,
        })
    }

    /// Every line with the id of its entry, that of the hub itself included.
    fn all_lines_mut(&mut self) -> impl Iterator<Item = (Option<String>, &mut Line)> {
        let of_hub = self
            .hub
            .as_mut()
            .and_then(|hub| hub.unfinished.as_mut())
            .map(|line| (None, line));
        let of_entries = self.entries.iter_mut().flat_map(|entry| {
            let id = entry.id.clone();
            entry
                .lines
                .iter_mut()
                .map(move |line| (Some(id.clone()), line))
        });
        of_hub.into_iter().chain(of_entries)
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{
        ENDED, HUB, Hub, ID, OTHER_PULL, PAUSED, PULL, RUNNING, accept, at, queue_with_hub,
        request, send_all,
    };
    use super::super::{EntryState, HubFacts};
    use super::*;
    use crate::deployments::RowState;

    fn kinds(queue: &DeployQueue) -> Vec<LineKind> {
        queue.due(&RUNNING).iter().map(|line| line.kind).collect()
    }

    #[test]
    fn the_lines_say_fixed_words_the_address_and_the_id_and_end_in_their_mark() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, Some("secret words"), at(1));
        request(&mut queue, OTHER_PULL, None, at(2));
        assert_eq!(
            send_all(&mut queue, 11, at(3)),
            [
                format!(
                    "Board: deploy requested, with a note: {PULL} (deployment {ID}) {}",
                    mark(HUB, 11)
                ),
                format!(
                    "Board: deploy requested: {OTHER_PULL} (deployment deploy-example-org-depot-7) {}",
                    mark(HUB, 12)
                ),
            ]
        );

        assert!(queue.set_note(ID, None, at(4)).unwrap().changed);
        assert!(queue.hold(ID, "production", at(5)).unwrap().changed);
        assert!(queue.go_on(ID, at(6)).unwrap().changed);
        assert_eq!(
            send_all(&mut queue, 13, at(7)),
            [
                format!(
                    "Board: note changed: {PULL} (deployment {ID}) {}",
                    mark(HUB, 13)
                ),
                format!("Board: go on: {PULL} (deployment {ID}) {}", mark(HUB, 14)),
            ]
        );

        assert!(queue.hold(ID, "the last gate", at(8)).unwrap().changed);
        assert!(queue.call_off(ID, &RUNNING, at(9)).unwrap().changed);
        assert_eq!(
            send_all(&mut queue, 15, at(10)),
            [format!(
                "Board: called off: {PULL} (deployment {ID}) {}",
                mark(HUB, 15)
            )]
        );
    }

    #[test]
    fn lines_are_due_in_the_order_of_the_presses() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        send_all(&mut queue, 1, at(1));
        assert!(queue.hold(ID, "production", at(2)).unwrap().changed);
        request(&mut queue, OTHER_PULL, None, at(3));
        assert!(queue.go_on(ID, at(4)).unwrap().changed);
        assert!(queue.set_note(ID, Some("slowly"), at(5)).unwrap().changed);
        assert_eq!(
            kinds(&queue),
            [LineKind::Requested, LineKind::GoOn, LineKind::NoteChanged]
        );
    }

    #[test]
    fn nothing_is_due_while_the_hub_cannot_take_it() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        let keyless = HubFacts {
            standing: Standing::Keyless,
            ..HubFacts::default()
        };
        for hub in [PAUSED, ENDED, keyless] {
            assert_eq!(queue.due(&hub).len(), 0);
        }
        assert_eq!(kinds(&queue), [LineKind::Requested]);

        assert!(queue.accept_started("fresh", at(2)).changed);
        assert_eq!(kinds(&queue), [], "it did not declare itself yet");
        assert!(queue.declare("fresh", true, at(3)).changed);
        assert_eq!(kinds(&queue), [LineKind::Requested]);
    }

    #[test]
    fn a_line_is_typed_once_and_again_only_when_the_owner_asks() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        let line = queue.due(&RUNNING).remove(0);
        assert!(queue.record_sent(&line, 5, at(2)).changed);
        assert!(!queue.record_sent(&line, 6, at(2)).changed);
        assert_eq!(queue.due(&RUNNING).len(), 0);

        assert_eq!(
            queue.resend(ID, at(31)),
            Err(QueueRefusal::NothingToSendAgain(ID.to_owned())),
            "it may still be on its way"
        );
        assert!(queue.resend(ID, at(32)).unwrap().changed);
        let again = queue.due(&RUNNING).remove(0);
        assert_eq!(again.reference, Some(5), "it keeps its mark");

        assert!(queue.record_sent(&again, 5, at(33)).changed);
        assert!(queue.confirm_by_marks(&[mark(HUB, 5)]).changed);
        assert!(!queue.confirm_by_marks(&[mark(HUB, 5)]).changed);
        assert!(queue.resend(ID, at(99)).is_err());
    }

    #[test]
    fn a_late_mark_confirms_a_line_that_failed_or_waits_to_be_sent_again() {
        for resent in [false, true] {
            let mut queue = queue_with_hub(Hub::ReadsNotes);
            request(&mut queue, PULL, None, at(1));
            let line = queue.due(&RUNNING).remove(0);
            assert!(queue.record_sent(&line, 5, at(2)).changed);
            assert!(!queue.record_failed(&line, HUB, 6).changed);
            assert!(queue.record_failed(&line, HUB, 5).changed);
            if resent {
                assert!(queue.resend(ID, at(3)).unwrap().changed);
            }
            assert!(queue.confirm_by_marks(&[mark(HUB, 5)]).changed);
            assert!(!queue.record_failed(&line, HUB, 5).changed);
            assert_eq!(queue.due(&RUNNING).len(), 0);
        }
    }

    #[test]
    fn a_line_that_changed_since_it_was_listed_is_not_sent() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        let line = queue.due(&RUNNING).remove(0);
        assert!(queue.set_note(ID, Some("wait"), at(2)).unwrap().changed);
        assert!(!queue.record_sent(&line, 5, at(3)).changed);
    }

    #[test]
    fn a_fresh_hub_is_told_first_how_many_deployments_were_left() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        send_all(&mut queue, 1, at(1));
        assert!(queue.confirm_by_marks(&[mark(HUB, 1)]).changed);
        assert!(
            queue
                .set_state(ID, RowState::Deploying, None, at(2))
                .unwrap()
                .changed
        );
        request(&mut queue, OTHER_PULL, None, at(3));
        assert!(queue.hub_ended(HUB, at(4)).changed);
        accept(&mut queue, "fresh", Hub::ReadsNotes, at(5));

        let due = queue.due(&RUNNING);
        assert_eq!(
            due[0].message("fresh", 8),
            format!("Board: deployments left unfinished: 1 {}", mark("fresh", 8))
        );
        assert_eq!(due[1].kind, LineKind::Requested);
        assert_eq!(due.len(), 2);
        assert!(queue.record_sent(&due[0], 8, at(6)).changed);
        assert!(queue.confirm_by_marks(&[mark("fresh", 8)]).changed);
        assert_eq!(kinds(&queue), [LineKind::Requested]);
    }

    #[test]
    fn a_hub_with_nothing_left_to_it_is_told_nothing_of_it() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        send_all(&mut queue, 1, at(1));
        assert_eq!(queue.entry(ID).unwrap().state, EntryState::Requested);
        assert_eq!(queue.due(&RUNNING).len(), 0);
    }

    #[test]
    fn a_line_the_replaced_hub_did_not_confirm_goes_to_the_new_one_under_a_new_mark() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        send_all(&mut queue, 1, at(1));
        accept(&mut queue, "other", Hub::ReadsNotes, at(2));
        let due = queue.due(&RUNNING);
        assert_eq!(due.len(), 1);
        assert_eq!((due[0].kind, due[0].reference), (LineKind::Requested, None));
        assert!(!queue.confirm_by_marks(&[mark(HUB, 1)]).changed);
    }

    #[test]
    fn a_hub_under_a_new_session_id_loses_nothing() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        send_all(&mut queue, 1, at(1));
        request(&mut queue, OTHER_PULL, None, at(2));
        assert!(queue.move_hub(HUB, "moved").changed);
        assert!(!queue.move_hub(HUB, "moved").changed);
        assert_eq!(kinds(&queue), [LineKind::Requested]);

        assert!(queue.resend(ID, at(40)).unwrap().changed);
        assert!(
            queue
                .due(&RUNNING)
                .iter()
                .all(|line| line.reference.is_none())
        );
    }
}
