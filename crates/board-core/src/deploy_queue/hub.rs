//! Which session is the hub, and what the hub writes.
//!
//! What the hub writes is taken from the accepted hub alone. The caller asks
//! [`DeployQueue::check_hub`] first; the operations do not know who calls.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::DeployQueue;
use super::entry::{Entry, EntryState, Hold, Question, Requester};
use super::facts::HubFacts;
use super::lines::{Line, LineKind};
use super::refusal::QueueRefusal;
use super::requests::{Outcome, Placed};
use crate::delivery::Applied;
use crate::deployments::{Address, DeploymentError, RowState, RunReport, report_run};
use crate::events::{PendingEvent, PendingEvents};
use crate::time;

/// The session that deploys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcceptedHub {
    pub sid: String,
    pub reads_notes: bool,
    /// Whether it said that it is the hub. One the board started is accepted before it does, and
    /// is typed nothing until then.
    pub declared: bool,
    #[serde(with = "time::millis")]
    pub since: Timestamp,
    /// The line that tells it of the deployments another hub left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) unfinished: Option<Line>,
}

/// A session that says it is the hub and is not accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Declaration {
    pub sid: String,
    pub reads_notes: bool,
    #[serde(with = "time::millis")]
    pub since: Timestamp,
}

/// Where a session stands that said it is the hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Declared {
    Accepted,
    /// The owner has to accept it first.
    Waits,
}

impl DeployQueue {
    /// Notes that a session says it is the hub, and whether it reads deploy notes.
    pub fn declare(&mut self, sid: &str, reads_notes: bool, at: Timestamp) -> Applied<Declared> {
        let Some(hub) = self.hub.as_mut().filter(|hub| hub.sid == sid) else {
            return self.declare_waiting(sid, reads_notes, at);
        };
        let is_first = !hub.declared;
        let changed = is_first || hub.reads_notes != reads_notes;
        hub.declared = true;
        hub.reads_notes = reads_notes;
        self.drop_unread_note_lines();
        if is_first {
            self.tell_of_unfinished(at);
        }
        Applied {
            value: Declared::Accepted,
            changed,
            events: PendingEvents::new(),
        }
    }

    fn declare_waiting(
        &mut self,
        sid: &str,
        reads_notes: bool,
        at: Timestamp,
    ) -> Applied<Declared> {
        let known = self.declared.iter_mut().find(|known| known.sid == sid);
        let changed = known
            .as_ref()
            .is_none_or(|known| known.reads_notes != reads_notes);
        if let Some(known) = known {
            known.reads_notes = reads_notes;
        } else {
            self.declared.push(Declaration {
                sid: sid.to_owned(),
                reads_notes,
                since: at,
            });
        }
        Applied {
            value: Declared::Waits,
            changed,
            events: PendingEvents::new(),
        }
    }

    /// Makes a session that says it is the hub the accepted one, in the place of any other. It is
    /// recorded as `deploy_hub_accepted`.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal::NotDeclared`] for a session that did not say so.
    pub fn accept(&mut self, sid: &str, at: Timestamp) -> Result<Applied, QueueRefusal> {
        if self.is_hub(sid) {
            return Ok(Applied::unchanged(()));
        }
        if self.declared.iter().any(|known| known.sid == sid) {
            Ok(self.replace_hub(sid, at))
        } else {
            Err(QueueRefusal::NotDeclared(sid.to_owned()))
        }
    }

    /// Accepts the session the board started as the hub, which need not have declared itself yet.
    pub fn accept_started(&mut self, sid: &str, at: Timestamp) -> Applied {
        if self.is_hub(sid) {
            Applied::unchanged(())
        } else {
            self.replace_hub(sid, at)
        }
    }

