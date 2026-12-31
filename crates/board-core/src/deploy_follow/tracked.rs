//! What is followed: the queue's entries, and the merged pull requests somebody waits to see
//! deployed that the queue does not hold.

use std::borrow::Cow;

use jiff::Timestamp;

use super::reading::{EntryReading, RunKey};
use super::standing::{StandingKind, last_end};
use super::{DeployReadings, Repository, is_same_round};
use crate::deploy_queue::{DeployQueue, Entry};
use crate::deployments::Address;
use crate::pull_request::PullRequest;

/// Everything whose deployment is followed.
#[derive(Debug, Clone, Copy)]
pub struct Following<'a> {
    pub queue: &'a DeployQueue,
    /// The merged pull requests waited for until they are deployed. One the queue holds is followed
    /// as its entry.
    pub waited: &'a [PullRequest],
}

/// For tests alone: a caller that settles with the queue by itself would drop the readings of
/// everything else that is waited for.
#[cfg(test)]
impl<'a> From<&'a DeployQueue> for Following<'a> {
    fn from(queue: &'a DeployQueue) -> Self {
        Self { queue, waited: &[] }
    }
}

/// One thing that is followed.
pub(super) struct Tracked<'a> {
    /// What its reading is filed under: the entry's id, or the one an entry for it would have.
    pub id: Cow<'a, str>,
    repository: Repository,
    number: Option<u64>,
    /// `None` for a pull request the queue does not hold.
    pub entry: Option<&'a Entry>,
    /// The run its address names.
    pub own_run: Option<RunKey>,
    /// The runs its hub names.
    pub hub_runs: Vec<RunKey>,
}

impl<'a> Tracked<'a> {
    fn entry(entry: &'a Entry) -> Self {
        Self {
            id: Cow::Borrowed(&entry.id),
            repository: Repository {
                owner: entry.owner.clone(),
                name: entry.repo.clone(),
            },
            number: entry.number,
            entry: Some(entry),
            own_run: RunKey::from_url(&entry.url),
            hub_runs: entry
                .runs
                .iter()
                .filter_map(|run| RunKey::from_url(run.get("url")?.as_str()?))
                // The owner takes deployments of their own repositories only, so nothing else is
                // read because a hub named it.
                .filter(|key| key.repository.owner.eq_ignore_ascii_case(&entry.owner))
                .collect(),
        }
    }

    fn pull(pull: &PullRequest) -> Self {
        Self {
            id: Cow::Owned(id_of(pull)),
            repository: Repository {
                owner: pull.owner().to_owned(),
                name: pull.repository().to_owned(),
            },
            number: Some(pull.number()),
            entry: None,
            own_run: None,
            hub_runs: Vec::new(),
        }
    }

    pub fn is_finished(&self) -> bool {
        self.entry.is_some_and(|entry| entry.state.is_finished())
    }

    /// Whether the reading under its id is of it. An entry requested anew is read anew.
    pub fn is_read_by(&self, reading: &EntryReading) -> bool {
        match self.entry {
            Some(entry) => is_same_round(reading, entry),
            None => reading.is_of(&self.repository, self.number),
        }
    }

    pub fn new_reading(&self, now: Timestamp) -> EntryReading {
        let requested_at = self.entry.map_or(now, |entry| entry.requested_at);
        EntryReading::begin(self.repository.clone(), self.number, requested_at)
    }
}

fn id_of(pull: &PullRequest) -> String {
    Address::PullRequest(pull.clone()).entry_id()
}

impl<'a> Following<'a> {
    pub(super) fn tracked(self) -> Vec<Tracked<'a>> {
        let mut tracked: Vec<Tracked<'a>> =
            self.queue.entries().iter().map(Tracked::entry).collect();
        for pull in self.waited {
            let url = pull.url();
            let is_held = self
                .queue
                .entries()
                .iter()
                .any(|entry| entry.url.eq_ignore_ascii_case(&url));
            let id = id_of(pull);
            if !is_held && tracked.iter().all(|known| known.id != id) {
                tracked.push(Tracked::pull(pull));
            }
        }
        tracked
    }
}

/// How the deployment of a pull request that the queue does not hold ended or stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullOutcome {
    /// It is done and no reading can take that back.
    Deployed,
    /// It failed as far as read, which a run started again changes.
    Failed,
}

impl DeployReadings {
    pub(super) fn reading_of_pull(&self, pull: &PullRequest) -> Option<&EntryReading> {
        let tracked = Tracked::pull(pull);
        self.entries
            .get(tracked.id.as_ref())
            .filter(|reading| tracked.is_read_by(reading))
    }

    pub(super) fn is_done_for_good(&self, reading: &EntryReading) -> bool {
        self.standing_of(reading, false)
            .is_some_and(|standing| standing.kind == StandingKind::Done)
            && reading.is_settled(last_end(self.runs_of(reading).into_iter().flatten()))
    }

    /// What can be said of a followed pull request, `None` while it is under way or unknown.
    #[must_use]
    pub fn outcome_of_pull(&self, pull: &PullRequest) -> Option<PullOutcome> {
        let reading = self.reading_of_pull(pull)?;
        if self.is_done_for_good(reading) {
            return Some(PullOutcome::Deployed);
        }
        self.standing_of(reading, false)
            .filter(|standing| standing.kind == StandingKind::Failed)
            .map(|_| PullOutcome::Failed)
    }
}
