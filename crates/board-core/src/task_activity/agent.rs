//! What is known of one agent beside its calls.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::call::Counts;
use super::workspace::UsedWorkspace;
use crate::session_event::{Line, SessionEvent};
use crate::time;

/// The most starts that are kept of an agent, the latest.
const MAX_STARTS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Moment(#[serde(with = "time::millis")] pub Timestamp);

/// The call that launched an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Launch {
    /// `None` for the main session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When the call that told of it ended.
    #[serde(with = "time::millis")]
    pub at: Timestamp,
}

/// What of an agent is written to a line: no path and no text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AgentRecord {
    /// Its number, given like those of the entries.
    pub n: u64,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<Launch>,
    /// `None` for one known only from the call that launched it.
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub first: Option<Timestamp>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub last: Option<Timestamp>,
    /// The times of its `SubagentStart` events, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub starts: Vec<Moment>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub first_stop: Option<Timestamp>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_stop: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<UsedWorkspace>,
}

impl AgentRecord {
    /// Whether a line of `self` would say the same as one of `other`, the last event aside.
    fn is_written_as(&self, other: &Self) -> bool {
        self.launch == other.launch
            && self.first == other.first
            && self.starts == other.starts
            && self.first_stop == other.first_stop
            && self.last_stop == other.last_stop
            && self.workspaces.len() == other.workspaces.len()
            && self
                .workspaces
                .iter()
                .zip(&other.workspaces)
                .all(|(own, others)| own.is_written_as(others))
    }
}

/// An open permission dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionDialog {
    pub since: Timestamp,
    pub tool: Option<String>,
    pub description: Option<Line>,
}

#[derive(Debug, Clone)]
pub(super) struct Agent {
    /// Its workspaces are those of calls that are not kept any more, or that a line told of.
    pub record: AgentRecord,
    pub dialog: Option<PermissionDialog>,
    /// Its latest event that ends every call it began before.
    pub settled: Option<Timestamp>,
    /// Counts of its calls that are not kept.
    pub gone: Counts,
    written: Option<AgentRecord>,
    /// The latest of its events that the lines tell of.
    told_last: Option<Timestamp>,
}

impl Agent {
    pub fn new(id: &str, n: u64) -> Self {
        Self {
            record: AgentRecord {
                n,
                id: id.to_owned(),
                launch: None,
                first: None,
                last: None,
                starts: Vec::new(),
                first_stop: None,
                last_stop: None,
                workspaces: Vec::new(),
            },
            dialog: None,
            settled: None,
            gone: Counts::default(),
            written: None,
            told_last: None,
        }
    }

    /// Takes in a line of it, which says all the earlier ones did.
    pub fn read(&mut self, record: AgentRecord) {
        let seen = [self.record.first, self.record.last];
        self.written = Some(record.clone());
        self.record = record;
        for at in [self.record.first, self.record.last]
            .into_iter()
            .chain(seen)
            .flatten()
        {
            self.read_event(at);
        }
    }

    /// Notes an event at `at` that a line tells of. What became of the calls begun before it was
    /// not seen.
    pub fn read_event(&mut self, at: Timestamp) {
        self.see(at);
        self.settle(at);
        self.told(at);
    }

    /// Notes that the call which ended at `at`, one of `by`, launched it.
    pub fn link(&mut self, by: Option<&str>, at: Timestamp) {
        match &mut self.record.launch {
            Some(launch) if launch.by.as_deref() == by => launch.at = launch.at.min(at),
            Some(_) => {}
            none => {
                *none = Some(Launch {
                    by: by.map(str::to_owned),
                    at,
                });
            }
        }
    }

    /// Notes that it had an event at `at`.
    pub fn see(&mut self, at: Timestamp) {
        let record = &mut self.record;
        record.first = Some(record.first.map_or(at, |first| first.min(at)));
        record.last = record.last.max(Some(at));
        self.dialog.take_if(|dialog| dialog.since < at);
    }

    pub fn start(&mut self, at: Timestamp) {
        let starts = &mut self.record.starts;
        if let Err(place) = starts.binary_search(&Moment(at)) {
            starts.insert(place, Moment(at));
            starts.drain(..starts.len().saturating_sub(MAX_STARTS));
        }
    }

    pub fn stop(&mut self, at: Timestamp) {
        let record = &mut self.record;
        record.first_stop = Some(record.first_stop.map_or(at, |stop| stop.min(at)));
        record.last_stop = record.last_stop.max(Some(at));
        self.settle(at);
    }

    pub fn settle(&mut self, at: Timestamp) {
        self.settled = self.settled.max(Some(at));
    }

    /// Opens the dialog of the event at `at`, unless a later event has closed it already.
    pub fn ask(&mut self, event: &SessionEvent, at: Timestamp) {
        if self.record.last <= Some(at) && self.dialog.is_none() {
            self.dialog = Some(PermissionDialog {
                since: at,
                tool: event.tool.clone(),
                description: event.description.clone(),
            });
        }
    }

    /// Since when its turn is over.
    pub fn ended(&self) -> Option<Timestamp> {
        let stop = self.record.last_stop?;
        let is_resumed = self
            .record
            .starts
            .last()
            .is_some_and(|start| start.0 > stop);
        (!is_resumed).then_some(stop)
    }

    /// When it was started again after a turn had ended.
    pub fn resumes(&self) -> impl Iterator<Item = Timestamp> {
        let first_stop = self.record.first_stop;
        self.record
            .starts
            .iter()
            .map(|start| start.0)
            .filter(move |start| first_stop.is_some_and(|stop| *start > stop))
    }

    /// When it was first heard of.
    pub fn since(&self) -> Option<Timestamp> {
        self.record
            .first
            .or_else(|| self.record.launch.as_ref().map(|launch| launch.at))
    }

    pub fn latest(&self) -> Option<Timestamp> {
        self.record.last.or_else(|| self.since())
    }

    /// Notes that a line tells of its event at `at`.
    pub fn told(&mut self, at: Timestamp) {
        self.told_last = self.told_last.max(Some(at));
    }

    /// Has the next line say all of it, whatever the lines so far say.
    pub fn forget_lines(&mut self) {
        self.written = None;
        self.told_last = None;
    }

    /// What a line has to say of it now, where `workspaces` are all it used, or `None` when the
    /// lines say it already.
    pub fn take_unwritten(&mut self, workspaces: Vec<UsedWorkspace>) -> Option<AgentRecord> {
        let record = AgentRecord {
            workspaces,
            ..self.record.clone()
        };
        let is_known = self
            .written
            .as_ref()
            .is_some_and(|written| written.is_written_as(&record));
        if is_known && self.record.last <= self.told_last {
            return None;
        }
        self.told_last = self.record.last;
        self.written = Some(record.clone());
        Some(record)
    }
}