    fn replace_hub(&mut self, sid: &str, at: Timestamp) -> Applied {
        self.end_called_off(at);
        for line in self.entries.iter_mut().flat_map(|entry| &mut entry.lines) {
            line.hand_over();
        }
        let declaration = self.take_declaration(sid);
        self.hub = Some(AcceptedHub {
            sid: sid.to_owned(),
            reads_notes: declaration.as_ref().is_some_and(|said| said.reads_notes),
            declared: declaration.is_some(),
            since: at,
            unfinished: None,
        });
        self.last_hub = Some(sid.to_owned());
        if declaration.is_some() {
            self.drop_unread_note_lines();
            self.tell_of_unfinished(at);
        }
        Applied::changed(PendingEvent::new(
            "deploy_hub_accepted",
            [("session", Value::from(sid))],
        ))
    }

    fn take_declaration(&mut self, sid: &str) -> Option<Declaration> {
        let position = self.declared.iter().position(|known| known.sid == sid)?;
        Some(self.declared.remove(position))
    }

    /// The hub goes on under a new session id. A line it was typed before keeps the mark it has.
    pub fn move_hub(&mut self, from: &str, to: &str) -> Applied {
        let known = self
            .hub
            .iter_mut()
            .map(|hub| &mut hub.sid)
            .chain(&mut self.last_hub)
            .chain(self.declared.iter_mut().map(|known| &mut known.sid))
            .filter(|sid| sid.as_str() == from);
        let mut changed = false;
        for sid in known {
            to.clone_into(sid);
            changed = true;
        }
        Applied {
            value: (),
            changed,
            events: PendingEvents::new(),
        }
    }

    /// Notes that a session ended. If it was the hub, the entries stay for the next one, but for
    /// those that were called off: nobody else is to end them.
    pub fn hub_ended(&mut self, sid: &str, at: Timestamp) -> Applied {
        let was_declared = self.take_declaration(sid).is_some();
        let was_hub = self.is_hub(sid);
        if was_hub {
            self.end_called_off(at);
            self.hub = None;
        }
        Applied {
            value: (),
            changed: was_hub || was_declared,
            events: PendingEvents::new(),
        }
    }

    fn end_called_off(&mut self, at: Timestamp) {
        for position in 0..self.entries.len() {
            let entry = &self.entries[position];
            if !entry.state.is_finished() && entry.is_called_off() {
                self.cancel(position, at);
            }
        }
    }

    fn drop_unread_note_lines(&mut self) {
        if self.hub_ignores_notes() {
            for entry in &mut self.entries {
                entry.drop_due_lines(|kind| kind == LineKind::NoteChanged);
            }
        }
    }

    /// Lets the hub be told of the deployments that were left to it, if there are any.
    pub(super) fn tell_of_unfinished(&mut self, at: Timestamp) {
        let left = self.left_unfinished();
        if let Some(hub) = &mut self.hub {
            hub.unfinished = (left > 0).then(|| Line::due(LineKind::Unfinished, at));
        }
    }

    #[must_use]
    pub fn is_hub(&self, sid: &str) -> bool {
        self.hub.as_ref().is_some_and(|hub| hub.sid == sid)
    }

    pub(super) const fn has_living_hub(&self, facts: &HubFacts<'_>) -> bool {
        self.hub.is_some() && facts.is_usable()
    }

    /// # Errors
    ///
    /// Returns [`QueueRefusal::NotTheHub`] for any session but the accepted hub.
    pub fn check_hub(&self, sid: &str) -> Result<(), QueueRefusal> {
        if self.is_hub(sid) {
            Ok(())
        } else {
            Err(QueueRefusal::NotTheHub)
        }
    }

    /// Adds the pull request or workflow run at `url` as `queued`. An entry the owner requested is
    /// taken over, a finished one starts a new round, and any other stays as it is. An empty
    /// `title` counts as none. What is added is recorded as `deploy_queued`.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] for any other address, when the id belongs to another address, and
    /// for a request with a note when the hub does not read notes.
    pub fn add(
        &mut self,
        url: &str,
        title: Option<&str>,
        at: Timestamp,
    ) -> Result<Applied<Placed>, QueueRefusal> {
        const QUEUED: EntryState = EntryState::Taken(RowState::Queued);
        let address = Address::from_url(url).ok_or(DeploymentError::NotDeployable)?;
        let mut events = PendingEvents::new();
        let (position, outcome) = match self.position_of(&address) {
            None => (
                self.put_new(&address, QUEUED, Requester::Hub, at)?,
                Outcome::New,
            ),
            Some(position) if self.entries[position].state == EntryState::Requested => {
                self.check_takeable(position)?;
                events = self.entries[position].take(at);
                (position, Outcome::TakenOver)
            }
            Some(position) if self.entries[position].state.is_finished() => {
                self.start_round(position, QUEUED, Requester::Hub, at);
                (position, Outcome::Renewed)
            }
            Some(position) => return Ok(self.unchanged(position, Outcome::UnderWay)),
        };
        self.entries[position].set_title(title);
        let placed = self.placed(position, outcome, at);
        events.extend(placed.events);
        Ok(Applied { events, ..placed })
    }

