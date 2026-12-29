//! One call, joined from its events by its id, and what a call counts as.
//!
//! Every change is a merge that comes to the same whatever the order of the events, and an event
//! that comes twice changes nothing.

use std::collections::BTreeSet;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::FilesAndCommands;
use super::workspace::UsedWorkspace;
use crate::session_event::{BatchCall, HookEvent, Line, SessionEvent};
use crate::time;
use crate::tool_call::{CallDetails, CommandLine, EditedFile, LaunchedAgent, WorkspaceUse};

/// The tool whose calls launch agents.
pub(super) const LAUNCH_TOOL: &str = "Agent";

/// How a call came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Running,
    /// It ended, and no event says that anything went wrong.
    Done,
    Failed,
    Interrupted,
    /// The permission rules denied it.
    Denied,
    /// The user refused it in its dialog.
    Refused,
    /// It is over, and nothing says how it ended.
    Unknown,
    /// It ran when it was last seen, and nobody saw what became of it since.
    LostSight,
}

/// What a call does, by its tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CallKind {
    Edit,
    Command,
    Read,
    Search,
    Launch,
    Other,
}

impl CallKind {
    pub fn of(tool: Option<&str>) -> Self {
        match tool {
            Some("Edit" | "Write" | "NotebookEdit") => Self::Edit,
            Some("Bash") => Self::Command,
            Some("Read") => Self::Read,
            Some("Grep" | "Glob") => Self::Search,
            Some(LAUNCH_TOOL) => Self::Launch,
            _ => Self::Other,
        }
    }

    pub const fn is_read_or_search(self) -> bool {
        matches!(self, Self::Read | Self::Search)
    }
}

/// How many calls of each kind there were, however they came out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Counts {
    pub edits: u64,
    pub commands: u64,
    pub failed_commands: u64,
    pub reads_and_searches: u64,
    pub others: u64,
}

impl Counts {
    pub const fn add(&mut self, other: Self) {
        self.edits += other.edits;
        self.commands += other.commands;
        self.failed_commands += other.failed_commands;
        self.reads_and_searches += other.reads_and_searches;
        self.others += other.others;
    }

    pub const fn calls(self) -> u64 {
        self.edits + self.commands + self.reads_and_searches + self.others
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mark {
    Failed,
    Interrupted,
    Denied,
    Refused,
    /// It entered a jj workspace.
    Entered,
}

/// That a batch named the call, which is over then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Named {
    #[serde(with = "time::millis")]
    pub at: Timestamp,
    /// Its place among the calls of its message, from 1.
    pub place: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Call {
    pub id: String,
    /// `None` for the main session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Of the workspaces only those it was to enter or edit in.
    #[serde(default, deserialize_with = "details")]
    pub details: CallDetails,
    /// Those workspaces when their paths may not be kept; `details` has none then.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pathless_workspaces: Vec<UsedWorkspace>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub began: Option<Timestamp>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub ended: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<Named>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub marks: BTreeSet<Mark>,
    #[serde(
        default,
        deserialize_with = "launched",
        skip_serializing_if = "Option::is_none"
    )]
    pub launched: Option<LaunchedAgent>,
    /// Whether it was read back from a line, so that nobody saw what became of it since.
    #[serde(skip)]
    pub is_read_back: bool,
}

impl Call {
    pub fn new(id: &str, agent: Option<&str>) -> Self {
        Self {
            id: id.to_owned(),
            agent: agent.map(str::to_owned),
            tool: None,
            details: CallDetails::default(),
            pathless_workspaces: Vec::new(),
            began: None,
            ended: None,
            duration_ms: None,
            named: None,
            marks: BTreeSet::new(),
            launched: None,
            is_read_back: false,
        }
    }

    /// Takes in its `PreToolUse`.
    pub fn begin(
        &mut self,
        event: &SessionEvent,
        details: CallDetails,
        keeps: FilesAndCommands,
        at: Timestamp,
    ) {
        self.began = Some(self.began.map_or(at, |began| began.min(at)));
        self.set_tool(event.tool.as_deref());
        self.fill_in(details, keeps);
    }

    /// Takes in its `PostToolUse` or `PostToolUseFailure`. A call can have several, each of a hook
    /// of its own.
    pub fn end(&mut self, event: &SessionEvent, at: Timestamp) {
        self.ended = Some(self.ended.map_or(at, |ended| ended.min(at)));
        self.set_tool(event.tool.as_deref());
        self.duration_ms = self.duration_ms.or(event.duration_ms);
        if event.kind() == Some(HookEvent::PostToolUseFailure) {
            self.marks.insert(if event.interrupted {
                Mark::Interrupted
            } else {
                Mark::Failed
            });
        }
        if event.entered {
            self.marks.insert(Mark::Entered);
        }
        if self.launched.is_none() {
            self.launched.clone_from(&event.launched);
        }
    }

