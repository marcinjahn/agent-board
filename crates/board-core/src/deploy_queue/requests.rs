//! What the owner does with the queue.

use std::collections::BTreeSet;

use jiff::{SignedDuration, Timestamp};

use super::entry::{DeployNote, Entry, EntryState, Requester, Signal};
use super::facts::HubFacts;
use super::lines::{Line, LineKind};
use super::refusal::{MAX_NOTE_CHARS, QueueRefusal};
use super::{DeployQueue, entry_event};
use crate::delivery::Applied;
use crate::deploy::{DEPLOY_OVER, taken_pull};
use crate::deployments::{Address, DeploymentError, RowState};
use crate::events::PendingEvents;

/// How long a finished entry is kept.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(30 * 24);

/// A request to deploy a pull request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeployRequest<'a> {
    pub url: Option<&'a str>,
    pub title: Option<&'a str>,
    /// The deploy note. An empty one counts as none.
    pub note: Option<&'a str>,
    /// The session that offered the pull request.
    pub offered_by: Option<&'a str>,
}

/// What became of a request, or of what the hub added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    New,
    /// The entry the address had is used for a new round.
    Renewed,
    /// The hub took over an entry the owner requested.
    TakenOver,
    /// The entry is not finished and stays as it is.
    UnderWay,
    /// The entry stays as it is.
    AlreadyDeployed,
}

/// The entry of an address, and what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub id: String,
    pub outcome: Outcome,
}

/// How an entry was called off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalledOff {
    /// No hub had it, so it is gone.
    Removed,
    /// It ended as cancelled.
    Cancelled,
    /// The hub that works on it is told, and ends it itself.
    HubTold,
}

impl DeployQueue {
    /// Requests the deployment of a pull request. One that failed or was cancelled is requested
    /// anew in its entry; one that is under way or done changes nothing. A request is recorded as
    /// `deploy_queued`.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] unless `url` is that of a pull request of one of the `owners`,
    /// for a note that is too long, and when the id belongs to another address.
    pub fn request(
        &mut self,
        request: &DeployRequest<'_>,
        owners: &BTreeSet<String>,
        at: Timestamp,
    ) -> Result<Applied<Placed>, QueueRefusal> {
        let address = Address::PullRequest(taken_pull(request.url, owners)?);
        let note = checked_note(request.note, at)?;
        let (position, outcome) = match self.position_of(&address) {
            Some(position) => match self.entries[position].state {
                EntryState::Taken(RowState::Succeeded) => {
                    return Ok(self.unchanged(position, Outcome::AlreadyDeployed));
                }
                state if DEPLOY_OVER.contains(&state.as_str()) => {
                    self.start_round(position, EntryState::Requested, Requester::Owner, at);
                    (position, Outcome::Renewed)
                }
                _ => return Ok(self.unchanged(position, Outcome::UnderWay)),
            },
            None => (
                self.put_new(&address, EntryState::Requested, Requester::Owner, at)?,
                Outcome::New,
            ),
        };
        let entry = &mut self.entries[position];
        entry.note = note;
        entry.offered_by = request.offered_by.map(str::to_owned);
        entry.set_title(request.title);
        entry.add_line(LineKind::Requested, at);
        Ok(self.placed(position, outcome, at))
    }

    /// Changes the deploy note of an entry that is not finished, or removes it. It is recorded as
    /// `deploy_note_changed`, without the note.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] for a note that is too long, for one of an entry that a hub has
    /// which does not read notes, and for an entry that is finished or called off.
    pub fn set_note(
        &mut self,
        id: &str,
        note: Option<&str>,
        at: Timestamp,
    ) -> Result<Applied, QueueRefusal> {
        let position = self.open_position(id)?;
        let note = checked_note(note, at)?;
        let ignores_notes = self.hub_ignores_notes();
        let entry = &mut self.entries[position];
        if entry.is_called_off() {
            return Err(QueueRefusal::CalledOff(id.to_owned()));
        }
        let text = |note: &Option<DeployNote>| note.as_ref().map(|note| note.text.clone());
        if text(&entry.note) == text(&note) {
            return Ok(Applied::unchanged(()));
        }
        let is_taken = entry.is_taken();
        if ignores_notes && is_taken && note.is_some() {
            return Err(QueueRefusal::NoteUnread);
        }
        entry.note = note;
        if is_taken && !ignores_notes {
            entry.add_line(LineKind::NoteChanged, at);
        }
        let is_untold = is_taken && !entry.lines.iter().any(Line::is_due);
        if ignores_notes && is_untold {
            // Nothing of the entry was typed into this hub because of the note that is gone now.
            self.tell_of_unfinished(at);
        }
        Ok(self.changed(position, "deploy_note_changed", at))
    }