    /// Sets how far a deployment is, and the hub's note on it if one is given: an empty one removes
    /// it. Any state but `needs_you` lifts a hold.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] when there is no such entry, and for a request with a note when the
    /// hub does not read notes.
    pub fn set_state(
        &mut self,
        id: &str,
        state: RowState,
        hub_note: Option<&str>,
        at: Timestamp,
    ) -> Result<Applied, QueueRefusal> {
        self.write(id, at, |entry| {
            entry.set_state(EntryState::Taken(state), at);
            if let Some(text) = hub_note {
                entry.set_hub_note(text);
            }
            Ok(())
        })
    }

    /// Sets the hub's note on a deployment. An empty one removes it.
    ///
    /// # Errors
    ///
    /// Those of [`set_state`](Self::set_state).
    pub fn set_hub_note(
        &mut self,
        id: &str,
        text: &str,
        at: Timestamp,
    ) -> Result<Applied, QueueRefusal> {
        self.write(id, at, |entry| {
            entry.set_hub_note(text);
            Ok(())
        })
    }

    /// Adds a workflow run to a deployment, or updates the one of the same address.
    ///
    /// # Errors
    ///
    /// Those of [`set_state`](Self::set_state), and [`DeploymentError::NotARun`] for another
    /// address.
    pub fn report_run(
        &mut self,
        id: &str,
        report: &RunReport<'_>,
        at: Timestamp,
    ) -> Result<Applied, QueueRefusal> {
        self.write(id, at, |entry| Ok(report_run(&mut entry.runs, report)?))
    }

    /// Holds a deployment before something, until the owner lets the hub go on. The same words
    /// again change nothing. It is recorded as `deploy_held`.
    ///
    /// # Errors
    ///
    /// Those of [`set_state`](Self::set_state), and for an entry that is finished or called off.
    pub fn hold(&mut self, id: &str, before: &str, at: Timestamp) -> Result<Applied, QueueRefusal> {
        let before = before.trim();
        if before.is_empty() {
            return Err(QueueRefusal::NoHoldWords);
        }
        let position = self.open_position(id)?;
        let entry = &self.entries[position];
        if entry.is_called_off() {
            return Err(QueueRefusal::CalledOff(id.to_owned()));
        }
        if entry
            .hold
            .as_ref()
            .is_some_and(|hold| hold.before == before)
        {
            return Ok(Applied::unchanged(()));
        }
        self.check_takeable(position)?;
        let entry = &mut self.entries[position];
        let mut events = entry.take(at);
        entry.set_state(EntryState::Taken(RowState::NeedsYou), at);
        entry.hold = Some(Hold {
            before: before.to_owned(),
            since: at,
        });
        let held = self.changed(position, "deploy_held", at);
        events.extend(held.events);
        Ok(Applied { events, ..held })
    }

    /// Names the item of the hub's own board in which it asks the owner about a deployment, which
    /// is `needs_you` then, or takes the name back.
    ///
    /// # Errors
    ///
    /// Those of [`set_state`](Self::set_state), and [`QueueRefusal::NotTheHub`] when no hub is
    /// accepted.
    pub fn ask(
        &mut self,
        id: &str,
        item: Option<&str>,
        at: Timestamp,
    ) -> Result<Applied, QueueRefusal> {
        let sid = self
            .hub
            .as_ref()
            .map(|hub| hub.sid.clone())
            .ok_or(QueueRefusal::NotTheHub)?;
        self.write(id, at, |entry| {
            entry.question = item.map(|item| Question {
                sid,
                item: item.to_owned(),
            });
            if item.is_some() {
                entry.set_state(EntryState::Taken(RowState::NeedsYou), at);
            }
            Ok(())
        })
    }

