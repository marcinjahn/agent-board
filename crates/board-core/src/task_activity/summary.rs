//! What is told of every task and phase of a plan at once. It stays true until the next event, so
//! it can be kept for questions that come often.

use std::collections::HashMap;

use jiff::Timestamp;

use super::{CallCounts, LatestDoing, PhaseAgents, PlannedActivity, TaskAgents, TaskId};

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

/// Of a plan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanSummary {
    pub tasks: HashMap<TaskId, TaskSummary>,
    /// By the id of the phase.
    pub phases: HashMap<String, PhaseAgents>,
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
            reports_every_call: self.activity.reports_every_call,
            has_activity: self.activity.reports_every_call || self.activity.kept() > 0,
        }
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
