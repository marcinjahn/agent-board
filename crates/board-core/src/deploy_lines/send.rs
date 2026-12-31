//! What is typed into the hub, in which order, and how far it got.

use std::collections::BTreeMap;

use jiff::Timestamp;

use super::event::{Event, is_withheld, standing};
use super::{DeployLines, Deployments, Record, to_millis};
use crate::delivery::Applied;
use crate::deploy_follow::DeployReadings;
use crate::deploy_queue::{DeployQueue, DueLine, Entry, HubFacts, QueueRefusal, Standing};
use crate::events::PendingEvents;
use crate::typed_delivery::deployment_text;

/// What "Send again" made due.
#[derive(Debug)]
pub struct SentAgain {
    /// Of the lines about the owner's presses, to be saved with the queue.
    pub queue: Applied,
    /// Of the lines about readings, to be saved with these lines.
    pub lines: Applied,
}

/// Makes the lines of both kinds about an entry that failed or stayed unconfirmed due again.
///
/// # Errors
///
/// Returns [`QueueRefusal`] when there is no such line, or no such entry that is not finished.
pub fn send_again(
    queue: &mut DeployQueue,
    lines: &mut DeployLines,
    readings: &DeployReadings,
    id: &str,
    now: Timestamp,
) -> Result<SentAgain, QueueRefusal> {
    let of_queue = queue.resend(id, now);
    if let Err(refusal) = &of_queue
        && !matches!(refusal, QueueRefusal::NothingToSendAgain(_))
    {
        return of_queue.map(|queue| SentAgain {
            queue,
            lines: Applied::unchanged(()),
        });
    }
    let of_lines = lines.resend(queue, readings, id, now);
    let queue = match of_queue {
        Err(refusal) if !of_lines.changed => return Err(refusal),
        of_queue => of_queue.unwrap_or_else(|_| Applied::unchanged(())),
    };
    Ok(SentAgain {
        queue,
        lines: of_lines,
    })
}

impl Deployments<'_> {
    /// What is to be typed into the accepted hub: the queue's own [lines](DeployQueue::due) and
    /// those about readings in the order they became due, a line about an entry's press before one
    /// about a reading of it. Nothing is due while the hub is not running.
    #[must_use]
    pub fn due(&self, hub: &HubFacts<'_>) -> Vec<DueLine> {
        let of_presses = self.queue.due(hub);
        if hub.standing != Standing::Running {
            return of_presses;
        }
        // A line about a reading waits for the last press of its entry that is still to be typed.
        let pressed: BTreeMap<String, Timestamp> = of_presses
            .iter()
            .filter_map(|line| Some((line.entry.clone()?, line.at)))
            .collect();
        let order = |line: &DueLine| {
            let id = line.entry.as_deref()?;
            self.queue.entry(id).ok().map(|entry| entry.order)
        };
        let mut lines: Vec<DueLine> = of_presses;
        lines.extend(self.due_of_readings());
        lines.sort_by_key(|line| {
            let is_of_reading = line.event.is_some();
            let pressed_at = line
                .entry
                .as_ref()
                .filter(|_| is_of_reading)
                .and_then(|id| pressed.get(id));
            let at = pressed_at.map_or(line.at, |pressed| line.at.max(*pressed));
            (line.entry.is_some(), at, order(line), is_of_reading)
        });
        lines
    }

    fn due_of_readings(&self) -> Vec<DueLine> {
        let Some(hub) = self.lines.lines_hub(self.queue) else {
            return Vec::new();
        };
        self.lines
            .records
            .iter()
            .filter(|record| record.line.is_due())
            .filter_map(|record| {
                let entry = self.sendable(record)?;
                let text = text(entry, &record.line.kind);
                Some(DueLine::of_reading(entry, &record.line, hub, text))
            })
            .collect()
    }

    /// The entry of a record whose line may be typed now.
    pub(super) fn sendable(&self, record: &Record) -> Option<&Entry> {
        let entry = self
            .queue
            .entry(&record.entry)
            .ok()
            .filter(|entry| record.is_of(entry))?;
        let event = &record.line.kind;
        let stands = standing(entry, self.readings, self.lines.ready_since(entry)).contains(event);
        (stands && !is_withheld(self.queue, entry, event.kind())).then_some(entry)
    }
}