    /// Changes an entry for the hub. A request it says anything of is taken by that.
    fn write(
        &mut self,
        id: &str,
        at: Timestamp,
        change: impl FnOnce(&mut Entry) -> Result<(), QueueRefusal>,
    ) -> Result<Applied, QueueRefusal> {
        let position = self.position(id)?;
        self.check_takeable(position)?;
        let mut entry = self.entries[position].clone();
        let events = entry.take(at);
        change(&mut entry)?;
        self.entries[position] = entry;
        self.touch(position, at);
        Ok(Applied {
            value: (),
            changed: true,
            events,
        })
    }

    /// Refuses a hub that does not read notes a request with one.
    fn check_takeable(&self, position: usize) -> Result<(), QueueRefusal> {
        let entry = &self.entries[position];
        if entry.state == EntryState::Requested && self.is_unread(entry) {
            Err(QueueRefusal::NoteUnread)
        } else {
            Ok(())
        }
    }
}

impl Entry {
    /// Makes a request the hub's, which shows by that that it knows of it. The message of it that
    /// this confirms is recorded as `confirmed`.
    fn take(&mut self, at: Timestamp) -> PendingEvents {
        if self.state != EntryState::Requested {
            return PendingEvents::new();
        }
        self.drop_due_lines(|kind| kind == LineKind::Requested);
        let id = &self.id;
        let events = self
            .lines
            .iter_mut()
            .filter(|line| line.kind == LineKind::Requested && !line.is_confirmed())
            .map(|line| {
                line.confirm();
                line.event("confirmed", Some(id))
            })
            .collect();
        self.set_state(EntryState::Taken(RowState::Queued), at);
        events
    }

    fn set_hub_note(&mut self, text: &str) {
        self.hub_note = (!text.is_empty()).then(|| text.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{
        HUB, Hub, ID, OTHER_PULL, PULL, RUN, RUNNING, accept, at, queue_with_hub, request, send_all,
    };
    use super::*;
    use crate::deployments::RunState;

    const SHIP: &str = "deploy-example-org-shop-run-9001";

    fn state(queue: &DeployQueue, id: &str) -> &'static str {
        queue.entry(id).unwrap().state.as_str()
    }

    #[test]
    fn a_session_that_says_it_is_the_hub_waits_to_be_accepted() {
        let mut queue = DeployQueue::default();
        assert_eq!(
            queue.accept(HUB, at(1)),
            Err(QueueRefusal::NotDeclared(HUB.to_owned()))
        );
        let declared = queue.declare(HUB, true, at(1));
        assert_eq!((declared.value, declared.changed), (Declared::Waits, true));
        assert!(!queue.declare(HUB, true, at(2)).changed);
        assert_eq!(queue.declared().len(), 1);
        assert_eq!(queue.check_hub(HUB), Err(QueueRefusal::NotTheHub));

        let accepted = queue.accept(HUB, at(3)).unwrap();
        let event = accepted.events.iter().next().unwrap();
        assert_eq!(event.name(), "deploy_hub_accepted");
        assert_eq!(event.fields(), [("session", HUB.into())]);
        assert!(!queue.accept(HUB, at(4)).unwrap().changed);
        assert_eq!(queue.declared(), []);
        assert_eq!(queue.check_hub(HUB), Ok(()));
        let hub = queue.hub().unwrap();
        assert!(hub.declared && hub.reads_notes);
        assert_eq!(hub.since, at(3));
    }

    #[test]
    fn one_hub_is_accepted_at_a_time() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        accept(&mut queue, "other", Hub::ReadsNotes, at(1));
        assert!(queue.is_hub("other"));
        assert_eq!(queue.check_hub(HUB), Err(QueueRefusal::NotTheHub));
    }

