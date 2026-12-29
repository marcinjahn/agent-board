//! What is told of every task and phase of a plan at once. It stays true until the next event, so
//! it can be kept for questions that come often.

use std::collections::HashMap;

use jiff::Timestamp;

use super::agent::Agent;
use super::{
    CallCounts, Entry, LatestDoing, Outcome, PhaseAgents, PlannedActivity, TaskAgents, TaskId, Tie,
};

/// Of one task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSummary {
    pub doing: LatestDoing,
    pub agents: TaskAgents,
    pub calls: CallCounts,
    /// See [`PlannedActivity::workspace`].
    pub workspace: Option<String>,
    /// The latest event of any of its agents.
    pub heard: Option<Timestamp>,
}

/// When the agents tied to a phase were at work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PhaseWork {
    /// Of all of them: its coordinating agents, those of its tasks and the helpers of both.
    pub all: AgentsWork,
    /// Of the agents of its tasks and their helpers alone.
    pub of_tasks: AgentsWork,
}

/// When some agents were at work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgentsWork {
    /// The latest event of any of them, `None` while there is no such agent.
    pub heard: Option<Timestamp>,
    /// Whether a call of one of them still runs.
    pub has_running_call: bool,
    /// When the latest of their calls that the board lost sight of began. It may still run.
    pub lost_sight_of: Option<Timestamp>,
}

/// Of a plan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanSummary {
    pub tasks: HashMap<TaskId, TaskSummary>,
    /// By the id of the phase.
    pub phases: HashMap<String, PhaseAgents>,
    /// By the id of the phase.
    pub work: HashMap<String, PhaseWork>,
    /// Whether the session sends an event of every call.
    pub reports_every_call: bool,
    /// Whether anything of what the session's agents did is kept.
    pub has_activity: bool,
}

impl PlannedActivity<'_> {
    #[must_use]
    pub fn summary(&self) -> PlanSummary {
        let phases = &self.plan().phases;
        PlanSummary {
            tasks: phases
                .iter()
                .flat_map(|phase| {
                    phase.tasks.iter().map(move |task| {
                        let id = TaskId::new(&phase.id, &task.id);
                        let summary = self.task_summary(&id);
                        (id, summary)
                    })
                })
                .collect(),
            phases: phases
                .iter()
                .map(|phase| (phase.id.clone(), self.phase_agents(&phase.id)))
                .collect(),
            work: phases
                .iter()
                .map(|phase| (phase.id.clone(), self.phase_work(&phase.id)))
                .collect(),
            reports_every_call: self.activity.reports_every_call,
            has_activity: self.activity.reports_every_call || self.activity.kept() > 0,
        }
    }

    fn phase_work(&self, phase: &str) -> PhaseWork {
        let agents = self.tied_to_phase(phase);
        let is_of_task = |agent: &&Agent| self.tie(&agent.record.id).is_some_and(Tie::is_to_task);
        PhaseWork {
            all: self.work_of(agents.iter().copied()),
            of_tasks: self.work_of(agents.iter().copied().filter(is_of_task)),
        }
    }

    fn work_of<'b>(&self, agents: impl Iterator<Item = &'b Agent>) -> AgentsWork {
        let mut work = AgentsWork::default();
        for agent in agents {
            work.heard = work.heard.max(agent.latest());
            for (_, entry) in self.entries_of(agent) {
                let Entry::Call(call) = entry else {
                    continue;
                };
                match self.activity.outcome(call) {
                    Outcome::Running => work.has_running_call = true,
                    Outcome::LostSight => work.lost_sight_of = work.lost_sight_of.max(call.began),
                    _ => {}
                }
            }
        }
        work
    }

    fn task_summary(&self, task: &TaskId) -> TaskSummary {
        TaskSummary {
            doing: self.latest_doing(task),
            agents: self.task_agents(task),
            calls: self.calls(task),
            workspace: self.workspace(task).map(str::to_owned),
            heard: self
                .tied_to(task)
                .iter()
                .filter_map(|agent| agent.latest())
                .max(),
        }
    }
}