    /// Lets the hub go on with an entry it holds. It is recorded as `deploy_signal`.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] when the entry is not held.
    pub fn go_on(&mut self, id: &str, at: Timestamp) -> Result<Applied, QueueRefusal> {
        let position = self.open_position(id)?;
        let entry = &mut self.entries[position];
        let hold = entry
            .hold
            .take()
            .ok_or_else(|| QueueRefusal::NotHeld(id.to_owned()))?;
        entry.signals.push(Signal {
            at,
            before: hold.before,
        });
        let state = if entry.runs.is_empty() {
            RowState::Queued
        } else {
            RowState::Deploying
        };
        entry.set_state(EntryState::Taken(state), at);
        entry.add_line(LineKind::GoOn, at);
        Ok(self.changed(position, "deploy_signal", at))
    }

    /// Calls an entry off, or gives up one that failed. A living hub that has it is told and ends
    /// it; in every other case it ends at once. It is recorded as `deploy_called_off`.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] when the entry is finished, or a living hub works on it and does
    /// not wait for the owner.
    pub fn call_off(
        &mut self,
        id: &str,
        hub: &HubFacts<'_>,
        at: Timestamp,
    ) -> Result<Applied<CalledOff>, QueueRefusal> {
        let position = self.open_position(id)?;
        let lives = self.has_living_hub(hub);
        let entry = &self.entries[position];
        if lives && entry.is_called_off() {
            return Ok(Applied::unchanged(CalledOff::HubTold));
        }
        if lives && !entry.awaits_owner() {
            return Err(QueueRefusal::UnderWay(id.to_owned()));
        }
        let event = entry_event("deploy_called_off", entry);
        let is_told = lives
            && entry.is_taken()
            && !self.is_unread(entry)
            && self.hub.as_ref().is_some_and(|hub| hub.declared);
        let called_off = if !entry.is_taken() {
            self.entries.remove(position);
            CalledOff::Removed
        } else if is_told {
            let entry = &mut self.entries[position];
            entry.drop_due_lines(|_| true);
            entry.hold = None;
            entry.question = None;
            entry.lines.push(Line::due(LineKind::CalledOff, at));
            self.touch(position, at);
            CalledOff::HubTold
        } else {
            self.cancel(position, at);
            CalledOff::Cancelled
        };
        Ok(Applied {
            value: called_off,
            changed: true,
            events: event.into(),
        })
    }

    /// Drops the entries that finished more than 30 days before `now`.
    pub fn drop_old(&mut self, now: Timestamp) -> Applied {
        let before = self.entries.len();
        self.entries.retain(|entry| {
            entry
                .finished_at
                .is_none_or(|finished| now.duration_since(finished) <= KEPT_FOR)
        });
        Applied {
            value: (),
            changed: self.entries.len() != before,
            events: PendingEvents::new(),
        }
    }

    pub(super) fn cancel(&mut self, position: usize, at: Timestamp) {
        self.entries[position].set_state(EntryState::Taken(RowState::Cancelled), at);
        self.touch(position, at);
    }

    /// Adds an entry at the end of the queue and returns its position.
    pub(super) fn put_new(
        &mut self,
        address: &Address,
        state: EntryState,
        requested_by: Requester,
        at: Timestamp,
    ) -> Result<usize, QueueRefusal> {
        let id = address.entry_id();
        // One that was carried over has the id of a board's row, which can read like this one.
        if self.has_id(&id) {
            return Err(DeploymentError::IdTaken(id).into());
        }
        let mut entry = Entry::new(id, address, state, requested_by, at);
        entry.order = self.next_order();
        self.entries.push(entry);
        Ok(self.entries.len() - 1)
    }