fn text(entry: &Entry, event: &Event) -> String {
    let words = event.kind().words();
    let with_note;
    let what = if entry.note.is_some() {
        with_note = format!("{words}, it has a note");
        &with_note
    } else {
        words
    };
    deployment_text(what, event.run().unwrap_or(&entry.url), &entry.id)
}

impl DeployLines {
    /// Records that `line` is sent under `reference` at `at`, as `typed_sent`. Nothing changes,
    /// and nothing may be sent, when the line is not due any more.
    pub fn record_sent(
        &mut self,
        queue: &DeployQueue,
        readings: &DeployReadings,
        line: &DueLine,
        reference: i64,
        at: Timestamp,
    ) -> Applied {
        let is_due = Deployments {
            queue,
            readings,
            lines: self,
        }
        .due_of_readings()
        .contains(line);
        let Some(hub) = self.lines_hub(queue).filter(|_| is_due) else {
            return Applied::unchanged(());
        };
        let Some(record) = self.record_mut(line) else {
            return Applied::unchanged(());
        };
        record.line.send(hub, reference, to_millis(at));
        record.hub = Some(hub.to_owned());
        Applied::changed(record.line.event("typed_sent", Some(&record.entry)))
    }

    /// Records that sending `line` into the session `sid` under `reference` failed, as
    /// `typed_failed`. Nothing changes unless the line stands as sent and unconfirmed.
    pub fn record_failed(&mut self, line: &DueLine, sid: &str, reference: i64) -> Applied {
        let Some(record) = self
            .record_mut(line)
            .filter(|record| record.line.is_typed_as(sid, reference))
        else {
            return Applied::unchanged(());
        };
        record.line.fail();
        Applied::changed(record.line.event("typed_failed", Some(&record.entry)))
    }

    fn record_mut(&mut self, line: &DueLine) -> Option<&mut Record> {
        self.records.iter_mut().find(|record| {
            Some(&record.entry) == line.entry.as_ref()
                && Some(&record.line.kind) == line.event.as_ref()
        })
    }

    /// Confirms the lines whose mark is among `marks`, which a prompt of a session held, however
    /// late. Each is recorded as `confirmed`.
    pub fn confirm_by_marks(&mut self, marks: &[String]) -> Applied {
        let events: PendingEvents = self
            .records
            .iter_mut()
            .filter(|record| record.line.is_marked_by(marks))
            .map(|record| {
                record.line.confirm();
                record.line.event("confirmed", Some(&record.entry))
            })
            .collect();
        applied(events)
    }

    fn resend(
        &mut self,
        queue: &DeployQueue,
        readings: &DeployReadings,
        id: &str,
        now: Timestamp,
    ) -> Applied {
        let Some(hub) = self.lines_hub(queue) else {
            return Applied::unchanged(());
        };
        let deployments = Deployments {
            queue,
            readings,
            lines: self,
        };
        let lost: Vec<bool> = self
            .records
            .iter()
            .map(|record| {
                record.entry == id
                    && record.line.is_unconfirmed(now)
                    && deployments.sendable(record).is_some()
            })
            .collect();
        let events: PendingEvents = self
            .records
            .iter_mut()
            .zip(lost)
            .filter(|(_, is_lost)| *is_lost)
            .map(|(record, _)| {
                let event = record.line.event("sent_again", Some(&record.entry));
                record.line.make_due(Some(hub));
                event
            })
            .collect();
        applied(events)
    }
}

fn applied(events: PendingEvents) -> Applied {
    Applied {
        value: (),
        changed: !events.is_empty(),
        events,
    }
}