    #[test]
    fn a_hub_the_board_started_is_accepted_before_it_declares_itself() {
        let mut queue = DeployQueue::default();
        assert!(queue.accept_started(HUB, at(1)).changed);
        assert!(!queue.accept_started(HUB, at(2)).changed);
        assert!(!queue.hub().unwrap().declared);
        assert_eq!(queue.declare(HUB, false, at(3)).value, Declared::Accepted);
        assert!(queue.hub().unwrap().declared);
    }

    #[test]
    fn an_ended_hub_leaves_its_entries_and_its_name() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        assert!(queue.declare("other", true, at(1)).changed);
        assert!(queue.hub_ended("other", at(2)).changed);
        assert!(!queue.hub_ended("other", at(2)).changed);
        assert!(queue.hub_ended(HUB, at(3)).changed);
        assert_eq!(queue.hub(), None);
        assert_eq!(queue.last_hub(), Some(HUB));
        assert_eq!(state(&queue, ID), "requested");
    }

    #[test]
    fn a_called_off_entry_ends_with_the_hub_that_was_told() {
        for replaced in [false, true] {
            let mut queue = queue_with_hub(Hub::ReadsNotes);
            request(&mut queue, PULL, None, at(1));
            send_all(&mut queue, 1, at(1));
            assert!(queue.hold(ID, "production", at(2)).unwrap().changed);
            assert!(queue.call_off(ID, &RUNNING, at(3)).unwrap().changed);
            if replaced {
                accept(&mut queue, "other", Hub::ReadsNotes, at(4));
                assert_eq!(queue.due(&RUNNING).len(), 0);
            } else {
                assert!(queue.hub_ended(HUB, at(4)).changed);
            }
            assert_eq!(state(&queue, ID), "cancelled");
        }
    }

    #[test]
    fn the_hub_adds_what_the_owner_did_not_request() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        let added = queue.add(RUN, Some("Ship it"), at(1)).unwrap();
        assert_eq!(added.value.outcome, Outcome::New);
        assert_eq!(added.value.id, SHIP);
        let entry = queue.entry(SHIP).unwrap();
        assert_eq!(
            (entry.state.as_str(), entry.requested_by, entry.number),
            ("queued", Requester::Hub, None)
        );
        assert_eq!(entry.lines, []);

        let again = queue.add(RUN, Some("Other words"), at(2)).unwrap();
        assert_eq!(again.value.outcome, Outcome::UnderWay);
        assert!(!again.changed);
        assert_eq!(
            queue.add("https://example.org/", None, at(3)),
            Err(DeploymentError::NotDeployable.into())
        );
    }

    #[test]
    fn the_hub_takes_a_request_over() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, Some("wait"), at(1));
        request(&mut queue, OTHER_PULL, None, at(1));
        let line = queue.due(&RUNNING).remove(0);
        assert!(queue.record_sent(&line, 1, at(1)).changed);

        for (url, told) in [
            (PULL, ["confirmed", "deploy_queued"].as_slice()),
            (OTHER_PULL, ["deploy_queued"].as_slice()),
        ] {
            let taken = queue.add(url, None, at(2)).unwrap();
            assert_eq!(taken.value.outcome, Outcome::TakenOver);
            let names: Vec<_> = taken.events.iter().map(PendingEvent::name).collect();
            assert_eq!(names, told);
        }
        assert_eq!(queue.due(&RUNNING).len(), 0, "it knows of both");
        let entry = queue.entry(ID).unwrap();
        assert!(entry.lines[0].is_confirmed());
        assert_eq!(entry.requested_by, Requester::Owner);
        assert_eq!(entry.note.as_ref().unwrap().text, "wait");
    }

    #[test]
    fn a_hub_that_does_not_read_notes_cannot_take_a_request_with_one() {
        let mut queue = queue_with_hub(Hub::IgnoresNotes);
        request(&mut queue, PULL, Some("wait"), at(1));
        let before = queue.clone();
        assert_eq!(queue.add(PULL, None, at(2)), Err(QueueRefusal::NoteUnread));
        assert_eq!(
            queue.set_state(ID, RowState::Merging, None, at(2)),
            Err(QueueRefusal::NoteUnread)
        );
        assert_eq!(
            queue.hold(ID, "production", at(2)),
            Err(QueueRefusal::NoteUnread)
        );
        assert_eq!(queue, before);
    }

    #[test]
    fn a_finished_entry_the_hub_adds_starts_a_new_round() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, Some("wait"), at(1));
        assert!(
            queue
                .set_state(ID, RowState::Succeeded, Some("live"), at(2))
                .unwrap()
                .changed
        );
        assert_eq!(queue.entry(ID).unwrap().finished_at, Some(at(2)));
        assert_eq!(
            queue.add(PULL, None, at(3)).unwrap().value.outcome,
            Outcome::Renewed
        );
        let entry = queue.entry(ID).unwrap();
        assert_eq!((entry.state.as_str(), entry.finished_at), ("queued", None));
        assert_eq!((&entry.note, &entry.hub_note), (&None, &None));
        assert_eq!(entry.requested_by, Requester::Hub);
    }

    #[test]
    fn whatever_the_hub_writes_takes_a_request() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        assert!(
            queue
                .set_hub_note(ID, "waits for the checks", at(2))
                .unwrap()
                .changed
        );
        assert_eq!(state(&queue, ID), "queued");
        assert_eq!(queue.due(&RUNNING).len(), 0);
        assert!(queue.set_hub_note(ID, "", at(3)).unwrap().changed);
        assert_eq!(queue.entry(ID).unwrap().hub_note, None);
        assert_eq!(
            queue
                .set_hub_note("deploy-none", "", at(3))
                .unwrap_err()
                .status(),
            404
        );
    }

    #[test]
    fn a_run_is_kept_as_a_row_keeps_it() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        let mut report = RunReport {
            url: PULL,
            state: RunState::Running,
            label: Some("Ship"),
            stage: None,
        };
        let before = queue.clone();
        assert_eq!(
            queue.report_run(ID, &report, at(2)),
            Err(DeploymentError::NotARun.into())
        );
        assert_eq!(queue, before);
        report.url = RUN;
        assert!(queue.report_run(ID, &report, at(2)).unwrap().changed);
        assert_eq!(
            queue.entry(ID).unwrap().runs,
            [serde_json::json!({"url": RUN, "label": "Ship", "state": "running"})]
        );
        assert!(queue.hold(ID, "production", at(3)).unwrap().changed);
        assert!(queue.go_on(ID, at(4)).unwrap().changed);
        assert_eq!(state(&queue, ID), "deploying", "it has a run");
    }

    #[test]
    fn a_held_entry_held_again_changes_with_the_words_only() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        assert_eq!(queue.hold(ID, "  ", at(2)), Err(QueueRefusal::NoHoldWords));
        let first = queue.hold(ID, " production ", at(2)).unwrap();
        assert_eq!(first.events.iter().next().unwrap().name(), "deploy_held");
        assert!(!queue.hold(ID, "production", at(3)).unwrap().changed);
        assert_eq!(state(&queue, ID), "needs_you");
        assert!(queue.hold(ID, "the last gate", at(4)).unwrap().changed);
        let hold = queue.entry(ID).unwrap().hold.clone().unwrap();
        assert_eq!((hold.before.as_str(), hold.since), ("the last gate", at(4)));

        assert!(
            queue
                .set_state(ID, RowState::Deploying, None, at(5))
                .unwrap()
                .changed
        );
        assert_eq!(queue.entry(ID).unwrap().hold, None);
    }

    #[test]
    fn a_question_stands_while_the_entry_needs_the_owner() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        assert!(queue.ask(ID, Some("which-gate"), at(2)).unwrap().changed);
        assert_eq!(state(&queue, ID), "needs_you");
        assert_eq!(
            queue.entry(ID).unwrap().question,
            Some(Question {
                sid: HUB.to_owned(),
                item: "which-gate".to_owned()
            })
        );
        assert!(
            queue
                .set_state(ID, RowState::Merging, None, at(3))
                .unwrap()
                .changed
        );
        assert_eq!(queue.entry(ID).unwrap().question, None);
    }
}