    pub(super) fn has_id(&self, id: &str) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.id.eq_ignore_ascii_case(id))
    }

    /// Starts a new round of an entry at the end of the queue, with nothing of the one before but
    /// the title and who offered it.
    pub(super) fn start_round(
        &mut self,
        position: usize,
        state: EntryState,
        requested_by: Requester,
        at: Timestamp,
    ) {
        let order = self.next_order();
        let entry = &mut self.entries[position];
        entry.order = order;
        entry.state = state;
        entry.state_since = at;
        entry.requested_by = requested_by;
        entry.requested_at = at;
        entry.finished_at = None;
        entry.note = None;
        entry.hold = None;
        entry.signals.clear();
        entry.runs.clear();
        entry.hub_note = None;
        entry.question = None;
        entry.lines.clear();
    }

    pub(super) fn placed(
        &mut self,
        position: usize,
        outcome: Outcome,
        at: Timestamp,
    ) -> Applied<Placed> {
        let Applied {
            changed, events, ..
        } = self.changed(position, "deploy_queued", at);
        Applied {
            value: Placed {
                id: self.entries[position].id.clone(),
                outcome,
            },
            changed,
            events,
        }
    }

    pub(super) fn unchanged(&self, position: usize, outcome: Outcome) -> Applied<Placed> {
        Applied::unchanged(Placed {
            id: self.entries[position].id.clone(),
            outcome,
        })
    }

    /// Notes that the entry at `position` changed, which the event `name` tells of.
    pub(super) fn changed(
        &mut self,
        position: usize,
        name: &'static str,
        at: Timestamp,
    ) -> Applied {
        self.touch(position, at);
        Applied::changed(entry_event(name, &self.entries[position]))
    }
}

impl Entry {
    /// Whether nothing goes on with it until the owner or a hub acts, so it can be called off
    /// beside a living hub.
    pub(super) fn awaits_owner(&self) -> bool {
        self.hold.is_some()
            || matches!(
                self.state,
                EntryState::Requested | EntryState::Taken(RowState::Failed)
            )
    }

    /// Sets the title if one is given. An empty one counts as none.
    pub(super) fn set_title(&mut self, title: Option<&str>) {
        if let Some(title) = title.filter(|title| !title.is_empty()) {
            self.title = Some(title.to_owned());
        }
    }
}

