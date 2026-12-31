//! Which records there are.

use jiff::Timestamp;

use super::event::{Event, standing};
use super::{DeployLines, Record, pulls_to_read, to_millis};
use crate::deploy_follow::DeployReadings;
use crate::deploy_queue::{DeployQueue, Entry};
use crate::hub_message::HubMessage;

impl DeployLines {
    /// Adds, drops and renews the records as the queue and the readings stand, and returns whether
    /// anything changed. Doing it twice changes nothing more.
    pub fn update(
        &mut self,
        queue: &DeployQueue,
        readings: &DeployReadings,
        now: Timestamp,
    ) -> bool {
        let before = self.clone();
        self.keep_up_with(queue, readings);
        if let Some(hub) = self.lines_hub(queue) {
            self.renew_for(hub);
        }
        for entry in queue.entries() {
            let standing = standing(entry, readings, self.ready_since(entry));
            self.drop_stale(entry, &standing);
            self.record_new(entry, standing, to_millis(now));
        }
        *self != before
    }

    /// Drops what belongs to no session, pull request or round any more.
    fn keep_up_with(&mut self, queue: &DeployQueue, readings: &DeployReadings) {
        self.declared.retain(|sid| {
            queue.is_hub(sid) || queue.declared().iter().any(|known| known.sid == *sid)
        });
        let pulls = pulls_to_read(queue, readings);
        self.ready.retain(|url, _| pulls.contains(url));
        self.records.retain(|record| {
            queue
                .entry(&record.entry)
                .is_ok_and(|entry| record.is_of(entry))
        });
    }

    /// What was typed for another hub was not typed to this one.
    fn renew_for(&mut self, hub: &str) {
        for record in &mut self.records {
            if record.hub.as_deref().is_some_and(|typed| typed != hub) {
                record.line.make_due(Some(hub));
                record.hub = None;
            }
        }
    }

    /// Drops the lines of an entry that are due and do not stand any more. Those that were typed
    /// before the owner said "Go on" and still stand go too, so that they are due again.
    fn drop_stale(&mut self, entry: &Entry, standing: &[Event]) {
        let went_on = entry.signals.last().map(|signal| signal.at);
        self.records.retain(|record| {
            if !record.is_of(entry) {
                return true;
            }
            let line = &record.line;
            let stands = standing.contains(&line.kind);
            if line.is_due() {
                return stands;
            }
            let is_before_go_on = line
                .sent_at
                .zip(went_on)
                .is_some_and(|(sent, went_on)| sent < went_on);
            !(stands && line.kind.kind().goes_on() && is_before_go_on)
        });
    }

    fn record_new(&mut self, entry: &Entry, standing: Vec<Event>, now: Timestamp) {
        for event in standing {
            if self
                .records_of(entry)
                .any(|record| record.line.kind == event)
            {
                continue;
            }
            self.records.push(Record {
                entry: entry.id.clone(),
                requested: to_millis(entry.requested_at),
                hub: None,
                line: HubMessage::due(event, now),
            });
        }
    }
}
