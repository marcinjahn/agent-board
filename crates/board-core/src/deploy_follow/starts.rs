//! The reads that started in the last minute, and how many more may.
//!
//! An answer that says nothing changed costs nothing of GitHub's hourly limit, so two ceilings hold
//! in any minute: one for all reads and a lower one for those that may cost.

use jiff::Timestamp;

use super::facts::Request;
use super::schedule::{MINUTE, later};

/// The most reads that start in any minute, whatever they answer.
const READS: usize = 60;

/// The most of them that may cost.
pub(super) const COSTING: usize = 40;

/// The same while little of the hourly limit is left.
pub(super) const COSTING_WHEN_LOW: usize = 20;

/// The oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Starts(Vec<Start>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Start {
    request: Request,
    at: Timestamp,
    /// Until its answer says that nothing changed.
    is_costing: bool,
}

impl Starts {
    /// A clock that was set back leaves no start in the future.
    pub(super) fn forget_old(&mut self, now: Timestamp) {
        self.0
            .retain(|start| start.at <= now && now.duration_since(start.at) < MINUTE);
    }

    pub(super) fn add(&mut self, request: Request, at: Timestamp) {
        self.0.push(Start {
            request,
            at,
            is_costing: true,
        });
    }

    /// The answer is one to the last start of the request.
    pub(super) fn note_unchanged(&mut self, request: &Request) {
        let start = self.0.iter_mut().rfind(|start| start.request == *request);
        if let Some(start) = start {
            start.is_costing = false;
        }
    }

    /// How many may start now.
    pub(super) fn room(&self, costing: usize) -> usize {
        let started = self.0.iter().filter(|start| start.is_costing).count();
        READS
            .saturating_sub(self.0.len())
            .min(costing.saturating_sub(started))
    }

    /// From when on one more may start, if no further answer makes room before.
    pub(super) fn room_at(&self, costing: usize) -> Timestamp {
        self.fewer_than(READS, |_| true)
            .max(self.fewer_than(costing, |start| start.is_costing))
    }

    /// From when on fewer than `ceiling` of the counted starts are of the last minute.
    fn fewer_than(&self, ceiling: usize, is_counted: fn(&Start) -> bool) -> Timestamp {
        let counted = || self.0.iter().filter(|start| is_counted(start));
        let over = counted().count().checked_sub(ceiling);
        over.and_then(|over| counted().nth(over))
            .map_or(Timestamp::MIN, |last_to_leave| {
                later(last_to_leave.at, MINUTE)
            })
    }
}
