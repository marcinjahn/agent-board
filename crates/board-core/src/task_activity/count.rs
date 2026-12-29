//! How many agents worked for a task or a phase, and how many calls they made.

use std::collections::BTreeSet;

use serde::Serialize;

use super::agent::Agent;
use super::call::{CallKind, Counts};
use super::{Entry, Missing, Outcome, PlannedActivity, TaskId, Tie};

/// Why there can be more agents than were counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AtLeast {
    /// One of the agents launched an agent that is not known: the launch still runs, or its end
    /// was not seen.
    OpenLaunch,
    /// The session does not send an event of every call.
    NotEveryCallReported,
    /// One of the agents is known without its start.
    StartNotSeen,
    /// The session had more agents than are kept.
    TooManyAgents,
    /// The count began anew after a restart.
    BegunAnew,
}

/// How many agents worked for a task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskAgents {
    pub task_agents: usize,
    pub helpers: usize,
    /// Empty when the counts are exact.
    pub at_least: BTreeSet<AtLeast>,
}

impl TaskAgents {
    #[must_use]
    pub const fn total(&self) -> usize {
        self.task_agents + self.helpers
    }
}

/// How many agents worked for a phase.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhaseAgents {
    pub coordinating_agents: usize,
    /// The task agents and helpers of its tasks.
    pub agents_of_tasks: usize,
    /// The helpers of its coordinating agents that have no tie to a task.
    pub helpers: usize,
    /// Empty when the counts are exact.
    pub at_least: BTreeSet<AtLeast>,
}

impl PhaseAgents {
    #[must_use]
    pub const fn total(&self) -> usize {
        self.coordinating_agents + self.agents_of_tasks + self.helpers
    }
}

/// How many calls agents made, by what the calls do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallCounts {
    pub edits: u64,
    pub commands: u64,
    /// `None` while the session does not send an event of every call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_commands: Option<u64>,
    pub reads_and_searches: u64,
    pub others: u64,
}

impl PlannedActivity<'_> {
    #[must_use]
    pub fn task_agents(&self, task: &TaskId) -> TaskAgents {
        let agents = self.tied_to(task);
        let task_agents = self.number_of(&agents, |tie| matches!(tie, Tie::Task(_)));
        TaskAgents {
            task_agents,
            helpers: agents.len() - task_agents,
            at_least: self.at_least(&agents),
        }
    }

    #[must_use]
    pub fn phase_agents(&self, phase: &str) -> PhaseAgents {
        let agents = self.agents_with(|tie| match tie {
            Tie::Task(task) | Tie::TaskHelper(task) => task.phase == phase,
            Tie::Phase(id) | Tie::PhaseHelper(id) => id == phase,
        });
        let coordinating_agents = self.number_of(&agents, |tie| matches!(tie, Tie::Phase(_)));
        let helpers = self.number_of(&agents, |tie| matches!(tie, Tie::PhaseHelper(_)));
        PhaseAgents {
            coordinating_agents,
            agents_of_tasks: agents.len() - coordinating_agents - helpers,
            helpers,
            at_least: self.at_least(&agents),
        }
    }

    /// The calls of the task's agents, its helpers included.
    #[must_use]
    pub fn calls(&self, task: &TaskId) -> CallCounts {
        let mut counts = Counts::default();
        for agent in self.tied_to(task) {
            counts.add(agent.gone);
            for (_, entry) in self.entries_of(agent) {
                counts.add(entry.counts());
            }
        }
        CallCounts {
            edits: counts.edits,
            commands: counts.commands,
            failed_commands: self
                .activity
                .reports_every_call
                .then_some(counts.failed_commands),
            reads_and_searches: counts.reads_and_searches,
            others: counts.others,
        }
    }

    fn number_of(&self, agents: &[&Agent], is_meant: impl Fn(&Tie) -> bool) -> usize {
        agents
            .iter()
            .filter(|agent| self.tie(&agent.record.id).is_some_and(&is_meant))
            .count()
    }

    fn at_least(&self, agents: &[&Agent]) -> BTreeSet<AtLeast> {
        let activity = self.activity;
        let mut entries = agents.iter().flat_map(|agent| self.entries_of(agent));
        let has_open_launch = entries.any(|(_, entry)| {
            let Entry::Call(call) = entry else {
                return false;
            };
            call.kind() == CallKind::Launch
                && call.launched.is_none()
                && matches!(
                    activity.outcome(call),
                    Outcome::Running | Outcome::Unknown | Outcome::LostSight
                )
        });
        let is_start_missing = agents.iter().any(|agent| agent.record.starts.is_empty());
        [
            (has_open_launch, AtLeast::OpenLaunch),
            (!activity.reports_every_call, AtLeast::NotEveryCallReported),
            (is_start_missing, AtLeast::StartNotSeen),
            (
                activity.missing.contains(&Missing::TooManyAgents),
                AtLeast::TooManyAgents,
            ),
            (
                activity.missing.contains(&Missing::BeforeRestart),
                AtLeast::BegunAnew,
            ),
        ]
        .into_iter()
        .filter_map(|(applies, reason)| applies.then_some(reason))
        .collect()
    }
}
