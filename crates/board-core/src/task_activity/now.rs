//! What the agents of a task do at a moment.

use std::collections::HashSet;

use jiff::{SignedDuration, Timestamp};

use super::agent::Agent;
use super::call::CallKind;
use super::{Entry, Outcome, PermissionDialog, PlannedActivity, ShownCall, TaskId, TimelineEvent};

/// How long no agent of a task has an event until they count as silent.
pub const SILENT_AFTER: SignedDuration = SignedDuration::from_mins(10);

/// What a task's agents do. The first that applies is the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doing {
    WaitsForPermission {
        agent: String,
        dialog: PermissionDialog,
    },
    /// The turn of the task's current agent is over.
    Reported { agent: String, since: Timestamp },
    /// A command runs, or a launch whose agent is not known yet.
    Runs(ShownCall),
    /// None of them had an event for [`SILENT_AFTER`] or longer.
    Silent { since: Timestamp },
    /// Reads and searches came last, so many in a row.
    ReadAndSearched { agent: String, calls: u64 },
    /// Any other call came last.
    Called(ShownCall),
    /// No agent has a tie to the task, or none made a call yet.
    NothingKnown,
}

impl PlannedActivity<'_> {
    /// What the agents of `task` do at `now`.
    #[must_use]
    pub fn doing(&self, task: &TaskId, now: Timestamp) -> Doing {
        let agents = self.tied_to(task);
        let Some(current) = self.current(task) else {
            return Doing::NothingKnown;
        };
        if let Some(waiting) = waits(&agents, current) {
            return waiting;
        }
        if let Some(since) = current.ended() {
            return Doing::Reported {
                agent: current.record.id.clone(),
                since,
            };
        }
        if let Some(call) = self.running_call(&agents, current) {
            return Doing::Runs(call);
        }
        let latest = agents.iter().filter_map(|agent| agent.latest()).max();
        if let Some(since) = latest.filter(|since| now.duration_since(*since) >= SILENT_AFTER) {
            return Doing::Silent { since };
        }
        self.last_call(&agents)
    }

    fn running_call(&self, agents: &[&Agent], current: &Agent) -> Option<ShownCall> {
        let ids: HashSet<&str> = agents
            .iter()
            .map(|agent| agent.record.id.as_str())
            .collect();
        let activity = self.activity;
        activity
            .entries
            .iter()
            .filter_map(|(number, entry)| match entry {
                Entry::Call(call) => Some((number, call)),
                _ => None,
            })
            .filter(|(_, call)| {
                call.agent.as_deref().is_some_and(|id| ids.contains(id))
                    && matches!(call.kind(), CallKind::Command | CallKind::Launch)
                    && call.launched.is_none()
                    && activity.outcome(call) == Outcome::Running
            })
            .max_by_key(|(number, call)| {
                let is_current = call.agent.as_ref() == Some(&current.record.id);
                (is_current, call.began, **number)
            })
            .and_then(|(_, call)| activity.shown(call))
    }

    fn last_call(&self, agents: &[&Agent]) -> Doing {
        let last = self
            .activity
            .folded(agents)
            .into_iter()
            .max_by_key(|line| line.last);
        match last.map(|line| line.event) {
            Some(TimelineEvent::Reads(run)) => Doing::ReadAndSearched {
                calls: run.reads + run.searches,
                agent: run.agent,
            },
            Some(TimelineEvent::Call(call)) => Doing::Called(call),
            _ => Doing::NothingKnown,
        }
    }
}

/// The open dialog of the current agent, or else the one that waits longest.
fn waits(agents: &[&Agent], current: &Agent) -> Option<Doing> {
    agents
        .iter()
        .filter_map(|agent| Some((*agent, agent.dialog.as_ref()?)))
        .min_by_key(|(agent, dialog)| (agent.record.id != current.record.id, dialog.since))
        .map(|(agent, dialog)| Doing::WaitsForPermission {
            agent: agent.record.id.clone(),
            dialog: dialog.clone(),
        })
}
