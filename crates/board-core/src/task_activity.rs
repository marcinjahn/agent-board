//! Task activity: what the agents of a session do for the tasks of a plan, from the session's
//! events.
//!
//! An agent has a tie to a task by the workspaces it entered or edited in, or as the helper of an
//! agent that has one. The events come in any order and may come twice, so everything is judged by
//! their stamps and joined by the ids they carry.

mod agent;
mod bounds;
mod call;
mod count;
mod lines;
mod now;
mod summary;
mod tie;
mod timeline;
mod workspace;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::session_event::{DIALOG_TOOLS, HookEvent, SessionEvent};
use crate::tool_call::CallDetails;
use agent::{Agent, Moment};
use call::{Call, Counts, LAUNCH_TOOL, Named};
use workspace::{UsedWorkspace, fingerprint};

pub use agent::PermissionDialog;
pub use bounds::{MAX_AGENT_ENTRIES, MAX_AGENTS, MAX_ENTRIES};
pub use call::{Outcome, ReadRun, ShownCall};
pub use count::{AtLeast, CallCounts, PhaseAgents, TaskAgents};
pub use now::{Doing, LatestDoing, SILENT_AFTER};
pub use summary::{AgentsWork, PhaseWork, PlanSummary, TaskSummary};
pub use tie::{ActivityPhase, ActivityPlan, ActivityTask, PlannedActivity, TaskId, Tie};
pub use timeline::{Cursor, InvalidCursor, MAX_LINES, Timeline, TimelineEvent, TimelineLine};

/// Whether the file, the command and the paths of the workspaces of a call may be kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesAndCommands {
    Keep,
    /// Of a workspace only its name and a mark of its path stay.
    Drop,
}

/// Why agents of the session can be unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Missing {
    TooManyAgents,
    BeforeRestart,
}

/// One entry of the timelines, or a launch by the main session, which no timeline shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Entry {
    Call(Box<Call>),
    /// Reads and searches that are not kept one by one any more.
    Reads(ReadRun),
    UnreadableBatch(Moment),
}

impl Entry {
    fn agent(&self) -> Option<&str> {
        match self {
            Self::Call(call) => call.agent.as_deref(),
            Self::Reads(run) => Some(&run.agent),
            Self::UnreadableBatch(_) => None,
        }
    }

    fn cursor(&self, number: u64) -> Cursor {
        let (at, place) = match self {
            Self::Call(call) => call.position().unwrap_or_default(),
            Self::Reads(run) => (run.began, 0),
            Self::UnreadableBatch(at) => (at.0, 0),
        };
        Cursor { at, place, number }
    }

    /// The times of the events it was made of, as far as it still tells them.
    fn times(&self) -> Vec<Timestamp> {
        match self {
            Self::Call(call) => call.times().collect(),
            Self::Reads(run) => vec![run.began, run.last],
            Self::UnreadableBatch(at) => vec![at.0],
        }
    }

    fn counts(&self) -> Counts {
        match self {
            Self::Call(call) => call.counts(),
            Self::Reads(run) => run.counts(),
            Self::UnreadableBatch(_) => Counts::default(),
        }
    }

    fn used_workspaces(&self) -> impl Iterator<Item = UsedWorkspace> {
        let call = match self {
            Self::Call(call) => Some(call),
            _ => None,
        };
        call.into_iter().flat_map(|call| call.used_workspaces())
    }
}

/// What the lines handed out so far do not say yet.
#[derive(Debug, Clone, Default)]
struct Unwritten {
    reports_every_call: bool,
    missing: BTreeSet<Missing>,
    agents: BTreeSet<String>,
    entries: BTreeSet<u64>,
    /// By the number of an entry, those it took the place of.
    replaced: BTreeMap<u64, Vec<u64>>,
    /// By their agent, the entries that went.
    gone: BTreeMap<Option<String>, Vec<u64>>,
}

