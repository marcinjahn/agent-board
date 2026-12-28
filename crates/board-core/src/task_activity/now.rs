//! What the agents of a task do at a moment.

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

/// What a task's agents do, as of the events so far. Only the moment of the question is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestDoing {
    doing: Doing,
    /// Their latest event, where a silence since then would be the answer instead.
    may_be_silent_since: Option<Timestamp>,
}

impl LatestDoing {
    const fn whenever(doing: Doing) -> Self {
        Self {
            doing,
            may_be_silent_since: None,
        }
    }

    /// The answer at `now`.
    #[must_use]
    pub fn at(&self, now: Timestamp) -> Doing {
        self.may_be_silent_since
            .filter(|since| now.duration_since(*since) >= SILENT_AFTER)
            .map_or_else(|| self.doing.clone(), |since| Doing::Silent { since })
    }
}

impl PlannedActivity<'_> {
    /// What the agents of `task` do at `now`.
    #[must_use]
    pub fn doing(&self, task: &TaskId, now: Timestamp) -> Doing {
        self.latest_doing(task).at(now)
    }

    /// What the agents of `task` do, to be asked at any moment until the next event.
    #[must_use]
    pub fn latest_doing(&self, task: &TaskId) -> LatestDoing {
        let agents = self.tied_to(task);
        let Some(current) = self.current(task) else {
            return LatestDoing::whenever(Doing::NothingKnown);
        };
        if let Some(waiting) = waits(&agents, current) {
            return LatestDoing::whenever(waiting);
        }
        if let Some(since) = current.ended() {
            return LatestDoing::whenever(Doing::Reported {
                agent: current.record.id.clone(),
                since,
            });
        }
        if let Some(call) = self.running_call(&agents, current) {
            return LatestDoing::whenever(Doing::Runs(call));
        }
        LatestDoing {
            doing: self.last_call(&agents),
            may_be_silent_since: agents.iter().filter_map(|agent| agent.latest()).max(),
        }
    }

    fn running_call(&self, agents: &[&Agent], current: &Agent) -> Option<ShownCall> {
        let activity = self.activity;
        agents
            .iter()
            .flat_map(|agent| self.entries_of(agent))
            .filter_map(|(number, entry)| match entry {
                Entry::Call(call) => Some((*number, call)),
                _ => None,
            })
            .filter(|(_, call)| {
                matches!(call.kind(), CallKind::Command | CallKind::Launch)
                    && call.launched.is_none()
                    && activity.outcome(call) == Outcome::Running
            })
            .max_by_key(|(number, call)| {
                let is_current = call.agent.as_ref() == Some(&current.record.id);
                (is_current, call.began, *number)
            })
            .and_then(|(_, call)| activity.shown(call))
    }

    fn last_call(&self, agents: &[&Agent]) -> Doing {
        let last = self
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
