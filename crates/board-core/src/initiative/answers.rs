//! What is told of the agents of one task or one phase of a plan, beside the plan itself.

use std::hash::{DefaultHasher, Hasher};

use serde::Serialize;

use super::plan::IN_PROGRESS;
use super::sentences::{AtWork, Says, ToldPlan, WaitsOn, timeline_words};
use crate::json::to_compact_text;
use crate::task_activity::{
    CallCounts, Outcome, PhaseAgents, TaskAgents, TaskId, Timeline, TimelineEvent, TimelineLine,
};
use crate::time::format_seconds;
use crate::tool_call::{CommandLine, EditedFile};

/// Facts with a stamp that changes when any of them does.
#[derive(Debug, Serialize)]
pub struct Stamped<T> {
    stamp: String,
    #[serde(flatten)]
    facts: T,
}

impl<T: Serialize> Stamped<T> {
    fn new(facts: T) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write(to_compact_text(&facts).as_bytes());
        Self {
            stamp: format!("{:016x}", hasher.finish()),
            facts,
        }
    }
}

/// What is told of one task's agents, with a part of its timeline.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineAnswer {
    reports: bool,
    setting: &'static str,
    tied: bool,
    /// Only for a task in progress.
    now: Option<Now>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_event_at: Option<String>,
    waits_on: Option<WaitsOn>,
    calls: CallCounts,
    launches: usize,
    agents: Counted<TaskAgents>,
    /// The newest last.
    lines: Vec<Line>,
    calls_not_kept: u64,
    /// What to ask with for the lines before these.
    earlier: Option<String>,
}

/// How many agents worked for one phase.
#[derive(Debug, Serialize)]
pub struct AgentsAnswer(Counted<PhaseAgents>);

#[derive(Debug, Serialize)]
struct Counted<T> {
    #[serde(flatten)]
    agents: T,
    sum: usize,
}

#[derive(Debug, Serialize)]
struct Now {
    #[serde(flatten)]
    says: Says,
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    kind: &'static str,
    at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    /// The helper that launched the one that the line is of.
    #[serde(skip_serializing_if = "Option::is_none")]
    launched_by: Option<String>,
    text: String,
    /// How many reads and searches, or edits of one file, the line stands for.
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<u64>,
    marks: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<CommandLine>,
    /// Its path in its workspace.
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
}

impl ToldPlan<'_> {
    /// What is told of the agents of `task` with `timeline`, `None` for a task that is not in the
    /// plan. `is_off` says that the setting has the files and commands of the calls dropped.
    #[must_use]
    pub fn task_timeline(
        &self,
        task: &TaskId,
        is_off: bool,
        timeline: Timeline,
    ) -> Option<Stamped<TimelineAnswer>> {
        let (told, says, at_work) = self.task(task)?;
        let summary = self.activity().tasks.get(task)?;
        let now = (told.status() == Some(IN_PROGRESS)).then(|| Now {
            says: says.clone(),
            since: at_work.and_then(|it| it.since).map(format_seconds),
        });
        Some(Stamped::new(TimelineAnswer {
            reports: self.reports(),
            setting: if is_off { "off" } else { "full" },
            tied: summary.agents.total() > 0,
            now,
            last_event_at: summary.heard.map(format_seconds),
            waits_on: at_work.and_then(|AtWork { waits_on, .. }| waits_on.clone()),
            calls: summary.calls,
            launches: summary.agents.task_agents,
            agents: Counted {
                sum: summary.agents.total(),
                agents: summary.agents.clone(),
            },
            lines: timeline.lines.into_iter().map(line).collect(),
            calls_not_kept: timeline.calls_not_kept,
            earlier: timeline.earlier.map(|cursor| cursor.to_string()),
        }))
    }

    /// How many agents worked for the phase, `None` for one that is not in the plan.
    #[must_use]
    pub fn phase_agents(&self, phase: &str) -> Option<Stamped<AgentsAnswer>> {
        if !self.has_phase(phase) {
            return None;
        }
        let agents = self.activity().phases.get(phase)?.clone();
        Some(Stamped::new(AgentsAnswer(Counted {
            sum: agents.total(),
            agents,
        })))
    }
}

fn line(TimelineLine { at, event }: TimelineLine) -> Line {
    let mut line = Line {
        kind: "unreadable",
        at: format_seconds(at),
        duration_ms: None,
        agent: None,
        launched_by: None,
        text: timeline_words(&event),
        count: None,
        marks: Vec::new(),
        command: None,
        file: None,
    };
    match event {
        TimelineEvent::Call(call) => {
            line.kind = if call.is_edit() {
                "edit"
            } else if call.is_command() {
                "command"
            } else if call.is_launch() {
                "launch"
            } else {
                "call"
            };
            line.duration_ms = call.duration_ms;
            line.count = (call.times > 1).then_some(call.times);
            line.marks.extend(outcome_mark(call.outcome));
            match call.file {
                Some(EditedFile::InWorkspace(file)) => line.file = Some(file.path().to_owned()),
                Some(EditedFile::Outside) => line.marks.push("outsideWorkspace"),
                None => {}
            }
            line.command = call.command;
            line.agent = Some(call.agent);
        }
        TimelineEvent::Reads(run) => {
            line.kind = "reads";
            line.count = Some(run.reads + run.searches);
            line.marks
                .extend(outcome_mark(Outcome::Failed).filter(|_| run.failed > 0));
            line.agent = Some(run.agent);
        }
        TimelineEvent::LaunchedAgain { agent, .. } => {
            line.kind = "launchedAgain";
            line.agent = Some(agent);
        }
        TimelineEvent::Resumed { agent } => {
            line.kind = "resumed";
            line.agent = Some(agent);
        }
        TimelineEvent::HelperBegan {
            agent, launched_by, ..
        } => {
            line.kind = "helper";
            line.agent = Some(agent);
            line.launched_by = launched_by;
        }
        TimelineEvent::BatchUnreadable => {}
    }
    line
}

const fn outcome_mark(outcome: Outcome) -> Option<&'static str> {
    match outcome {
        Outcome::Done => None,
        Outcome::Running => Some("running"),
        Outcome::Failed => Some("failed"),
        Outcome::Interrupted => Some("interrupted"),
        Outcome::Denied => Some("denied"),
        Outcome::Refused => Some("refused"),
        Outcome::Unknown | Outcome::LostSight => Some("unknown"),
    }
}