    /// Takes in what the batch at `at` says of it.
    pub fn name(&mut self, call: &BatchCall, keeps: FilesAndCommands, named: Named) {
        self.set_tool(Some(call.tool()));
        self.fill_in(call.details.clone(), keeps);
        for (is_set, mark) in [
            (call.failed, Mark::Failed),
            (call.denied, Mark::Denied),
            (call.is_refused(), Mark::Refused),
        ] {
            if is_set {
                self.marks.insert(mark);
            }
        }
        if self.began.is_none() || self.ended.is_none() {
            self.named.get_or_insert(named);
        }
    }

    fn set_tool(&mut self, tool: Option<&str>) {
        if self.tool.is_none() {
            self.tool = tool.map(str::to_owned);
        }
    }

    fn fill_in(&mut self, mut details: CallDetails, keeps: FilesAndCommands) {
        let own = &mut self.details;
        let has_workspaces = !own.workspaces.is_empty() || !self.pathless_workspaces.is_empty();
        details
            .workspaces
            .retain(|mention| mention.how() != WorkspaceUse::Named);
        own.description = own.description.take().or(details.description);
        match keeps {
            FilesAndCommands::Keep => {
                own.file = own.file.take().or(details.file);
                own.command = own.command.take().or(details.command);
                if !has_workspaces {
                    own.workspaces = details.workspaces;
                }
            }
            FilesAndCommands::Drop if !has_workspaces => {
                self.pathless_workspaces = details
                    .workspaces
                    .iter()
                    .map(|mention| {
                        UsedWorkspace::new(mention.directory(), mention.how()).without_directory()
                    })
                    .collect();
            }
            FilesAndCommands::Drop => {}
        }
    }

    pub fn kind(&self) -> CallKind {
        CallKind::of(self.tool.as_deref())
    }

    /// Where it stands in a timeline: its time and, for calls known from their batch alone, their
    /// place there. `None` when no event gave it a time.
    pub fn position(&self) -> Option<(Timestamp, usize)> {
        self.began
            .or(self.ended)
            .map(|at| (at, 0))
            .or_else(|| self.named.map(|named| (named.at, named.place)))
    }

    /// The times of its events.
    pub fn times(&self) -> impl Iterator<Item = Timestamp> {
        [self.began, self.ended, self.named.map(|named| named.at)]
            .into_iter()
            .flatten()
    }

    /// How it came out, where `settled` is the latest event of its agent that ends every call begun
    /// before it.
    pub fn outcome(&self, settled: Option<Timestamp>) -> Outcome {
        let is_marked = |mark| self.marks.contains(&mark);
        if is_marked(Mark::Failed) {
            Outcome::Failed
        } else if is_marked(Mark::Denied) {
            Outcome::Denied
        } else if is_marked(Mark::Refused) {
            Outcome::Refused
        } else if is_marked(Mark::Interrupted) {
            Outcome::Interrupted
        } else if self.ended.is_some() {
            Outcome::Done
        } else if self.named.is_some() || self.began.is_none_or(|began| Some(began) < settled) {
            // A batch does not mark every failure, so it says no more than that the call is over.
            Outcome::Unknown
        } else if self.is_read_back {
            Outcome::LostSight
        } else {
            Outcome::Running
        }
    }

    /// The workspaces it surely entered or edited in.
    pub fn used_workspaces(&self) -> impl Iterator<Item = UsedWorkspace> {
        let went_wrong = [Mark::Failed, Mark::Interrupted, Mark::Denied, Mark::Refused]
            .iter()
            .any(|mark| self.marks.contains(mark));
        let is_over = self.ended.is_some() || self.named.is_some();
        let has_edited = self.kind() == CallKind::Edit && is_over && !went_wrong;
        let has_entered = self.marks.contains(&Mark::Entered);
        // Of those that were only named none is kept.
        self.details
            .workspaces
            .iter()
            .map(|mention| UsedWorkspace::new(mention.directory(), mention.how()))
            .chain(self.pathless_workspaces.iter().cloned())
            .filter(move |workspace| {
                if workspace.is_entered() {
                    has_entered
                } else {
                    has_edited
                }
            })
    }

    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        match self.kind() {
            CallKind::Edit => counts.edits = 1,
            CallKind::Command => {
                counts.commands = 1;
                counts.failed_commands = u64::from(self.marks.contains(&Mark::Failed));
            }
            CallKind::Read | CallKind::Search => counts.reads_and_searches = 1,
            CallKind::Launch | CallKind::Other => counts.others = 1,
        }
        counts
    }

    /// The call as it is shown, `None` for one of the main session.
    pub fn shown(&self, settled: Option<Timestamp>) -> Option<ShownCall> {
        Some(ShownCall {
            agent: self.agent.clone()?,
            tool: self.tool.clone(),
            description: self.details.description.clone(),
            file: self.details.file.clone(),
            command: self.details.command.clone(),
            began: self.began,
            ended: self.ended,
            duration_ms: self.duration_ms,
            outcome: self.outcome(settled),
            launched: self
                .launched
                .as_ref()
                .map(|launched| launched.agent_id().to_owned()),
            times: 1,
        })
    }
}