/// The task activity of one session.
#[derive(Debug, Clone, Default)]
pub struct TaskActivity {
    agents: HashMap<String, Agent>,
    /// By number, in the order in which they were first heard of.
    entries: BTreeMap<u64, Entry>,
    /// The numbers of the entries of calls, by call id.
    calls: HashMap<String, u64>,
    last_number: u64,
    reports_every_call: bool,
    missing: BTreeSet<Missing>,
    /// Marks of the ids of the latest calls that have no entry any more, so that a late event does
    /// not make a new one.
    forgotten_calls: VecDeque<u64>,
    unwritten: Unwritten,
}

impl TaskActivity {
    /// The activity of a session of which earlier events were lost in a restart.
    #[must_use]
    pub fn begun_anew() -> Self {
        let missing = BTreeSet::from([Missing::BeforeRestart]);
        Self {
            unwritten: Unwritten {
                missing: missing.clone(),
                ..Unwritten::default()
            },
            missing,
            ..Self::default()
        }
    }

    /// Whether the session sends an event of every call, so that a call it told nothing of was
    /// not made.
    #[must_use]
    pub const fn reports_every_call(&self) -> bool {
        self.reports_every_call
    }

    /// How many agents and entries are kept, each of which is about one line.
    #[must_use]
    pub fn kept(&self) -> usize {
        self.agents.len() + self.entries.len()
    }

    /// Takes in an event of the session.
    pub fn record(&mut self, event: &SessionEvent, keeps: FilesAndCommands) {
        // As the lines write it, so that reading them back changes nothing.
        let at = Timestamp::from_millisecond(event.at.as_millisecond()).unwrap_or(event.at);
        if event.unreadable {
            self.record_unreadable(at);
            return;
        }
        if !self.reports_every_call && tells_that_every_call_is_reported(event) {
            self.reports_every_call = true;
            self.unwritten.reports_every_call = true;
        }
        let kind = event.kind();
        if let Some(id) = event.agent_id.as_deref() {
            let Some(agent) = self.agent(id) else {
                return;
            };
            agent.see(at);
            match kind {
                Some(HookEvent::SubagentStart) => agent.start(at),
                Some(HookEvent::SubagentStop) => agent.stop(at),
                Some(HookEvent::PermissionRequest) => agent.ask(event, at),
                Some(HookEvent::PostToolBatch) => agent.settle(at),
                _ => {}
            }
        }
        match kind {
            Some(
                HookEvent::PreToolUse | HookEvent::PostToolUse | HookEvent::PostToolUseFailure,
            ) => self.record_call(event, keeps, at),
            Some(HookEvent::PostToolBatch) => self.record_batch(event, keeps, at),
            _ => {}
        }
        self.keep_within_bounds(event.agent_id.as_deref());
    }

    fn record_unreadable(&mut self, at: Timestamp) {
        let entry = Entry::UnreadableBatch(Moment(at));
        if !self.entries.values().any(|known| *known == entry) {
            let number = self.next_number();
            self.entries.insert(number, entry);
            self.unwritten.entries.insert(number);
            self.keep_within_bounds(None);
        }
    }

    fn record_call(&mut self, event: &SessionEvent, keeps: FilesAndCommands, at: Timestamp) {
        let Some(id) = event.call_id.as_deref() else {
            return;
        };
        let agent = event.agent_id.as_deref();
        let is_launch = event.tool.as_deref() == Some(LAUNCH_TOOL) || event.launched.is_some();
        self.change_call(id, agent, agent.is_some() || is_launch, |call| {
            if event.kind() == Some(HookEvent::PreToolUse) {
                let details = CallDetails {
                    description: event.description.clone(),
                    workspaces: event.workspaces.clone(),
                    file: event.file.clone(),
                    command: event.command.clone(),
                };
                call.begin(event, details, keeps, at);
            } else {
                call.end(event, at);
            }
        });
        if let Some(launched) = &event.launched
            && let Some(helper) = self.agent(launched.agent_id())
        {
            helper.link(agent, at);
        }
    }