fn checked_note(note: Option<&str>, at: Timestamp) -> Result<Option<DeployNote>, QueueRefusal> {
    let Some(text) = note.filter(|text| !text.trim().is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > MAX_NOTE_CHARS {
        return Err(QueueRefusal::NoteTooLong);
    }
    Ok(Some(DeployNote {
        text: text.to_owned(),
        at,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::ShownKind;
    use super::super::test_support::{
        ENDED, HUB, Hub, ID, OTHER_PULL, PULL, RUN, RUNNING, accept, at, owners, queue_with_hub,
        request, send_all,
    };
    use super::*;
    use crate::deployments::{RunReport, RunState};

    fn place(
        queue: &mut DeployQueue,
        note: Option<&str>,
        when: Timestamp,
    ) -> Result<Outcome, QueueRefusal> {
        let request = DeployRequest {
            url: Some(PULL),
            note,
            ..DeployRequest::default()
        };
        let applied = queue.request(&request, &owners(), when)?;
        assert_eq!(applied.changed, !applied.events.is_empty());
        Ok(applied.value.outcome)
    }

    fn set(queue: &mut DeployQueue, state: RowState, when: Timestamp) {
        assert!(queue.set_state(ID, state, None, when).unwrap().changed);
    }

    #[test]
    fn a_request_is_put_at_the_end_of_the_queue() {
        let mut queue = DeployQueue::default();
        request(&mut queue, OTHER_PULL, None, at(1));
        let asked = DeployRequest {
            url: Some("https://github.com/example-org/shop/pull/42/files"),
            title: Some("Add a basket"),
            note: Some("  as typed "),
            offered_by: Some("worker"),
        };
        let applied = queue.request(&asked, &owners(), at(2)).unwrap();
        assert_eq!(
            applied.value,
            Placed {
                id: ID.to_owned(),
                outcome: Outcome::New
            }
        );
        let event = applied.events.iter().next().unwrap();
        assert_eq!(event.name(), "deploy_queued");
        assert_eq!(event.fields(), [("item", ID.into()), ("url", PULL.into())]);

        let entry = queue.entry(ID).unwrap();
        assert_eq!((entry.order, entry.number), (2, Some(42)));
        assert_eq!(entry.url, PULL);
        assert_eq!(entry.title.as_deref(), Some("Add a basket"));
        assert_eq!(entry.offered_by.as_deref(), Some("worker"));
        assert_eq!(entry.note.as_ref().unwrap().text, "  as typed ");
        assert_eq!(entry.state, EntryState::Requested);
        assert_eq!(entry.requested_by, Requester::Owner);
    }

    #[test]
    fn repositories_of_one_name_have_entries_of_their_own() {
        let mut queue = DeployQueue::default();
        let owners = BTreeSet::from(["example-org".to_owned(), "other-org".to_owned()]);
        for url in [PULL, "https://github.com/other-org/shop/pull/42"] {
            let asked = DeployRequest {
                url: Some(url),
                ..DeployRequest::default()
            };
            let placed = queue.request(&asked, &owners, at(1)).unwrap().value;
            assert_eq!(placed.outcome, Outcome::New);
        }
        assert_eq!(queue.entries().len(), 2);
    }

    #[test]
    fn a_request_that_is_not_taken_changes_nothing() {
        let mut queue = DeployQueue::default();
        let long = "x".repeat(MAX_NOTE_CHARS + 1);
        for (url, note, status) in [
            (None, None, 400),
            (Some(RUN), None, 400),
            (Some("https://github.com/stranger/shop/pull/42"), None, 403),
            (Some(PULL), Some(long.as_str()), 400),
        ] {
            let asked = DeployRequest {
                url,
                note,
                ..DeployRequest::default()
            };
            let refusal = queue.request(&asked, &owners(), at(1)).unwrap_err();
            assert_eq!(refusal.status(), status, "{refusal}");
        }
        assert_eq!(queue, DeployQueue::default());
        assert_eq!(
            place(&mut queue, Some(&"ż".repeat(MAX_NOTE_CHARS)), at(1)),
            Ok(Outcome::New)
        );
    }

    #[test]
    fn a_request_under_way_or_done_stays_as_it_is() {
        for (state, outcome) in [
            (RowState::Queued, Outcome::UnderWay),
            (RowState::NeedsYou, Outcome::UnderWay),
            (RowState::Succeeded, Outcome::AlreadyDeployed),
        ] {
            let mut queue = queue_with_hub(Hub::ReadsNotes);
            assert_eq!(place(&mut queue, None, at(1)), Ok(Outcome::New));
            assert_eq!(place(&mut queue, None, at(2)), Ok(Outcome::UnderWay));
            set(&mut queue, state, at(3));
            let before = queue.clone();
            assert_eq!(place(&mut queue, Some("again"), at(4)), Ok(outcome));
            assert_eq!(queue, before);
        }
    }

    #[test]
    fn a_failed_or_cancelled_deployment_is_requested_anew_in_its_entry() {
        for state in [RowState::Failed, RowState::Cancelled] {
            let mut queue = queue_with_hub(Hub::ReadsNotes);
            place(&mut queue, Some("first"), at(1)).unwrap();
            request(&mut queue, OTHER_PULL, None, at(1));
            assert!(queue.hold(ID, "production", at(2)).unwrap().changed);
            assert!(queue.go_on(ID, at(3)).unwrap().changed);
            let run = RunReport {
                url: RUN,
                state: RunState::Failed,
                label: None,
                stage: None,
            };
            assert!(queue.report_run(ID, &run, at(4)).unwrap().changed);
            assert!(
                queue
                    .set_state(ID, state, Some("a test broke"), at(5))
                    .unwrap()
                    .changed
            );

            assert_eq!(place(&mut queue, None, at(6)), Ok(Outcome::Renewed));
            assert_eq!(queue.entries().len(), 2);
            let entry = queue.entry(ID).unwrap();
            assert_eq!(
                (entry.state, entry.order, entry.requested_at),
                (EntryState::Requested, 3, at(6))
            );
            assert_eq!(
                (&entry.note, &entry.hold, &entry.hub_note, entry.finished_at),
                (&None, &None, &None, None)
            );
            assert!(entry.signals.is_empty() && entry.runs.is_empty());
            assert_eq!(entry.lines, [Line::due(LineKind::Requested, at(6))]);
        }
    }

    #[test]
    fn a_note_changes_until_the_deployment_is_finished() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, Some("first"), at(1));
        assert!(!queue.set_note(ID, Some("first"), at(2)).unwrap().changed);
        let applied = queue.set_note(ID, Some("second"), at(3)).unwrap();
        assert_eq!(applied.events.iter().next().unwrap().fields().len(), 2);
        let entry = queue.entry(ID).unwrap();
        assert_eq!(entry.lines.len(), 1, "the request is still to be typed");
        assert_eq!(entry.note.as_ref().unwrap().at, at(3));

        send_all(&mut queue, 1, at(4));
        assert!(queue.set_note(ID, Some("third"), at(5)).unwrap().changed);
        assert!(queue.set_note(ID, Some(" "), at(6)).unwrap().changed);
        let entry = queue.entry(ID).unwrap();
        assert_eq!(entry.note, None);
        assert_eq!(entry.lines[1..], [Line::due(LineKind::NoteChanged, at(6))]);

        set(&mut queue, RowState::Succeeded, at(7));
        assert_eq!(
            queue.set_note(ID, Some("late"), at(8)),
            Err(QueueRefusal::Finished(ID.to_owned()))
        );
        assert_eq!(
            queue
                .set_note("deploy-none", None, at(8))
                .unwrap_err()
                .status(),
            404
        );
    }

    #[test]
    fn a_hub_that_does_not_read_notes_is_not_told_of_a_request_with_one() {
        let mut queue = queue_with_hub(Hub::IgnoresNotes);
        request(&mut queue, PULL, Some("wait"), at(1));
        assert_eq!(queue.due(&RUNNING).len(), 0);
        assert!(
            queue
                .set_note(ID, Some("wait more"), at(2))
                .unwrap()
                .changed
        );
        assert_eq!(queue.due(&RUNNING).len(), 0);
        assert!(queue.set_note(ID, None, at(3)).unwrap().changed);
        assert_eq!(queue.due(&RUNNING).len(), 1);
    }

    #[test]
    fn a_note_is_not_taken_for_an_entry_such_a_hub_already_has() {
        let mut queue = queue_with_hub(Hub::IgnoresNotes);
        request(&mut queue, PULL, None, at(1));
        send_all(&mut queue, 1, at(1));
        let before = queue.clone();
        let refusal = queue.set_note(ID, Some("wait"), at(2)).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            "This hub does not read notes. Deploy without the note, or start a hub whose skill reads them."
        );
        assert_eq!(queue, before);
    }

    #[test]
    fn such_a_hub_gets_the_lines_of_an_older_entry_once_its_note_is_gone() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, Some("wait"), at(1));
        send_all(&mut queue, 1, at(1));
        assert!(
            queue
                .set_note(ID, Some("wait more"), at(2))
                .unwrap()
                .changed
        );
        set(&mut queue, RowState::Deploying, at(3));
        accept(&mut queue, "other", Hub::IgnoresNotes, at(4));
        assert_eq!(queue.due(&RUNNING).len(), 0);

        assert!(queue.set_note(ID, None, at(5)).unwrap().changed);
        let due = queue.due(&RUNNING);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].kind, ShownKind::Press(LineKind::Unfinished));
    }

    #[test]
    fn each_press_of_go_on_is_kept_as_a_signal() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        assert_eq!(
            queue.go_on(ID, at(2)),
            Err(QueueRefusal::NotHeld(ID.to_owned()))
        );
        assert!(queue.hold(ID, "production", at(2)).unwrap().changed);
        assert!(queue.go_on(ID, at(3)).unwrap().changed);
        let entry = queue.entry(ID).unwrap();
        assert_eq!(entry.state, EntryState::Taken(RowState::Queued));
        assert_eq!(entry.hold, None);

        assert!(queue.hold(ID, "the last gate", at(4)).unwrap().changed);
        assert!(queue.go_on(ID, at(5)).unwrap().changed);
        let signals = &queue.entry(ID).unwrap().signals;
        assert_eq!(
            signals
                .iter()
                .map(|signal| (signal.at, signal.before.as_str()))
                .collect::<Vec<_>>(),
            [(at(3), "production"), (at(5), "the last gate")]
        );
        assert!(queue.go_on(ID, at(6)).is_err());
    }

    #[test]
    fn a_request_no_hub_took_is_gone_when_it_is_called_off() {
        for hub in [RUNNING, ENDED] {
            let mut queue = queue_with_hub(Hub::ReadsNotes);
            request(&mut queue, PULL, None, at(1));
            let applied = queue.call_off(ID, &hub, at(2)).unwrap();
            assert_eq!(applied.value, CalledOff::Removed);
            assert_eq!(queue.entries(), []);
        }
    }

    #[test]
    fn a_living_hub_that_has_the_entry_is_told_that_it_is_called_off() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        send_all(&mut queue, 1, at(1));
        set(&mut queue, RowState::Deploying, at(2));
        assert_eq!(
            queue.call_off(ID, &RUNNING, at(3)),
            Err(QueueRefusal::UnderWay(ID.to_owned()))
        );
        assert!(queue.hold(ID, "production", at(4)).unwrap().changed);
        let applied = queue.call_off(ID, &RUNNING, at(5)).unwrap();
        assert_eq!(applied.value, CalledOff::HubTold);
        assert!(!queue.call_off(ID, &RUNNING, at(6)).unwrap().changed);
        assert_eq!(
            queue.hold(ID, "production", at(6)),
            Err(QueueRefusal::CalledOff(ID.to_owned()))
        );
        assert_eq!(
            queue.set_note(ID, Some("late"), at(6)),
            Err(QueueRefusal::CalledOff(ID.to_owned()))
        );
        set(&mut queue, RowState::Cancelled, at(7));
        assert_eq!(queue.due(&RUNNING).len(), 0);
    }

    #[test]
    fn a_failed_deployment_is_given_up() {
        for (hub, called_off) in [(RUNNING, CalledOff::HubTold), (ENDED, CalledOff::Cancelled)] {
            let mut queue = queue_with_hub(Hub::ReadsNotes);
            request(&mut queue, PULL, None, at(1));
            set(&mut queue, RowState::Failed, at(2));
            assert_eq!(queue.call_off(ID, &hub, at(3)).unwrap().value, called_off);
        }
    }

    #[test]
    fn without_a_living_hub_an_entry_ends_at_once() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        set(&mut queue, RowState::Deploying, at(2));
        assert!(queue.hub_ended(HUB, at(3)).changed);
        let applied = queue.call_off(ID, &ENDED, at(4)).unwrap();
        assert_eq!(applied.value, CalledOff::Cancelled);
        let entry = queue.entry(ID).unwrap();
        assert_eq!(entry.state, EntryState::Taken(RowState::Cancelled));
        assert_eq!(entry.finished_at, Some(at(4)));
        assert_eq!(
            queue.call_off(ID, &ENDED, at(5)),
            Err(QueueRefusal::Finished(ID.to_owned()))
        );
    }

    #[test]
    fn a_finished_entry_is_dropped_after_thirty_days() {
        const DAY: i64 = 24 * 60 * 60;
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        request(&mut queue, OTHER_PULL, None, at(1));
        set(&mut queue, RowState::Succeeded, at(2));
        assert!(!queue.drop_old(at(2 + 30 * DAY)).changed);
        assert!(queue.drop_old(at(3 + 30 * DAY)).changed);
        let left: Vec<&str> = queue
            .entries()
            .iter()
            .map(|entry| entry.url.as_str())
            .collect();
        assert_eq!(left, [OTHER_PULL], "one that is not finished stays");
    }
}
