//! How much is kept of a session, and what goes first.

use std::collections::HashMap;

use super::{Entry, Outcome, TaskActivity, UsedWorkspace, fingerprint};
use crate::task_activity::call::ReadRun;

/// The most entries that are kept of an agent.
pub const MAX_AGENT_ENTRIES: usize = 1_000;

/// The most entries that are kept of a session.
pub const MAX_ENTRIES: usize = 5_000;

/// The most agents that are kept of a session. Any further one is not known.
pub const MAX_AGENTS: usize = 2_000;

/// The most calls that are remembered as having no entry any more.
const MAX_FORGOTTEN_CALLS: usize = 5_000;

impl TaskActivity {
    /// Keeps the bounds after an event of `agent`.
    pub(super) fn keep_within_bounds(&mut self, agent: Option<&str>) {
        if let Some(agent) = agent {
            let is_own = |entry: &&Entry| entry.agent() == Some(agent);
            while self.entries.values().filter(is_own).count() > MAX_AGENT_ENTRIES {
                self.make_room(|entry| is_own(&entry));
            }
        }
        while self.entries.len() > MAX_ENTRIES {
            self.make_room(|_| true);
        }
    }

    /// Makes one entry of the oldest run of reads and searches among the entries that `is_meant`,
    /// or drops the oldest of them when there is no such run. A call that runs stays.
    fn make_room(&mut self, is_meant: impl Fn(&Entry) -> bool) {
        let mut entries: Vec<(u64, &Entry)> = self
            .entries
            .iter()
            .filter(|(_, entry)| is_meant(entry))
            .map(|(number, entry)| (*number, entry))
            .collect();
        entries.sort_by_key(|(number, entry)| entry.cursor(*number));

        if let Some(run) = self.oldest_read_run(&entries) {
            self.merge(&run);
            return;
        }
        let oldest = entries
            .iter()
            .find(|(_, entry)| !self.is_running(entry))
            .or_else(|| entries.first())
            .map(|(number, _)| *number);
        if let Some(number) = oldest {
            self.drop_for_good(number);
        }
    }

    /// The numbers of at least two reads and searches in a row, of the `entries` in their order.
    fn oldest_read_run(&self, entries: &[(u64, &Entry)]) -> Option<Vec<u64>> {
        // By agent, where its latest run is in `runs`.
        let mut open: HashMap<&str, usize> = HashMap::new();
        let mut runs: Vec<Vec<u64>> = Vec::new();
        for (number, entry) in entries {
            let Some(agent) = entry.agent() else {
                continue;
            };
            if self.is_running(entry) || read_run(entry).is_none() {
                open.remove(agent);
            } else if let Some(&place) = open.get(agent) {
                runs[place].push(*number);
            } else {
                open.insert(agent, runs.len());
                runs.push(vec![*number]);
            }
        }
        runs.into_iter().find(|run| run.len() > 1)
    }

    fn is_running(&self, entry: &Entry) -> bool {
        matches!(entry, Entry::Call(call) if self.outcome(call) == Outcome::Running)
    }

    /// Has the first of the entries `numbers` stand for all of them.
    fn merge(&mut self, numbers: &[u64]) {
        let mut merged: Option<ReadRun> = None;
        let mut replaced = Vec::new();
        for &number in numbers {
            let Some(run) = self.drop_entry(number).as_ref().and_then(read_run) else {
                continue;
            };
            replaced.extend(self.unwritten.replaced.remove(&number).unwrap_or_default());
            replaced.push(number);
            match &mut merged {
                Some(merged) => merged.add(&run),
                None => merged = Some(run),
            }
        }
        if let (Some(run), Some(&first)) = (merged, numbers.first()) {
            replaced.retain(|number| *number != first);
            self.entries.insert(first, Entry::Reads(run));
            self.unwritten.entries.insert(first);
            self.unwritten.replaced.insert(first, replaced);
        }
    }

    /// Drops the entry `number` and keeps its counts.
    fn drop_for_good(&mut self, number: u64) {
        let Some(entry) = self.drop_entry(number) else {
            return;
        };
        let agent = entry.agent().map(str::to_owned);
        if let Some(agent) = agent.as_ref().and_then(|id| self.agents.get_mut(id)) {
            agent.gone.add(entry.counts());
        }
        let replaced = self.unwritten.replaced.remove(&number);
        let gone = self.unwritten.gone.entry(agent).or_default();
        gone.extend(replaced.unwrap_or_default());
        gone.push(number);
    }

    /// Takes the entry `number` out, and keeps of it the workspaces its agent used.
    pub(super) fn drop_entry(&mut self, number: u64) -> Option<Entry> {
        let entry = self.entries.remove(&number)?;
        self.unwritten.entries.remove(&number);
        if let Some(agent) = entry.agent().and_then(|id| self.agents.get_mut(id)) {
            for workspace in entry.used_workspaces() {
                UsedWorkspace::add_to(&mut agent.record.workspaces, workspace);
            }
        }
        if let Entry::Call(call) = &entry {
            self.calls.remove(&call.id);
            self.forgotten_calls.push_back(fingerprint(&call.id));
            if self.forgotten_calls.len() > MAX_FORGOTTEN_CALLS {
                self.forgotten_calls.pop_front();
            }
        }
        Some(entry)
    }
}

/// The entry as a run of reads and searches, `None` when it is something else.
pub(super) fn read_run(entry: &Entry) -> Option<ReadRun> {
    match entry {
        Entry::Call(call) => ReadRun::of(call),
        Entry::Reads(run) => Some(run.clone()),
        Entry::UnreadableBatch(_) => None,
    }
}
