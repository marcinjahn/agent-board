//! The tie: which task or phase of a plan each agent works for.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;

use super::agent::Agent;
use super::workspace::UsedWorkspace;
use super::{Entry, TaskActivity};
use crate::tool_call::WorkspaceUse;

/// What of a plan the ties are found with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityPlan {
    pub slug: String,
    pub phases: Vec<ActivityPhase>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityPhase {
    pub id: String,
    pub tasks: Vec<ActivityTask>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityTask {
    pub id: String,
    /// The path of its workspace, as far as the plan records it.
    pub workspace: Option<String>,
}

/// A task by its phase's id and its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId {
    pub phase: String,
    pub task: String,
}

impl TaskId {
    #[must_use]
    pub fn new(phase: impl Into<String>, task: impl Into<String>) -> Self {
        Self {
            phase: phase.into(),
            task: task.into(),
        }
    }
}

/// What an agent works for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tie {
    /// A task agent, by the workspaces it used.
    Task(TaskId),
    /// A helper of an agent that works for the task.
    TaskHelper(TaskId),
    /// A coordinating agent of the phase.
    Phase(String),
    /// A helper of a coordinating agent of the phase, tied to no task.
    PhaseHelper(String),
}

impl Tie {
    /// Whether it is that of a task agent or of a helper of one.
    pub(super) const fn is_to_task(&self) -> bool {
        matches!(self, Self::Task(_) | Self::TaskHelper(_))
    }
}

/// What the workspaces an agent used say of it.
enum OwnTie {
    Phase(String),
    Task(TaskId),
    /// They are of several tasks, or of several phases.
    Unclear,
    None,
}

/// The workspaces of a plan.
struct PlanWorkspaces {
    phases: HashMap<String, String>,
    tasks: HashMap<String, Vec<TaskId>>,
    recorded: Vec<(UsedWorkspace, TaskId)>,
}

impl PlanWorkspaces {
    fn new(plan: &ActivityPlan) -> Self {
        let mut workspaces = Self {
            phases: HashMap::new(),
            tasks: HashMap::new(),
            recorded: Vec::new(),
        };
        for phase in &plan.phases {
            let of_phase = phase_workspace(plan, &phase.id);
            for task in &phase.tasks {
                let id = TaskId::new(&phase.id, &task.id);
                for role in ["task", "fix", "review"] {
                    workspaces
                        .tasks
                        .entry(format!("{of_phase}-{role}-{}", task.id))
                        .or_default()
                        .push(id.clone());
                }
                if let Some(path) = &task.workspace {
                    let recorded = UsedWorkspace::new(path, WorkspaceUse::Named);
                    workspaces.recorded.push((recorded, id));
                }
            }
            workspaces.phases.insert(of_phase, phase.id.clone());
        }
        workspaces
    }

    fn tie(&self, used: &[UsedWorkspace]) -> OwnTie {
        let phases: BTreeSet<&String> = used
            .iter()
            .filter_map(|workspace| self.phases.get(&workspace.name))
            .collect();
        let tasks: BTreeSet<&TaskId> = used
            .iter()
            .flat_map(|workspace| {
                let named = self.tasks.get(&workspace.name).into_iter().flatten();
                let recorded = self
                    .recorded
                    .iter()
                    .filter(|(recorded, _)| workspace.is_recorded_as(recorded))
                    .map(|(_, id)| id);
                named.chain(recorded)
            })
            .collect();
        match (phases.first(), tasks.first()) {
            (Some(phase), _) if phases.len() == 1 => OwnTie::Phase((*phase).clone()),
            (None, Some(task)) if tasks.len() == 1 => OwnTie::Task((*task).clone()),
            (None, None) => OwnTie::None,
            _ => OwnTie::Unclear,
        }
    }
}

fn phase_workspace(plan: &ActivityPlan, phase: &str) -> String {
    format!("{}-phase-{phase}", plan.slug)
}

/// Whether the directory at `path` is named for a fix or a review of a task of `phase`.
fn is_of_fix_or_review(path: &str, phase: &ActivityPhase) -> bool {
    let Some(name) = Path::new(path).file_name().and_then(OsStr::to_str) else {
        return false;
    };
    phase.tasks.iter().any(|task| {
        ["fix", "review"]
            .iter()
            .any(|role| name.ends_with(&format!("-{role}-{}", task.id)))
    })
}

/// A session's task activity as the tasks and phases of a plan see it.
#[derive(Debug)]
pub struct PlannedActivity<'a> {
    pub(super) activity: &'a TaskActivity,
    plan: &'a ActivityPlan,
    ties: HashMap<&'a str, Tie>,
    workspaces: HashMap<&'a str, Vec<UsedWorkspace>>,
    /// The entries of each agent, so that a question about a few agents looks at theirs alone.
    entries: HashMap<&'a str, Vec<(u64, &'a Entry)>>,
}

