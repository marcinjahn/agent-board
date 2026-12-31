//! The queue, the readings and the lines about them, as the owner is shown them.

use jiff::Timestamp;

use super::DeployLines;
use super::event::{is_held_back, is_withheld, standing};
use crate::deploy_follow::DeployReadings;
use crate::deploy_queue::{
    DeployQueue, DeploysAnswer, DeploysSummary, Entry, EntryView, Facts, Heard, HubView, Need,
    QueueRefusal, ShownKind,
};
use crate::deployment_wait::Waiter;

/// The three parts of the deployments, which the answers and what is due are made of.
#[derive(Debug, Clone, Copy)]
pub struct Deployments<'a> {
    pub queue: &'a DeployQueue,
    pub readings: &'a DeployReadings,
    pub lines: &'a DeployLines,
}

impl Deployments<'_> {
    /// The [queue's answer](DeployQueue::answer) with what was read and typed.
    #[must_use]
    pub fn answer(&self, facts: &Facts<'_>) -> DeploysAnswer {
        self.queue
            .answer_hearing(facts, self.takes_lines(), &|entry| {
                self.heard(entry, facts.now)
            })
            .with_readings(self.readings, facts.now)
    }

    /// The [`answer`](Self::answer) with the sessions that wait.
    #[must_use]
    pub fn answer_with_waiting(&self, facts: &Facts<'_>, waiters: &[Waiter]) -> DeploysAnswer {
        self.answer(facts)
            .with_waiting(waiters, self.readings, facts.now)
    }

    /// The [queue's summary](DeployQueue::summary) of
    /// [`answer_with_waiting`](Self::answer_with_waiting).
    #[must_use]
    pub fn summary(&self, facts: &Facts<'_>, waiters: &[Waiter]) -> Option<DeploysSummary> {
        self.queue
            .summary_of(&self.answer_with_waiting(facts, waiters), facts)
    }

    /// One entry as the [`answer`](Self::answer) has it.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] when there is no such entry.
    pub fn view(&self, id: &str, facts: &Facts<'_>) -> Result<EntryView, QueueRefusal> {
        let entry = self.queue.entry(id)?;
        Ok(self
            .queue
            .view_hearing(entry, facts, self.heard(entry, facts.now))
            .with_readings(self.readings, facts.now))
    }

    /// The hub as the [`answer`](Self::answer) has it.
    #[must_use]
    pub fn hub_view(&self, facts: &Facts<'_>) -> HubView {
        self.queue
            .hub_view_hearing(facts, self.takes_lines(), &|entry| {
                self.heard(entry, facts.now)
            })
    }

    fn takes_lines(&self) -> bool {
        self.lines.lines_hub(self.queue).is_some()
    }

    /// What the lines about readings add to an entry.
    fn heard(&self, entry: &Entry, now: Timestamp) -> Heard {
        let standing = standing(entry, self.readings, self.lines.ready_since(entry));
        let takes_lines = self.takes_lines();
        let mut heard = Heard::default();
        let mut most_urgent = None;
        for record in self.lines.records_of(entry) {
            let event = &record.line.kind;
            let kind = event.kind();
            // A line that no hub is going to be typed is none of the entry's lines.
            if takes_lines || !record.line.is_due() {
                heard.lines.push(record.line.view(
                    ShownKind::Reading(kind),
                    event.run().map(str::to_owned),
                    now,
                ));
            }
            if !standing.contains(event) {
                continue;
            }
            heard.is_lost |= takes_lines
                && record.line.is_unconfirmed(now)
                && !is_withheld(self.queue, entry, kind);
            let Some(urgency) = kind.urgency().filter(|_| !is_held_back(entry, kind)) else {
                continue;
            };
            let rank = (urgency, record.line.at);
            if most_urgent.is_none_or(|known| rank < known) {
                most_urgent = Some(rank);
                heard.need = Some(Need {
                    kind,
                    since: record.line.at,
                });
            }
        }
        heard
    }
}