    fn record_batch(&mut self, event: &SessionEvent, keeps: FilesAndCommands, at: Timestamp) {
        let agent = event.agent_id.as_deref();
        for (index, named) in event.batch.iter().enumerate() {
            if let Some(id) = named.call_id() {
                let place = index + 1;
                self.change_call(id, agent, agent.is_some(), |call| {
                    call.name(named, keeps, Named { at, place });
                });
            }
        }
    }

    /// Changes the call `id`, which is made first when it is not known and `is_kept`.
    fn change_call(
        &mut self,
        id: &str,
        agent: Option<&str>,
        is_kept: bool,
        change: impl FnOnce(&mut Call),
    ) {
        let known = self.calls.get(id).copied();
        if known.is_none() && (!is_kept || self.forgotten_calls.contains(&fingerprint(id))) {
            return;
        }
        let number = known.unwrap_or_else(|| {
            let number = self.next_number();
            self.calls.insert(id.to_owned(), number);
            self.entries
                .insert(number, Entry::Call(Box::new(Call::new(id, agent))));
            number
        });
        let Some(Entry::Call(call)) = self.entries.get_mut(&number) else {
            return;
        };
        let before = call.clone();
        change(call);
        if *call != before {
            self.unwritten.entries.insert(number);
        }
    }

    /// The agent `id`, made when it is not known. `None` when there are too many already.
    fn agent(&mut self, id: &str) -> Option<&mut Agent> {
        if !self.agents.contains_key(id) {
            if self.agents.len() >= MAX_AGENTS {
                if self.missing.insert(Missing::TooManyAgents) {
                    self.unwritten.missing.insert(Missing::TooManyAgents);
                }
                return None;
            }
            let number = self.next_number();
            self.agents.insert(id.to_owned(), Agent::new(id, number));
        }
        self.unwritten.agents.insert(id.to_owned());
        self.agents.get_mut(id)
    }

    const fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    fn outcome(&self, call: &Call) -> Outcome {
        let agent = call.agent.as_ref().and_then(|id| self.agents.get(id));
        call.outcome(agent.and_then(|agent| agent.settled))
    }

    /// Every workspace each agent entered or edited in, by agent id.
    fn workspaces(&self) -> HashMap<&str, Vec<UsedWorkspace>> {
        let mut workspaces: HashMap<&str, Vec<UsedWorkspace>> = self
            .agents
            .iter()
            .map(|(id, agent)| (id.as_str(), agent.record.workspaces.clone()))
            .collect();
        for entry in self.entries.values() {
            if let Some(list) = entry.agent().and_then(|id| workspaces.get_mut(id)) {
                for workspace in entry.used_workspaces() {
                    UsedWorkspace::add_to(list, workspace);
                }
            }
        }
        workspaces
    }

    /// The entries of each agent with their numbers, by agent id.
    fn entries_by_agent(&self) -> HashMap<&str, Vec<(u64, &Entry)>> {
        let mut entries: HashMap<&str, Vec<(u64, &Entry)>> = HashMap::new();
        for (number, entry) in &self.entries {
            if let Some(agent) = entry.agent() {
                entries.entry(agent).or_default().push((*number, entry));
            }
        }
        entries
    }
}

/// Whether only a session that sends an event of every call sends this one.
fn tells_that_every_call_is_reported(event: &SessionEvent) -> bool {
    let Some(kind) = event.kind() else {
        return false;
    };
    if kind == HookEvent::SubagentStart {
        return true;
    }
    let Some(tool) = event.tool.as_deref() else {
        return false;
    };
    let is_dialog = DIALOG_TOOLS.contains(&tool);
    match kind {
        HookEvent::PreToolUse => !is_dialog && tool != "Bash" && tool != LAUNCH_TOOL,
        HookEvent::PostToolUse => !is_dialog && tool != "Bash",
        HookEvent::PostToolUseFailure => tool != "Bash",
        _ => false,
    }
}

#[cfg(test)]
mod tests;
