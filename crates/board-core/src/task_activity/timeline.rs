//! The timeline of a task, folded and in pages.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;

use super::agent::Agent;
use super::bounds::read_run;
use super::call::Call;
use super::{Entry, PlannedActivity, ReadRun, ShownCall, TaskActivity, TaskId, Tie};
use crate::session_event::Line;

/// The most lines of a [`Timeline`].
pub const MAX_LINES: usize = 500;

/// A place in a timeline, which stays the same while lines are added after it. Its text form can
/// be handed out and parsed again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cursor {
    pub(super) at: Timestamp,
    /// The place in the message, for calls that share the time of their batch.
    pub(super) place: usize,
    pub(super) number: u64,
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = self.at.as_millisecond();
        write!(f, "{at}.{}.{}", self.place, self.number)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0:?} is no place in a timeline")]
pub struct InvalidCursor(String);

impl FromStr for Cursor {
    type Err = InvalidCursor;

    fn from_str(text: &str) -> Result<Self, InvalidCursor> {
        let read = || {
            let mut parts = text.split('.');
            let cursor = Self {
                at: Timestamp::from_millisecond(parts.next()?.parse().ok()?).ok()?,
                place: parts.next()?.parse().ok()?,
                number: parts.next()?.parse().ok()?,
            };
            parts.next().is_none().then_some(cursor)
        };
        read().ok_or_else(|| InvalidCursor(text.to_owned()))
    }
}

/// A part of a task's timeline.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timeline {
    /// At most [`MAX_LINES`], the newest last.
    pub lines: Vec<TimelineLine>,
    /// Where to go on for the lines before these, `None` when there are none.
    pub earlier: Option<Cursor>,
    /// How many calls before the timeline's first line are not kept.
    pub calls_not_kept: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineLine {
    /// When it began.
    pub at: Timestamp,
    pub event: TimelineEvent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineEvent {
    Call(ShownCall),
    Reads(ReadRun),
    /// A further task agent began on the task.
    LaunchedAgain {
        agent: String,
        description: Option<Line>,
    },
    /// An agent whose turn was over goes on.
    Resumed {
        agent: String,
    },
    HelperBegan {
        agent: String,
        /// The helper that launched it, `None` when a task agent did or nothing is known of it.
        launched_by: Option<String>,
        description: Option<Line>,
    },
    /// What an agent of the session did in a message could not be read. Which one is unknown.
    BatchUnreadable,
}

/// A line with the places of its first and its last entry.
pub(super) struct FoldedLine {
    pub first: Cursor,
    pub last: Cursor,
    pub event: TimelineEvent,
}

impl FoldedLine {
    const fn new(at: Cursor, event: TimelineEvent) -> Self {
        Self {
            first: at,
            last: at,
            event,
        }
    }

    /// Takes in what its agent did next, or gives it back when that is a line of its own.
    fn add(&mut self, next: Self) -> Option<Self> {
        let Self { last, event, .. } = next;
        match (&mut self.event, event) {
            (TimelineEvent::Reads(run), TimelineEvent::Reads(next)) => run.add(&next),
            (TimelineEvent::Call(call), TimelineEvent::Call(next)) if call.goes_on_with(&next) => {
                call.add(next);
            }
            (_, event) => return Some(Self { event, ..next }),
        }
        self.last = last;
        None
    }
}

impl TaskActivity {
    pub(super) fn shown(&self, call: &Call) -> Option<ShownCall> {
        let agent = self.agents.get(call.agent.as_ref()?)?;
        call.shown(agent.settled)
    }

    /// What is known of the call that launched each agent.
    fn launches(&self) -> HashMap<&str, Launch<'_>> {
        let mut by_agent: HashMap<&str, Launch<'_>> = HashMap::new();
        for entry in self.entries.values() {
            let Entry::Call(call) = entry else {
                continue;
            };
            let Some(launched) = &call.launched else {
                continue;
            };
            let launch = by_agent.entry(launched.agent_id()).or_default();
            launch.by = call.agent.as_deref().or(launch.by);
            launch.description = call.details.description.as_ref().or(launch.description);
        }
        by_agent
    }
}

#[derive(Clone, Copy, Default)]
struct Launch<'a> {
    /// The agent that made the call.
    by: Option<&'a str>,
    /// What the call was for.
    description: Option<&'a Line>,
}