/// A call of an agent, or several edits of one file in a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownCall {
    pub agent: String,
    /// `None` when no event named it.
    pub tool: Option<String>,
    pub description: Option<Line>,
    pub file: Option<EditedFile>,
    pub command: Option<CommandLine>,
    /// Of several edits, when the first began.
    pub began: Option<Timestamp>,
    pub ended: Option<Timestamp>,
    /// As the events say it, of several edits the last one's.
    pub duration_ms: Option<u64>,
    /// Of several edits, the last one's.
    pub outcome: Outcome,
    /// The id of the agent it launched, once that is known.
    pub launched: Option<String>,
    /// How many edits of the file these are; 1 for any other call.
    pub times: u64,
}

impl ShownCall {
    #[must_use]
    pub fn is_edit(&self) -> bool {
        CallKind::of(self.tool.as_deref()) == CallKind::Edit
    }

    #[must_use]
    pub fn is_command(&self) -> bool {
        CallKind::of(self.tool.as_deref()) == CallKind::Command
    }

    /// Whether it launches an agent.
    #[must_use]
    pub fn is_launch(&self) -> bool {
        CallKind::of(self.tool.as_deref()) == CallKind::Launch
    }

    /// Whether `next`, the agent's next call, edits the same file and neither went wrong.
    pub(super) fn goes_on_with(&self, next: &Self) -> bool {
        let is_plain = |call: &Self| {
            CallKind::of(call.tool.as_deref()) == CallKind::Edit
                && matches!(
                    call.outcome,
                    Outcome::Running | Outcome::Done | Outcome::Unknown | Outcome::LostSight
                )
        };
        is_plain(self)
            && is_plain(next)
            && matches!(self.file, Some(EditedFile::InWorkspace(_)))
            && self.file == next.file
    }

    pub(super) fn add(&mut self, next: Self) {
        *self = Self {
            began: self.began.or(next.began),
            times: self.times + next.times,
            ..next
        };
    }
}

/// Reads and searches of one agent with none of its other calls between them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRun {
    pub agent: String,
    pub reads: u64,
    pub searches: u64,
    /// How many of them failed or were not allowed.
    pub failed: u64,
    #[serde(with = "time::millis")]
    pub began: Timestamp,
    /// When the last of them began.
    #[serde(with = "time::millis")]
    pub last: Timestamp,
}

impl ReadRun {
    /// The run of `call` alone, `None` when that is no read or search of an agent.
    pub(super) fn of(call: &Call) -> Option<Self> {
        let kind = call.kind();
        let (at, _) = call.position()?;
        kind.is_read_or_search().then_some(Self {
            agent: call.agent.clone()?,
            reads: u64::from(kind == CallKind::Read),
            searches: u64::from(kind == CallKind::Search),
            failed: u64::from(
                [Mark::Failed, Mark::Denied, Mark::Refused]
                    .iter()
                    .any(|mark| call.marks.contains(mark)),
            ),
            began: at,
            last: at,
        })
    }

    pub(super) fn add(&mut self, next: &Self) {
        self.reads += next.reads;
        self.searches += next.searches;
        self.failed += next.failed;
        self.began = self.began.min(next.began);
        self.last = self.last.max(next.last);
    }

    pub(super) fn counts(&self) -> Counts {
        Counts {
            reads_and_searches: self.reads + self.searches,
            ..Counts::default()
        }
    }
}

fn details<'de, D: Deserializer<'de>>(deserializer: D) -> Result<CallDetails, D::Error> {
    Value::deserialize(deserializer).map(|value| CallDetails::from_value(&value))
}

fn launched<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<LaunchedAgent>, D::Error> {
    Value::deserialize(deserializer).map(|value| LaunchedAgent::from_value(&value))
}