impl TaskActivity {
    /// Finds the ties of the session's agents to `plan`.
    #[must_use]
    pub fn with_plan<'a>(&'a self, plan: &'a ActivityPlan) -> PlannedActivity<'a> {
        let planned = PlanWorkspaces::new(plan);
        let workspaces = self.workspaces();
        let own: HashMap<&str, OwnTie> = workspaces
            .iter()
            .map(|(id, used)| (*id, planned.tie(used)))
            .collect();
        let ties = own
            .iter()
            .filter_map(|(id, tie)| {
                let tie = match tie {
                    OwnTie::Phase(phase) => Tie::Phase(phase.clone()),
                    OwnTie::Task(task) => Tie::Task(task.clone()),
                    OwnTie::Unclear => return None,
                    OwnTie::None => self.tie_of_helper(id, &own)?,
                };
                Some((*id, tie))
            })
            .collect();
        PlannedActivity {
            activity: self,
            plan,
            ties,
            workspaces,
            entries: self.entries_by_agent(),
        }
    }

    /// The tie of the nearest agent above `id` that has one of its own, `None` when an unclear one
    /// comes first.
    fn tie_of_helper(&self, id: &str, own: &HashMap<&str, OwnTie>) -> Option<Tie> {
        let mut passed = HashSet::from([id]);
        let mut below = id;
        loop {
            let launch = self.agents.get(below)?.record.launch.as_ref()?;
            let launcher = launch.by.as_deref()?;
            if !passed.insert(launcher) {
                return None;
            }
            match own.get(launcher)? {
                OwnTie::Task(task) => return Some(Tie::TaskHelper(task.clone())),
                OwnTie::Phase(phase) => return Some(Tie::PhaseHelper(phase.clone())),
                OwnTie::Unclear => return None,
                OwnTie::None => below = launcher,
            }
        }
    }
}

impl<'a> PlannedActivity<'a> {
    /// What the agent works for, `None` when that is unknown or nothing of the plan.
    #[must_use]
    pub fn tie(&self, agent: &str) -> Option<&Tie> {
        self.ties.get(agent)
    }

    /// The id of the task's current agent: its task agent with the latest event.
    #[must_use]
    pub fn current_agent(&self, task: &TaskId) -> Option<&'a str> {
        self.current(task).map(|agent| agent.record.id.as_str())
    }

    /// The path of the task's workspace: the recorded one, else the one named for the task that
    /// an agent tied to it entered or edited in. A recorded workspace of a fix or a review is not
    /// the task's: it stands on the task's commit, so it shows only what was done after.
    #[must_use]
    pub fn workspace(&self, task: &TaskId) -> Option<&str> {
        let phase = self
            .plan
            .phases
            .iter()
            .find(|phase| phase.id == task.phase)?;
        let recorded = phase
            .tasks
            .iter()
            .find(|planned| planned.id == task.task)?
            .workspace
            .as_deref()
            .filter(|path| !is_of_fix_or_review(path, phase));
        recorded.or_else(|| {
            let name = format!(
                "{}-task-{}",
                phase_workspace(self.plan, &task.phase),
                task.task
            );
            self.directory_named(&name, self.tied_to(task))
        })
    }

    /// The path of the phase's own workspace, as far as a coordinating agent used it.
    #[must_use]
    pub fn workspace_of_phase(&self, phase: &str) -> Option<&str> {
        let agents = self.agents_with(|tie| matches!(tie, Tie::Phase(of) if of == phase));
        self.directory_named(&phase_workspace(self.plan, phase), agents)
    }

    /// The directory called `name` that one of `agents` used, the latest of them first.
    fn directory_named(&self, name: &str, mut agents: Vec<&'a Agent>) -> Option<&str> {
        agents.sort_by_key(|agent| std::cmp::Reverse((agent.latest(), agent.record.n)));
        agents
            .iter()
            .filter_map(|agent| self.workspaces.get(agent.record.id.as_str()))
            .flatten()
            .filter(|workspace| workspace.name == name)
            .find_map(|workspace| workspace.directory.as_deref())
    }

    pub(super) const fn plan(&self) -> &'a ActivityPlan {
        self.plan
    }

    /// The entries of `agent` with their numbers, in the order of the numbers.
    pub(super) fn entries_of(&self, agent: &Agent) -> &[(u64, &'a Entry)] {
        self.entries
            .get(agent.record.id.as_str())
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn current(&self, task: &TaskId) -> Option<&'a Agent> {
        self.agents_with(|tie| matches!(tie, Tie::Task(of) if of == task))
            .into_iter()
            .max_by_key(|agent| (agent.latest(), agent.record.n))
    }

    /// The task agents of `task` and its helpers.
    pub(super) fn tied_to(&self, task: &TaskId) -> Vec<&'a Agent> {
        self.agents_with(|tie| matches!(tie, Tie::Task(of) | Tie::TaskHelper(of) if of == task))
    }

    /// The agents of `phase` itself and of its tasks, and the helpers of both.
    pub(super) fn tied_to_phase(&self, phase: &str) -> Vec<&'a Agent> {
        self.agents_with(|tie| match tie {
            Tie::Task(task) | Tie::TaskHelper(task) => task.phase == phase,
            Tie::Phase(id) | Tie::PhaseHelper(id) => id == phase,
        })
    }

    /// The agents whose tie `is_meant`, in the order in which they were first heard of.
    pub(super) fn agents_with(&self, is_meant: impl Fn(&Tie) -> bool) -> Vec<&'a Agent> {
        let mut agents: Vec<&'a Agent> = self
            .ties
            .iter()
            .filter(|(_, tie)| is_meant(tie))
            .filter_map(|(id, _)| self.activity.agents.get(*id))
            .collect();
        agents.sort_by_key(|agent| agent.record.n);
        agents
    }
}