impl PlannedActivity<'_> {
    /// The newest lines of the timeline of `task`, or the newest of those before `before`.
    #[must_use]
    pub fn timeline(&self, task: &TaskId, before: Option<Cursor>) -> Timeline {
        let agents = self.tied_to(task);
        let mut lines = self.folded(&agents);
        lines.extend(self.beginnings(&agents));
        lines.extend(self.unreadable_batches(&agents));
        lines.sort_by_key(|line| line.first);
        if let Some(before) = before {
            lines.retain(|line| line.first < before);
        }
        let earlier = lines.len().saturating_sub(MAX_LINES);
        lines.drain(..earlier);
        Timeline {
            earlier: lines.first().filter(|_| earlier > 0).map(|line| line.first),
            lines: lines
                .into_iter()
                .map(|line| TimelineLine {
                    at: line.first.at,
                    event: line.event,
                })
                .collect(),
            calls_not_kept: agents.iter().map(|agent| agent.gone.calls()).sum(),
        }
    }

    /// The calls of `agents`, in the order of their beginnings.
    pub(super) fn folded(&self, agents: &[&Agent]) -> Vec<FoldedLine> {
        let mut entries: Vec<(Cursor, &Entry)> = agents
            .iter()
            .flat_map(|agent| self.entries_of(agent))
            .map(|(number, entry)| (entry.cursor(*number), *entry))
            .collect();
        entries.sort_by_key(|(at, _)| *at);

        // By agent, where its latest line is in `lines`.
        let mut latest: HashMap<&str, usize> = HashMap::new();
        let mut lines: Vec<FoldedLine> = Vec::new();
        for (at, entry) in entries {
            let event = match (read_run(entry), entry) {
                (Some(run), _) => Some(TimelineEvent::Reads(run)),
                (None, Entry::Call(call)) => self.activity.shown(call).map(TimelineEvent::Call),
                (None, _) => None,
            };
            let (Some(event), Some(agent)) = (event, entry.agent()) else {
                continue;
            };
            let line = FoldedLine::new(at, event);
            let own_line = match latest.get(agent) {
                Some(&place) => lines[place].add(line),
                None => Some(line),
            };
            if let Some(line) = own_line {
                latest.insert(agent, lines.len());
                lines.push(line);
            }
        }
        lines
    }

    fn beginnings(&self, agents: &[&Agent]) -> Vec<FoldedLine> {
        let launches = self.activity.launches();
        let is_task_agent =
            |agent: &Agent| matches!(self.tie(&agent.record.id), Some(Tie::Task(_)));
        let first_task_agent = agents
            .iter()
            .filter(|agent| is_task_agent(agent))
            .min_by_key(|agent| (agent.since(), agent.record.n))
            .map(|agent| agent.record.n);
        let is_helper = |id: &str| {
            let mut helpers = agents.iter().filter(|agent| !is_task_agent(agent));
            helpers.any(|agent| agent.record.id == id)
        };
        let mut lines = Vec::new();
        for agent in agents {
            let id = agent.record.id.as_str();
            let cursor = |at| Cursor {
                at,
                place: 0,
                number: agent.record.n,
            };
            let launch = launches.get(id).copied().unwrap_or_default();
            let description = launch.description.cloned();
            let agent_id = id.to_owned();
            let event = if !is_task_agent(agent) {
                Some(TimelineEvent::HelperBegan {
                    agent: agent_id,
                    launched_by: launch.by.filter(|by| is_helper(by)).map(str::to_owned),
                    description,
                })
            } else if first_task_agent != Some(agent.record.n) {
                Some(TimelineEvent::LaunchedAgain {
                    agent: agent_id,
                    description,
                })
            } else {
                None
            };
            if let (Some(event), Some(at)) = (event, agent.since()) {
                lines.push(FoldedLine::new(cursor(at), event));
            }
            lines.extend(agent.resumes().map(|at| {
                let agent = id.to_owned();
                FoldedLine::new(cursor(at), TimelineEvent::Resumed { agent })
            }));
        }
        lines
    }

    /// Those that fall in the time in which `agents` worked.
    fn unreadable_batches(&self, agents: &[&Agent]) -> Vec<FoldedLine> {
        let began = agents.iter().filter_map(|agent| agent.since()).min();
        let last = agents.iter().filter_map(|agent| agent.latest()).max();
        let (Some(began), Some(last)) = (began, last) else {
            return Vec::new();
        };
        self.activity
            .entries
            .iter()
            .filter(|(_, entry)| {
                matches!(entry, Entry::UnreadableBatch(at) if (began..=last).contains(&at.0))
            })
            .map(|(number, entry)| {
                FoldedLine::new(entry.cursor(*number), TimelineEvent::BatchUnreadable)
            })
            .collect()
    }
}
