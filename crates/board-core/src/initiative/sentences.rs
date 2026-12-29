//! Says of every phase and task of a plan what it is doing and whom it waits for.
//!
//! The sentences and their order are those of `docs/initiative-plan.md`: the first that applies
//! wins, so the order of the calls in [`Case::phase_says`] and [`Case::task_row`] is the rule.
//!
//! A narrow row cuts a sentence at its end, so one that warns of quiet, tells of silence or of a
//! step that is not planned says that before it names a task.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use super::groups::{Group, Groups};
use super::plan::{
    COMPLETED, IN_PROGRESS, LeftOut, NowLine, PhaseFields, Plan, PlannedPhase, ShownProblem,
    Summary, TEXT_CHARS, Task, TasksFile, cut,
};
use crate::commit_address::CommitAddress;
use crate::derived_state::{Condition, YourTurnReason};
use crate::pull_request::PullRequest;
use crate::session_event::Line;
use crate::task_activity::{
    Doing, Outcome, PhaseWork, PlanSummary, ReadRun, ShownCall, TaskId, TaskSummary, TimelineEvent,
};
use crate::task_changes::CommitId;
use crate::time::format_seconds;

/// A split into tasks that is older than this is taken to have stopped unfinished.
const SPLIT_IS_LATE_AFTER: SignedDuration = SignedDuration::from_hours(24);
/// How long a phase in progress is quiet until it says that nothing works on it.
const NOTHING_WORKS_AFTER: SignedDuration = SignedDuration::from_mins(10);

const PENDING: &str = "pending";
const VERIFICATION: &str = "verification";
const USER: &str = "user";
const DELIVERY: &str = "delivery";
const MERGED: &str = "merged";
const DEPLOYED: &str = "deployed";

/// What a task's row says while nothing is known of what its agents do.
const IN_PROGRESS_WORDS: &str = "in progress";
const PERMISSION_WORDS: &str = "a permission in the terminal";
/// Keeps a number on one line with its unit.
const NO_BREAK_SPACE: char = '\u{a0}';

/// What is known of the session that named the initiative.
#[derive(Debug, Clone)]
pub struct SessionFacts {
    pub live: bool,
    /// Its derived state, if it has one.
    pub condition: Option<Condition>,
    /// When it came into that condition.
    pub since: Option<Timestamp>,
    /// Its items that wait for the user and name a phase, in the board's order.
    pub open_items: Vec<OpenItem>,
    /// Its items that the user handed back and that name a task, in the board's order.
    pub handed_back: Vec<HandedBackItem>,
    /// What its agents do for the tasks and phases of the plan.
    pub activity: Arc<PlanSummary>,
    /// Whether the setting has the files and commands of its agents' calls dropped.
    pub activity_is_off: bool,
    /// The host's time zone, for the times in sentences.
    pub zone: TimeZone,
}

impl Default for SessionFacts {
    fn default() -> Self {
        Self {
            live: false,
            condition: None,
            since: None,
            open_items: Vec::new(),
            handed_back: Vec::new(),
            activity: Arc::default(),
            activity_is_off: false,
            zone: TimeZone::UTC,
        }
    }
}

/// Why a session is not at work.
#[derive(Debug, Clone, Copy)]
enum Stop {
    Ended,
    Idle,
}

impl Stop {
    const fn words(self) -> &'static str {
        match self {
            Self::Ended => "its session has ended",
            Self::Idle => "its session is idle",
        }
    }
}

impl SessionFacts {
    /// `None` while the session is at work, or may be for all that is known.
    fn stop(&self) -> Option<Stop> {
        if !self.live {
            return Some(Stop::Ended);
        }
        matches!(self.condition, Some(Condition::YourTurn(_))).then_some(Stop::Idle)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenItem {
    /// The id of the phase the item names.
    pub phase: String,
    /// The id of the task of that phase the item names, if it names one.
    pub task: Option<String>,
    pub title: String,
}

/// An item that the user ticked or answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandedBackItem {
    /// The id of the phase the item names.
    pub phase: String,
    /// The id of the task of that phase the item names.
    pub task: String,
    pub act: UserAct,
    pub is_open: bool,
}

/// What the user did to hand an item back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserAct {
    /// Ticked an action.
    Did,
    /// Answered a decision.
    Answered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestState {
    Open,
    Merged,
    /// Closed without being merged.
    Closed,
}

/// The checks of a commit or a pull request taken together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    Passing,
    Running,
    Failing,
    NoneReported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestAnswer {
    pub state: PullRequestState,
    pub checks: Checks,
    /// The commit its branch ends at, if GitHub named one.
    pub head: Option<CommitId>,
}

/// What GitHub said, by address. What an address without an answer names is not known.
#[derive(Debug, Clone, Default)]
pub struct GithubAnswers {
    /// By the URL in lower case, since GitHub takes owners and repositories in any letter case.
    pull_requests: HashMap<String, PullRequestAnswer>,
    /// By the URL.
    commits: HashMap<String, Checks>,
}

impl GithubAnswers {
    /// Keeps the answer for a pull request; `None` makes its state not known.
    pub fn set_pull_request(&mut self, address: &PullRequest, answer: Option<PullRequestAnswer>) {
        set(&mut self.pull_requests, pull_request_key(address), answer);
    }

    /// Keeps the checks of a commit; `None` makes them not known.
    pub fn set_commit(&mut self, address: &CommitAddress, checks: Option<Checks>) {
        set(&mut self.commits, address.url(), checks);
    }

    #[must_use]
    pub fn pull_request(&self, address: &PullRequest) -> Option<PullRequestAnswer> {
        self.pull_requests.get(&pull_request_key(address)).cloned()
    }

    #[must_use]
    pub fn commit(&self, address: &CommitAddress) -> Option<Checks> {
        self.commits.get(&address.url()).copied()
    }

    fn pull_request_at(&self, url: &str) -> Option<PullRequestAnswer> {
        self.pull_request(&PullRequest::from_url(url)?)
    }
}

fn pull_request_key(address: &PullRequest) -> String {
    address.url().to_ascii_lowercase()
}

fn set<T>(answers: &mut HashMap<String, T>, key: String, answer: Option<T>) {
    match answer {
        Some(answer) => answers.insert(key, answer),
        None => answers.remove(&key),
    };
}

/// What GitHub has to be asked for a plan, each address once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GithubAddresses {
    pub pull_requests: Vec<PullRequest>,
    /// Those of `pull_requests` whose checks the plan tells too, and not only their state.
    pub checked_pull_requests: Vec<PullRequest>,
    pub commits: Vec<CommitAddress>,
}

/// What a phase or a task says of itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub(super) struct Says {
    pub text: String,
    pub mark: Mark,
}

impl Says {
    fn with_short(self, short: impl Into<String>) -> PhaseSays {
        PhaseSays {
            says: self,
            short: short.into(),
        }
    }

    fn short_as_text(self) -> PhaseSays {
        let short = self.text.clone();
        self.with_short(short)
    }
}

/// What a phase says of itself, in full and in short.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub(super) struct PhaseSays {
    #[serde(flatten)]
    says: Says,
    /// For a row that has its status and its tasks beside it: only what those do not tell, which
    /// may be nothing. No title in it is cut.
    short: String,
}

/// What a task says of itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
struct TaskSays {
    #[serde(flatten)]
    says: Says,
    #[serde(flatten)]
    lasting: Option<Lasting>,
}

impl From<Says> for TaskSays {
    fn from(says: Says) -> Self {
        Self {
            says,
            lasting: None,
        }
    }
}

/// A sentence that ends in how long it has been true, in its two halves, so that a reader can count
/// the time by itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
struct Lasting {
    /// The sentence without the time.
    short: String,
    since: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(rename_all = "lowercase")]
pub(super) enum Mark {
    Done,
    Running,
    Waiting,
    Open,
    Warn,
    Other,
}

impl Mark {
    fn says(self, text: impl Into<String>) -> Says {
        Says {
            text: text.into(),
            mark: self,
        }
    }

    /// `short`, which has been true since `since`, followed by the minutes until `now`.
    fn says_lasting(self, short: String, since: Timestamp, now: Timestamp) -> TaskSays {
        TaskSays {
            says: self.says(format!("{short}{}", for_minutes(since, now))),
            lasting: Some(Lasting {
                short,
                since: format_seconds(since),
            }),
        }
    }
}

/// Whom the agents of a task wait for.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum WaitsOn {
    /// The user, at a permission dialog in the terminal.
    Permission {
        since: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    /// The coordinating agent, which has not recorded the report of the task's agent.
    Record { since: String },
}

/// What belongs to a row's sentence about the task's agents and is no part of the plan's answer.
#[derive(Debug, Clone)]
pub(super) struct AtWork {
    /// Since when the sentence is true, or when the agents were last heard.
    pub since: Option<Timestamp>,
    pub waits_on: Option<WaitsOn>,
}

/// What a task says, and what belongs to that where it tells of the task's agents.
struct Row {
    /// What the task says by itself, which its phase and its timeline go by.
    says: TaskSays,
    /// What the plan shows in place of that: what the task waits for, told by an open item or by
    /// the plan's own line.
    shown_instead: Option<Says>,
    at_work: Option<AtWork>,
    /// Since when nothing has been heard of the task's agents, if that is long.
    silent_since: Option<Timestamp>,
}

impl From<Says> for Row {
    fn from(says: Says) -> Self {
        Self {
            says: says.into(),
            shown_instead: None,
            at_work: None,
            silent_since: None,
        }
    }
}

impl Row {
    /// What follows the task's title in the sentence of its phase.
    fn line(&self) -> String {
        let text = &self.says.says.text;
        match &self.at_work {
            Some(_) if text != IN_PROGRESS_WORDS => format!(" · {text}"),
            _ => String::new(),
        }
    }

    fn waits_for_permission(&self) -> bool {
        let waits_on = self.at_work.as_ref().and_then(|it| it.waits_on.as_ref());
        matches!(waits_on, Some(WaitsOn::Permission { .. }))
    }
}

/// The row of a task whose agents are as `summary` has them.
fn of_agents(summary: &TaskSummary, now: Timestamp) -> Row {
    let running = |text: String| TaskSays::from(Mark::Running.says(text));
    let heard = |since| AtWork {
        since,
        waits_on: None,
    };
    let doing = summary.doing.at(now);
    let silent_since = match doing {
        Doing::Silent { since } => Some(since),
        _ => None,
    };
    let (says, at_work) = match doing {
        Doing::WaitsForPermission { dialog, .. } => {
            let waits_on = WaitsOn::Permission {
                since: format_seconds(dialog.since),
                tool: dialog.tool,
                description: dialog.description.as_ref().map(line_text),
            };
            let at_work = AtWork {
                since: Some(dialog.since),
                waits_on: Some(waits_on),
            };
            (waits_for_you(PERMISSION_WORDS).into(), at_work)
        }
        Doing::Reported { since, .. } => {
            let short = "its agent has reported, not recorded yet".to_owned();
            let waits_on = WaitsOn::Record {
                since: format_seconds(since),
            };
            let at_work = AtWork {
                since: Some(since),
                waits_on: Some(waits_on),
            };
            (Mark::Running.says_lasting(short, since, now), at_work)
        }
        Doing::Runs(call) => {
            let what = call.description.as_ref().map_or_else(
                || {
                    if call.is_launch() {
                        "an agent".to_owned()
                    } else {
                        "a command".to_owned()
                    }
                },
                line_text,
            );
            let says = match call.began {
                Some(began) => Mark::Running.says_lasting(what, began, now),
                None => running(what),
            };
            (says, heard(call.began))
        }
        Doing::Silent { since } => (
            Mark::Other.says(silence_words(since, now)).into(),
            heard(Some(since)),
        ),
        Doing::ReadAndSearched { calls, .. } => (running(read_words(calls)), heard(summary.heard)),
        Doing::Called(call) => {
            let text = last_call_words(&call).unwrap_or_else(|| IN_PROGRESS_WORDS.to_owned());
            (running(text), heard(summary.heard))
        }
        Doing::NothingKnown => (running(IN_PROGRESS_WORDS.to_owned()), heard(None)),
    };
    Row {
        says,
        shown_instead: None,
        at_work: Some(at_work),
        silent_since,
    }
}

fn silence_words(since: Timestamp, now: Timestamp) -> String {
    format!("nothing heard for {}", minutes(whole_minutes(since, now)))
}

/// "14:05", with its date before it when that is not the day of `now` in the `zone`.
fn clock_time(at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
    let at = at.to_zoned_datetime(zone.clone());
    let format = if at.date() == now.to_zoned_datetime(zone.clone()).date() {
        "%H:%M"
    } else {
        "%Y-%m-%d %H:%M"
    };
    at.strftime(format).to_string()
}

fn line_text(line: &Line) -> String {
    line.as_str().to_owned()
}

fn whole_minutes(since: Timestamp, now: Timestamp) -> i64 {
    now.duration_since(since).as_secs() / 60
}

/// " · 6 min", or nothing for less than a minute.
fn for_minutes(since: Timestamp, now: Timestamp) -> String {
    match whole_minutes(since, now) {
        ..=0 => String::new(),
        count => format!(" · {}", minutes(count)),
    }
}

fn minutes(count: i64) -> String {
    format!("{count}{NO_BREAK_SPACE}min")
}

/// Joins two parts of a task's row so that no line of it begins or ends with the dot: the page
/// gets one sentence and may wrap it at any ordinary space.
fn kept_in_line(first: &str, second: &str) -> String {
    format!("{first}{NO_BREAK_SPACE}·{NO_BREAK_SPACE}{second}")
}

fn read_words(calls: u64) -> String {
    match calls {
        1 => "read a file".to_owned(),
        calls => format!("read {calls} files"),
    }
}

/// What a call was, `None` for one of which not even the tool is known.
fn call_words(call: &ShownCall) -> Option<String> {
    if call.is_edit() {
        return Some("edited a file".to_owned());
    }
    let description = call.description.as_ref().map(line_text);
    description.or_else(|| Some(format!("used {}", call.tool.as_ref()?)))
}

/// What a row says of the last call. A description alone would read like that of a call that still
/// runs, so that of one that is over is marked as such, and of one that may still run only that it
/// began.
fn last_call_words(call: &ShownCall) -> Option<String> {
    match &call.description {
        Some(description) if !call.is_edit() => {
            let description = description.as_str();
            Some(match call.outcome {
                Outcome::Running => description.to_owned(),
                Outcome::LostSight => format!("started: {description}"),
                _ => format!("last: {description}"),
            })
        }
        _ => call_words(call),
    }
}

/// What a line of a task's timeline says.
pub(super) fn timeline_words(event: &TimelineEvent) -> String {
    let described = |description: &Option<Line>, otherwise: &str| {
        description
            .as_ref()
            .map_or_else(|| otherwise.to_owned(), line_text)
    };
    match event {
        TimelineEvent::Call(call) => call_words(call).unwrap_or_else(|| "a call".to_owned()),
        TimelineEvent::Reads(ReadRun {
            reads, searches, ..
        }) => read_words(reads + searches),
        TimelineEvent::LaunchedAgain { description, .. } => {
            described(description, "launched again")
        }
        TimelineEvent::Resumed { .. } => "an agent went on".to_owned(),
        TimelineEvent::HelperBegan { description, .. } => described(description, "a helper began"),
        TimelineEvent::BatchUnreadable => "a message could not be read".to_owned(),
    }
}

/// A [`Plan`] with what each of its phases and tasks says, serialised as the page gets it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToldPlan<'a> {
    #[serde(skip)]
    plan: &'a Plan,
    #[serde(skip)]
    activity: Arc<PlanSummary>,
    /// Whether the session reports what its agents do at all.
    #[serde(skip)]
    reports: bool,
    slug: &'a str,
    stamp: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    changed: Option<&'a str>,
    left_out: Option<LeftOut>,
    problem: Option<&'a ShownProblem>,
    phases: Vec<ToldPhase<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToldPhase<'a> {
    #[serde(flatten)]
    fields: &'a PhaseFields,
    tasks: Option<Vec<ToldTask<'a>>>,
    #[serde(flatten)]
    file: &'a TasksFile,
    /// Only for a completed phase, as the key of the order; it may be an estimate.
    #[serde(skip_serializing_if = "Option::is_none")]
    ended: Option<&'a str>,
    /// The blockers that keep a phase from starting, for every phase that is not completed.
    #[serde(skip_serializing_if = "Option::is_none")]
    waits_for: Option<Vec<String>>,
    /// Since when the phase is being split into tasks, only while it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    split_started_at: Option<String>,
    says: PhaseSays,
}

#[derive(Debug, Serialize)]
struct ToldTask<'a> {
    #[serde(flatten)]
    task: &'a Task,
    /// What its row shows.
    says: TaskSays,
    /// What it says by itself.
    #[serde(skip)]
    own: Says,
    #[serde(skip)]
    at_work: Option<AtWork>,
}

impl Plan {
    /// The plan with what is true of its phases and tasks at `now`, for the session that named it.
    #[must_use]
    pub fn told<'a>(
        &'a self,
        session: &SessionFacts,
        github: &GithubAnswers,
        now: Timestamp,
    ) -> ToldPlan<'a> {
        let blockers = Blockers::of(self, github);
        let facts = Facts {
            session,
            github,
            now,
            gates_differ: blockers.gates_differ(&self.phases),
            blockers,
        };
        let phases: Vec<_> = self.phases.iter().map(|phase| facts.told(phase)).collect();
        ToldPlan {
            plan: self,
            activity: Arc::clone(&session.activity),
            // Only a session with a hook set has a state, which its end may take away again.
            reports: session.condition.is_some() || session.activity.has_activity,
            slug: &self.slug,
            stamp: stamp(&self.stamp, &phases),
            changed: self.changed.as_deref(),
            left_out: self.left_out,
            problem: self.problem.as_ref(),
            phases,
        }
    }

    /// What [`told`](Self::told) needs to know of GitHub for this plan.
    #[must_use]
    pub fn github_addresses(&self) -> GithubAddresses {
        let mut addresses = GithubAddresses::default();
        for phase in &self.phases {
            let is_open = phase.status() != Some(COMPLETED);
            if let Some(url) = &phase.fields.pr_url
                && let Some(address) = PullRequest::from_url(url)
            {
                if is_open
                    && phase.fields.commit_url.is_none()
                    && !addresses.checked_pull_requests.contains(&address)
                {
                    addresses.checked_pull_requests.push(address.clone());
                }
                if !addresses.pull_requests.contains(&address) {
                    addresses.pull_requests.push(address);
                }
            }
            if is_open
                && let Some(address) = &phase.fields.commit_url
                && !addresses.commits.contains(address)
            {
                addresses.commits.push(address.clone());
            }
        }
        addresses
    }
}

impl ToldPlan<'_> {
    /// The summary of the plan, with the same stamp and with what the current phase says.
    #[must_use]
    pub fn summary(&self) -> Summary {
        let current = self
            .phases
            .iter()
            .find(|phase| phase.fields.status.as_deref() == Some(IN_PROGRESS));
        let groups = Groups::count(self.phases.iter().map(|phase| {
            let status = phase.fields.status.as_deref();
            Group::of(status, &phase.says.says)
        }));
        self.plan.summary().telling(
            self.stamp.clone(),
            groups,
            current.map(|phase| phase.says.clone()),
        )
    }

    pub(super) fn activity(&self) -> &PlanSummary {
        &self.activity
    }

    pub(super) const fn reports(&self) -> bool {
        self.reports
    }

    pub(super) fn has_phase(&self, id: &str) -> bool {
        self.phases.iter().any(|phase| phase.fields.id == id)
    }

    /// The task with what it says by itself and what belongs to that, `None` for one that is not
    /// in the plan.
    pub(super) fn task(&self, id: &TaskId) -> Option<(&Task, &Says, Option<&AtWork>)> {
        self.phases
            .iter()
            .filter(|phase| phase.fields.id == id.phase)
            .flat_map(|phase| phase.tasks.iter().flatten())
            .find(|told| told.task.id == id.task)
            .map(|told| (told.task, &told.own, told.at_work.as_ref()))
    }
}

/// A stamp of the plan with the stamp `plan`, everything its phases and tasks show, what its
/// phases wait for, which an answer of GitHub alone can change, and since when they are being
/// split.
fn stamp(plan: &str, phases: &[ToldPhase<'_>]) -> String {
    let mut hasher = DefaultHasher::new();
    plan.hash(&mut hasher);
    for phase in phases {
        phase.says.hash(&mut hasher);
        phase.waits_for.hash(&mut hasher);
        phase.split_started_at.hash(&mut hasher);
        for task in phase.tasks.iter().flatten() {
            task.says.hash(&mut hasher);
        }
    }
    format!("{:016x}", hasher.finish())
}

fn is_unmerged(phase: &PlannedPhase, github: &GithubAnswers) -> bool {
    let url = phase.fields.pr_url.as_deref();
    url.and_then(|url| github.pull_request_at(url))
        .is_some_and(|answer| answer.state != PullRequestState::Merged)
}

/// How a blocker stands, from the best to the worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    /// Completed, or no longer part of the plan.
    Finished,
    Unfinished,
}

impl Standing {
    /// How what is part of the plan stands with this status.
    fn of(status: Option<&str>) -> Self {
        match status {
            Some(COMPLETED) => Self::Finished,
            _ => Self::Unfinished,
        }
    }
}

/// How the entries of a list stand, by id.
struct Standings<'a>(HashMap<&'a str, Standing>);

impl<'a> Standings<'a> {
    /// Of several entries with one id the worst counts.
    fn of(entries: impl Iterator<Item = (&'a str, Standing)>) -> Self {
        let mut standings = HashMap::new();
        for (id, standing) in entries {
            standings
                .entry(id)
                .and_modify(|worst: &mut Standing| *worst = standing.max(*worst))
                .or_insert(standing);
        }
        Self(standings)
    }

    /// An id that no entry has is unfinished.
    fn get(&self, id: &str) -> Standing {
        self.0.get(id).copied().unwrap_or(Standing::Unfinished)
    }

    fn unfinished<'b>(&self, ids: &'b [String]) -> Vec<&'b str> {
        distinct(ids)
            .filter(|id| self.get(id) == Standing::Unfinished)
            .collect()
    }
}

/// What the phases that a phase waits for have to be before it can start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    Completed,
    Merged,
    Deployed,
}

impl Gate {
    fn of(phase: &PhaseFields) -> Self {
        match phase.upstream_gate.as_deref() {
            Some(MERGED) => Self::Merged,
            Some(DEPLOYED) => Self::Deployed,
            _ => Self::Completed,
        }
    }
}

/// How the phases of a plan stand as blockers of others.
struct Blockers<'a> {
    phases: Standings<'a>,
    /// The ids of the phases whose pull request GitHub says is not merged.
    unmerged: HashSet<&'a str>,
}

impl<'a> Blockers<'a> {
    fn of(plan: &'a Plan, github: &GithubAnswers) -> Self {
        let phases = plan
            .phases
            .iter()
            .map(|phase| (phase.fields.id.as_str(), Standing::of(phase.status())));
        let dropped = plan
            .dropped
            .iter()
            .map(|id| (id.as_str(), Standing::Finished));
        Self {
            phases: Standings::of(phases.chain(dropped)),
            unmerged: plan
                .phases
                .iter()
                .filter(|phase| is_unmerged(phase, github))
                .map(|phase| phase.fields.id.as_str())
                .collect(),
        }
    }

    /// The blockers that keep `phase` from starting, by themselves or by its gate.
    fn holding_back(&self, phase: &PhaseFields) -> Vec<String> {
        let until_merged = Gate::of(phase) == Gate::Merged;
        distinct(&phase.blocked_by)
            .filter(|id| match self.phases.get(id) {
                Standing::Finished => until_merged && self.unmerged.contains(id),
                Standing::Unfinished => true,
            })
            .map(str::to_owned)
            .collect()
    }

    /// Whether the pending ones of `phases` that wait for others do so with more than one gate.
    fn gates_differ(&self, phases: &[PlannedPhase]) -> bool {
        let mut gates = phases
            .iter()
            .filter(|phase| phase.status() == Some(PENDING))
            .filter(|phase| !self.holding_back(&phase.fields).is_empty())
            .map(|phase| Gate::of(&phase.fields));
        gates
            .next()
            .is_some_and(|first| gates.any(|gate| gate != first))
    }
}

/// What the rule knows beside the phase it is asked about.
struct Facts<'a, 'f> {
    session: &'f SessionFacts,
    github: &'f GithubAnswers,
    /// The time the plan is told at.
    now: Timestamp,
    blockers: Blockers<'a>,
    /// A gate that all waiting phases share tells nothing of any one of them.
    gates_differ: bool,
}

impl<'a> Facts<'a, '_> {
    fn told(&self, phase: &'a PlannedPhase) -> ToldPhase<'a> {
        let tasks = phase.tasks.as_deref().unwrap_or_default();
        let case = Case {
            facts: self,
            phase,
            tasks,
            standings: Standings::of(
                tasks
                    .iter()
                    .map(|task| (task.id.as_str(), Standing::of(task.status())))
                    .chain(
                        phase
                            .dropped
                            .iter()
                            .map(|task| (task.id.as_str(), Standing::Finished)),
                    ),
            ),
            waits_for: self.blockers.holding_back(&phase.fields),
        };
        let rows: Vec<_> = case.tasks.iter().map(|task| case.task_row(task)).collect();
        let says = case.phase_says(&rows);
        let tasks = phase.tasks.as_ref().map(|tasks| {
            let told = |(task, row): (&'a Task, Row)| ToldTask {
                task,
                own: row.says.says.clone(),
                says: row.shown_instead.map_or(row.says, TaskSays::from),
                at_work: row.at_work,
            };
            tasks.iter().zip(rows).map(told).collect()
        });
        let split_started_at = case.being_split_since().map(format_seconds);
        ToldPhase {
            fields: &phase.fields,
            tasks,
            file: &phase.file,
            ended: phase.ended(),
            waits_for: (phase.status() != Some(COMPLETED)).then_some(case.waits_for),
            split_started_at,
            says,
        }
    }
}

/// A step of the user's that the user has done while its task is still unfinished in the plan.
#[derive(Debug, Clone, Copy)]
struct UnrecordedStep {
    act: UserAct,
    /// Whether any item of the step is closed.
    is_closed: bool,
}

/// A phase with what the sentences about it and its tasks are decided from.
struct Case<'a, 'f> {
    facts: &'f Facts<'a, 'f>,
    phase: &'a PlannedPhase,
    /// Those that are part of the plan: none for a phase that is not split into tasks, and none
    /// for one whose tasks were all dropped.
    tasks: &'a [Task],
    standings: Standings<'a>,
    waits_for: Vec<String>,
}

impl Case<'_, '_> {
    fn phase_says(&self, rows: &[Row]) -> PhaseSays {
        if let Some(problem) = &self.phase.file.problem {
            return Mark::Warn.says(problem).short_as_text();
        }
        match self.phase.status() {
            Some(COMPLETED) => self
                .done_with_tasks_left()
                .or_else(|| self.done_with_pull_request())
                .unwrap_or_else(|| Mark::Done.says("done").with_short("")),
            Some(PENDING) => self
                .started_all_the_same()
                .or_else(|| self.waits_for_phases())
                .unwrap_or_else(|| self.not_started()),
            Some(IN_PROGRESS) => self
                .started_too_early()
                .or_else(|| self.not_split())
                .or_else(|| self.has_unrecorded_steps())
                .or_else(|| self.waits_for_decision())
                .or_else(|| self.waits_for_user_task())
                .or_else(|| waits_for_permission(rows))
                .or_else(|| self.waits_for_ci())
                .or_else(|| self.waits_as_written())
                .or_else(|| self.nothing_works())
                .or_else(|| self.works(rows))
                .or_else(|| self.waits_for_item())
                .or_else(|| self.next_task())
                .unwrap_or_else(|| self.next_step_not_planned()),
            status => as_written(status).short_as_text(),
        }
    }

    fn task_row(&self, task: &Task) -> Row {
        let before_all = self
            .done_or_up_to_the_user(task)
            .or_else(|| self.delivery_waits_for_ci(task));
        if let Some(says) = before_all {
            return says.into();
        }
        let row = self.own_row(task);
        if row.waits_for_permission() {
            return row;
        }
        Row {
            shown_instead: self
                .task_waits_for_item(task)
                .or_else(|| self.task_waits_as_written(task)),
            ..row
        }
    }

    fn done_or_up_to_the_user(&self, task: &Task) -> Option<Says> {
        if let Some(step) = self.unrecorded_step(task) {
            let mark = self.mark_of_unrecorded(step.is_closed);
            return Some(mark.says(match step.act {
                UserAct::Did => "done by you, not recorded",
                UserAct::Answered => "answered by you, not recorded",
            }));
        }
        if task.status() == Some(COMPLETED) {
            Some(Mark::Done.says("done"))
        } else if awaits_decision(task) {
            Some(decision_awaited())
        } else if self.is_in_progress() && self.is_ready_for_user(task) {
            Some(Mark::Waiting.says("waits for you"))
        } else {
            None
        }
    }

    fn delivery_waits_for_ci(&self, task: &Task) -> Option<Says> {
        let delivers = task.status() == Some(IN_PROGRESS) && is_of_type(task, DELIVERY);
        delivers
            .then(|| self.checks_not_green())
            .flatten()
            .map(|checks| checks.says)
    }

    /// What the task says by itself: what its agents do, whom it waits for by the plan, or since
    /// when it is ready.
    fn own_row(&self, task: &Task) -> Row {
        match task.status() {
            Some(IN_PROGRESS) => self
                .agents_at_work(task)
                .filter(|_| !is_of_type(task, DELIVERY))
                .map_or_else(
                    || self.in_progress_or_stopped().into(),
                    |summary| of_agents(summary, self.facts.now),
                ),
            Some(PENDING) => self
                .waits_for_tasks(task)
                .or_else(|| self.ready(task))
                .unwrap_or_else(|| Mark::Open.says("not started"))
                .into(),
            status => as_written(status).into(),
        }
    }

    /// That an open item asks the user for something the task needs.
    fn task_waits_for_item(&self, task: &Task) -> Option<Says> {
        let can_go_on = task.status() == Some(IN_PROGRESS) || self.is_ready(task);
        if !self.is_in_progress() || !can_go_on {
            return None;
        }
        self.open_items_on(task)
            .next()
            .map(|item| waits_for_you(&item.title))
    }

    /// What the plan itself says the phase waits for, on the tasks that this holds up: those in
    /// progress, or without one the task that would be next.
    fn task_waits_as_written(&self, task: &Task) -> Option<Says> {
        let line = self.standing_line()?;
        let is_held_up = if self.in_progress().next().is_some() {
            task.status() == Some(IN_PROGRESS)
        } else {
            let next = self.tasks.iter().find(|task| self.is_ready(task));
            next.is_some_and(|next| std::ptr::eq(next, task))
        };
        is_held_up.then(|| {
            let text = line.text.trim();
            let text = text.strip_suffix('.').unwrap_or(text);
            let since = self.clock_time(line.since);
            Mark::Waiting.says(kept_in_line(text, &format!("since {since}")))
        })
    }

    /// The plan's own line on what the phase waits for, while the phase is in progress and the
    /// line holds.
    fn standing_line(&self) -> Option<&NowLine> {
        let line = self.phase.now.as_ref()?;
        (self.is_in_progress() && self.still_holds(line)).then_some(line)
    }

    /// What a task that could start says, `None` for one that could not.
    fn ready(&self, task: &Task) -> Option<Says> {
        if !self.is_in_progress() || !self.is_ready(task) {
            return None;
        }
        let since = self.ready_since(task);
        let ready = since.map_or_else(
            || "ready".to_owned(),
            |since| format!("ready since {}", self.clock_time(since)),
        );
        let text = if let Some(stop) = self.facts.session.stop() {
            kept_in_line(&ready, stop.words())
        } else if since.is_some_and(|since| self.is_left_without_a_reason(since)) {
            format!("{ready}, not started; the plan does not say why")
        } else {
            ready
        };
        Some(Mark::Open.says(text))
    }

    /// Since when nothing in the plan keeps the task, which is ready, from starting: the end of
    /// its last blocker, or the start of the phase for one that waited for none. `None` when any
    /// of these times is not known or is ahead.
    fn ready_since(&self, task: &Task) -> Option<Timestamp> {
        let is_past = |at: &Timestamp| *at <= self.facts.now;
        let ends: Option<Vec<_>> = self
            .tasks
            .iter()
            .filter(|other| other.status() == Some(COMPLETED))
            .filter(|other| task.blocked_by.contains(&other.id))
            .map(|blocker| blocker.completed_at().filter(is_past))
            .collect();
        ends?
            .into_iter()
            .max()
            .or_else(|| self.phase.started_at().filter(is_past))
    }

    /// Whether a task that is ready since `ready_since` has long been left alone by a session at
    /// work, and nothing the board knows of tells why.
    fn is_left_without_a_reason(&self, ready_since: Timestamp) -> bool {
        let session = self.facts.session;
        let is_working = session.live && matches!(session.condition, Some(Condition::Working(_)));
        let last_change = self.recorded_times().fold(ready_since, Timestamp::max);
        let waits_for_user = |task: &Task| {
            awaits_decision(task)
                || self.unrecorded_step(task).is_some()
                || self.is_ready_for_user(task)
        };
        is_working
            && self.facts.now.duration_since(last_change) >= NOTHING_WORKS_AFTER
            && self.in_progress().next().is_none()
            && !self.tasks.iter().any(waits_for_user)
            && self.standing_line().is_none()
            && self.open_item().is_none()
    }

    fn is_in_progress(&self) -> bool {
        self.phase.status() == Some(IN_PROGRESS)
    }

    fn clock_time(&self, at: Timestamp) -> String {
        clock_time(at, self.facts.now, &self.facts.session.zone)
    }

    /// What a task in progress says while nothing is known of its agents: nobody works on it when
    /// its session does not.
    fn in_progress_or_stopped(&self) -> Says {
        self.facts.session.stop().map_or_else(
            || Mark::Running.says(IN_PROGRESS_WORDS),
            |stop| Mark::Other.says(stop.words()),
        )
    }

    /// What is known of the agents of `task`, `None` while none has a tie to it or the session is
    /// not at work.
    fn agents_at_work(&self, task: &Task) -> Option<&TaskSummary> {
        let session = self.facts.session;
        if session.stop().is_some() {
            return None;
        }
        let id = TaskId::new(&self.phase.fields.id, &task.id);
        session
            .activity
            .tasks
            .get(&id)
            .filter(|summary| summary.agents.total() > 0)
    }

    fn done_with_tasks_left(&self) -> Option<PhaseSays> {
        let left: Vec<_> = self.tasks_left().map(|task| task.id.as_str()).collect();
        (!left.is_empty()).then(|| {
            let tasks = are_not("Task", &left);
            Mark::Warn
                .says(format!("marked done, but {tasks}"))
                .short_as_text()
        })
    }

    /// A pull request at an address that GitHub cannot be asked about is one of unknown state.
    fn done_with_pull_request(&self) -> Option<PhaseSays> {
        let url = self.phase.fields.pr_url.as_deref()?;
        let answer = self.facts.github.pull_request_at(url);
        let text = match answer.map(|answer| answer.state) {
            Some(PullRequestState::Merged) => return None,
            Some(PullRequestState::Open) => "done, pull request not merged",
            Some(PullRequestState::Closed) => "done, pull request closed",
            None => "done, state of the pull request not known",
        };
        Some(Mark::Done.says(text).short_as_text())
    }

    fn started_all_the_same(&self) -> Option<PhaseSays> {
        let first = |status| self.tasks.iter().find(|task| task.status() == Some(status));
        let (task, doing) = first(IN_PROGRESS)
            .map(|task| (task, "in progress"))
            .or_else(|| first(COMPLETED).map(|task| (task, "done")))?;
        let id = &task.id;
        Some(
            Mark::Warn
                .says(format!("marked not started, but Task {id} is {doing}"))
                .short_as_text(),
        )
    }

    fn waits_for_phases(&self) -> Option<PhaseSays> {
        let are = match self.waits_for.as_slice() {
            [] => return None,
            [_] => "is",
            _ => "are",
        };
        let (gate, short_gate) = match Gate::of(&self.phase.fields) {
            Gate::Merged => (" to be merged", format!(" {are} merged")),
            Gate::Deployed => (" to be deployed", format!(" {are} deployed")),
            Gate::Completed => ("", String::new()),
        };
        let short_gate = if self.facts.gates_differ {
            short_gate
        } else {
            String::new()
        };
        let phases = named("Phase", &self.waits_for);
        let short_blockers = joined(&self.waits_for, &format!(" and{NO_BREAK_SPACE}"));
        let (split, short_split) = self.missing_split_endings();
        Some(
            Mark::Waiting
                .says(format!("waiting for {phases}{gate}{split}"))
                .with_short(format!("after {short_blockers}{short_gate}{short_split}")),
        )
    }

    fn not_started(&self) -> PhaseSays {
        let (split, short_split) = self.missing_split_endings();
        Mark::Open
            .says(format!("not started{split}"))
            .with_short(format!("not started{short_split}"))
    }

    fn started_too_early(&self) -> Option<PhaseSays> {
        let blocked_by = &self.phase.fields.blocked_by;
        let unfinished = self.facts.blockers.phases.unfinished(blocked_by);
        (!unfinished.is_empty()).then(|| {
            let phases = are_not("Phase", &unfinished);
            Mark::Warn
                .says(format!("in progress, but {phases} done"))
                .short_as_text()
        })
    }

    fn not_split(&self) -> Option<PhaseSays> {
        let words = self.missing_split()?.words();
        let text = format!("in progress, {words}");
        Some(match self.facts.session.stop() {
            Some(stop) => Mark::Other
                .says(text)
                .with_short(format!("{words} · {}", stop.words())),
            None => Mark::Running.says(text).with_short(words),
        })
    }

    fn has_unrecorded_steps(&self) -> Option<PhaseSays> {
        let steps: Vec<_> = self
            .tasks
            .iter()
            .filter_map(|task| Some((task, self.unrecorded_step(task)?)))
            .collect();
        let ((task, first), others) = steps.split_first()?;
        let mark = self.mark_of_unrecorded(steps.iter().any(|(_, step)| step.is_closed));
        let verb = match first.act {
            UserAct::Did => "did",
            UserAct::Answered => "answered",
        };
        let id = &task.id;
        let more = and_more(others.len());
        let short = match (first.act, others.len()) {
            (UserAct::Answered, 0) => "you answered, not recorded yet".to_owned(),
            (_, 0) => format!("you {verb} Task {id}, not recorded yet"),
            (_, others) => {
                format!("you {verb} Task {id} and{NO_BREAK_SPACE}{others} more, not recorded yet")
            }
        };
        Some(
            mark.says(format!(
                "you {verb} Task {id}{more}, but the session has not recorded it"
            ))
            .with_short(short),
        )
    }

    fn waits_for_decision(&self) -> Option<PhaseSays> {
        self.tasks
            .iter()
            .any(awaits_decision)
            .then(|| decision_awaited().short_as_text())
    }

    fn waits_for_user_task(&self) -> Option<PhaseSays> {
        let task = self
            .tasks
            .iter()
            .find(|task| self.is_ready_for_user(task))?;
        Some(waits_for_you(&name_of(task)).short_as_text())
    }

    fn waits_for_ci(&self) -> Option<PhaseSays> {
        let delivers = self.in_progress().any(|task| is_of_type(task, DELIVERY));
        let delivered =
            self.phase.fields.commit_url.is_some() && self.tasks_left().next().is_none();
        (delivers || delivered)
            .then(|| self.checks_not_green())
            .flatten()
    }

    /// What the plan itself says the phase waits for, while that holds.
    fn waits_as_written(&self) -> Option<PhaseSays> {
        let line = self.phase.now.as_ref()?;
        self.still_holds(line)
            .then(|| Mark::Waiting.says(&line.text).short_as_text())
    }

    /// Whether nothing has happened in the tasks of the phase since the line was written. Its
    /// coordinating agents do not count: one of them writes the line, and is heard of right after.
    /// Recorded times are in whole seconds, so what happened in the same second may have come after
    /// it.
    fn still_holds(&self, line: &NowLine) -> bool {
        let written = line.since.as_second();
        line.since <= self.facts.now
            && self.recorded_times().all(|at| at.as_second() < written)
            && self
                .agents_of_tasks_heard()
                .is_none_or(|at| at <= line.since)
    }

    /// When the plan says that tasks of the phase started and finished, dropped ones included.
    fn recorded_times(&self) -> impl Iterator<Item = Timestamp> {
        self.tasks
            .iter()
            .chain(&self.phase.dropped)
            .flat_map(|task| [task.started_at(), task.completed_at()])
            .flatten()
    }

    fn agents_work(&self) -> Option<&PhaseWork> {
        let id = &self.phase.fields.id;
        self.facts.session.activity.work.get(id)
    }

    /// When an agent of a task of the phase, or a helper of one, was last heard of, which is now
    /// while a call of one runs.
    fn agents_of_tasks_heard(&self) -> Option<Timestamp> {
        let work = self.agents_work()?.of_tasks;
        if work.has_running_call {
            Some(self.facts.now)
        } else {
            work.heard
        }
    }

    /// That nobody works on the phase, once that has lasted.
    fn nothing_works(&self) -> Option<PhaseSays> {
        let now = self.facts.now;
        let since = self.quiet_since()?;
        if now.duration_since(since) < NOTHING_WORKS_AFTER {
            return None;
        }
        let at = clock_time(since, now, &self.facts.session.zone);
        let in_progress: Vec<_> = self.in_progress().collect();
        let left_alone = match in_progress.as_slice() {
            [] => String::new(),
            [task] => format!(" · {}", id_and_title(task)),
            tasks => format!(" · {} tasks in progress", tasks.len()),
        };
        let short = format!("nothing has worked on this since {at}");
        Some(
            Mark::Warn
                .says(format!("{short}{left_alone}"))
                .with_short(short),
        )
    }

    /// Since when nobody works on the phase, `None` when somebody may or the board cannot know.
    fn quiet_since(&self) -> Option<Timestamp> {
        let session = self.facts.session;
        let can_know = !session.activity_is_off && session.activity.reports_every_call;
        let is_idle = matches!(session.stop(), Some(Stop::Idle));
        // Which background tasks still run is told only when a turn finishes.
        let may_run_unseen = matches!(
            session.condition,
            Some(Condition::YourTurn(
                YourTurnReason::Error | YourTurnReason::Interrupted
            ))
        );
        if !can_know || !is_idle || may_run_unseen || self.open_item().is_some() {
            return None;
        }
        let stopped = session.since?;
        let work = self.agents_work()?.all;
        // Of a call lost sight of no end is ever seen. It is over once the session has stopped
        // working after it began.
        let may_still_run = work.lost_sight_of.is_some_and(|began| began >= stopped);
        if work.has_running_call || may_still_run {
            return None;
        }
        let latest = work.heard?.max(stopped);
        Some(self.recorded_times().fold(latest, Timestamp::max))
    }

    fn works(&self, rows: &[Row]) -> Option<PhaseSays> {
        let in_progress: Vec<_> = self
            .tasks
            .iter()
            .zip(rows)
            .filter(|(task, _)| task.status() == Some(IN_PROGRESS))
            .collect();
        let ((first, row), others) = in_progress.split_first()?;
        let first = name_of(first);
        let more = and_more(others.len());
        if let Some(stop) = self.facts.session.stop() {
            let stopped = stop.words();
            return Some(
                Mark::Other
                    .says(format!("{stopped} · {first}{more}"))
                    .with_short(stopped),
            );
        }
        let count = in_progress.len();
        // `None` as soon as one of them is not silent.
        let silences: Option<Vec<_>> = in_progress
            .iter()
            .map(|(_, row)| row.silent_since)
            .collect();
        if let Some(latest) = silences.and_then(|silences| silences.into_iter().max()) {
            let silent = if others.is_empty() {
                first
            } else {
                format!("{count} tasks")
            };
            let silence = silence_words(latest, self.facts.now);
            return Some(
                Mark::Other
                    .says(format!("{silence} · {silent}"))
                    .with_short(silence),
            );
        }
        let has_agents = self
            .in_progress()
            .any(|task| self.agents_at_work(task).is_some());
        let text = if !has_agents {
            format!("working: {first}{more}")
        } else if others.is_empty() {
            format!("working: {first}{}", row.line())
        } else {
            format!("working: {count} tasks")
        };
        // The mark alone says that somebody works.
        Some(Mark::Running.says(text).with_short(""))
    }

    fn waits_for_item(&self) -> Option<PhaseSays> {
        self.open_item().map(|item| {
            waits_for_you(&cut(&item.title, TEXT_CHARS))
                .with_short(waits_for_you_words(&item.title))
        })
    }

    /// The first item that waits for the user and names the phase.
    fn open_item(&self) -> Option<&OpenItem> {
        let mut items = self.facts.session.open_items.iter();
        items.find(|item| item.phase == self.phase.fields.id)
    }

    /// The items that wait for the user and name `task`.
    fn open_items_on(&self, task: &Task) -> impl Iterator<Item = &OpenItem> {
        let items = self.facts.session.open_items.iter();
        items.filter(|item| {
            item.phase == self.phase.fields.id && item.task.as_ref() == Some(&task.id)
        })
    }

    fn next_task(&self) -> Option<PhaseSays> {
        let task = self
            .tasks_left()
            .find(|task| self.is_ready(task))
            .or_else(|| self.tasks_left().next())?;
        Some(
            Mark::Open
                .says(format!("next: {}", id_and_title(task)))
                .with_short(format!("next: Task {}", task.id)),
        )
    }

    /// For a phase without a task left. Of the finished tasks it names the one that finished last,
    /// by the recorded times, or else by the order of the plan.
    fn next_step_not_planned(&self) -> PhaseSays {
        let finished = || {
            self.tasks
                .iter()
                .filter(|task| task.status() == Some(COMPLETED))
        };
        let last_timed = finished()
            .filter_map(|task| Some((task, task.completed_at()?)))
            .max_by_key(|(_, at)| *at);
        let last = if let Some((task, at)) = last_timed {
            let at = clock_time(at, self.facts.now, &self.facts.session.zone);
            format!("{} finished at {at}", id_and_title(task))
        } else if let Some(task) = finished().next_back() {
            format!("{} finished", id_and_title(task))
        } else {
            "no task is left".to_owned()
        };
        let short = "next step not planned yet";
        Mark::Open
            .says(format!("{short} · {last}"))
            .with_short(short)
    }

    fn waits_for_tasks(&self, task: &Task) -> Option<Says> {
        let blockers = self.standings.unfinished(&task.blocked_by);
        (!blockers.is_empty())
            .then(|| Mark::Waiting.says(format!("waiting for {}", named("Task", &blockers))))
    }

    /// What the checks of the phase's commit say, without one those of its pull request. `None`
    /// when they are green or there is nothing to ask for.
    fn checks_not_green(&self) -> Option<PhaseSays> {
        let github = self.facts.github;
        let fields = &self.phase.fields;
        let checks = match (&fields.commit_url, &fields.pr_url) {
            (Some(address), _) => github.commit(address),
            (None, Some(url)) => github.pull_request_at(url).map(|answer| answer.checks),
            (None, None) => return None,
        };
        Some(match checks {
            Some(Checks::Passing) => return None,
            Some(Checks::Running) => Mark::Waiting
                .says("waits for CI: running")
                .with_short("waits for CI"),
            Some(Checks::Failing) => Mark::Warn.says("CI failed").short_as_text(),
            Some(Checks::NoneReported) => {
                Mark::Waiting.says("no checks reported yet").short_as_text()
            }
            None => Mark::Waiting
                .says("waits for CI: state not known")
                .short_as_text(),
        })
    }

    fn tasks_left(&self) -> impl Iterator<Item = &Task> {
        self.tasks
            .iter()
            .filter(|task| Standing::of(task.status()) == Standing::Unfinished)
    }

    fn in_progress(&self) -> impl Iterator<Item = &Task> {
        self.tasks
            .iter()
            .filter(|task| task.status() == Some(IN_PROGRESS))
    }

    /// The step of the user's that `task` stands for, if the user has done it and the plan does
    /// not say so. An item that asks for it anew means that it is still to be done.
    fn unrecorded_step(&self, task: &Task) -> Option<UnrecordedStep> {
        if !self.is_in_progress()
            || !is_of_type(task, USER)
            || Standing::of(task.status()) != Standing::Unfinished
        {
            return None;
        }
        let phase = &self.phase.fields.id;
        let session = self.facts.session;
        if self.open_items_on(task).next().is_some() {
            return None;
        }
        let mut items = session
            .handed_back
            .iter()
            .filter(|item| item.phase == *phase && item.task == task.id);
        let first = items.next()?;
        Some(UnrecordedStep {
            act: first.act,
            is_closed: !first.is_open || items.any(|item| !item.is_open),
        })
    }

    /// The mark of unrecorded steps, of which `is_closed` tells whether an item of any is closed.
    /// A session at work may yet record them.
    fn mark_of_unrecorded(&self, is_closed: bool) -> Mark {
        if is_closed && self.facts.session.stop().is_some() {
            Mark::Warn
        } else {
            Mark::Waiting
        }
    }

    fn is_ready(&self, task: &Task) -> bool {
        matches!(task.status(), Some(PENDING | IN_PROGRESS))
            && self.waits_for.is_empty()
            && self.standings.unfinished(&task.blocked_by).is_empty()
    }

    fn is_ready_for_user(&self, task: &Task) -> bool {
        is_of_type(task, USER) && self.is_ready(task)
    }

    /// Whether the phase has tasks, be they part of the plan or not.
    fn is_split(&self) -> bool {
        !self.tasks.is_empty() || !self.phase.dropped.is_empty()
    }

    /// Since when the phase is being split into tasks, if it is.
    fn being_split_since(&self) -> Option<Timestamp> {
        let can_be_split = matches!(self.phase.status(), Some(PENDING | IN_PROGRESS));
        self.phase
            .split_started_at
            .filter(|_| can_be_split && !self.is_split())
    }

    /// `None` for a phase that is split.
    fn missing_split(&self) -> Option<MissingSplit> {
        if self.is_split() {
            return None;
        }
        Some(match self.being_split_since() {
            None => MissingSplit::NotBegun,
            Some(since) if self.facts.now.duration_since(since) > SPLIT_IS_LATE_AFTER => {
                MissingSplit::Late
            }
            Some(_) => MissingSplit::Underway,
        })
    }

    /// What the sentence of a phase that is not started ends with, in its text and in its short
    /// form. That it is merely not split is nothing the short form has to say.
    fn missing_split_endings(&self) -> (String, String) {
        let Some(split) = self.missing_split() else {
            return Default::default();
        };
        let words = split.words();
        let short = match split {
            MissingSplit::NotBegun => String::new(),
            MissingSplit::Underway | MissingSplit::Late => format!(" · {words}"),
        };
        (format!(", {words}"), short)
    }
}

/// How it stands with the split of a phase that has no tasks yet.
#[derive(Debug, Clone, Copy)]
enum MissingSplit {
    NotBegun,
    Underway,
    Late,
}

impl MissingSplit {
    const fn words(self) -> &'static str {
        match self {
            Self::NotBegun => "not split into tasks yet",
            Self::Underway => "being split into tasks",
            Self::Late => "its split into tasks is not finished",
        }
    }
}

fn is_of_type(task: &Task, name: &str) -> bool {
    task.r#type.as_deref() == Some(name)
}

/// Whether the task is a review with findings that nobody has decided on. Any decision but the
/// word that stands for a missing one is a decision.
fn awaits_decision(task: &Task) -> bool {
    is_of_type(task, VERIFICATION)
        && task.outcome.as_deref().is_some_and(|it| it != "passed")
        && task.decision.as_deref().is_none_or(|it| it == "pending")
}

fn waits_for_permission(rows: &[Row]) -> Option<PhaseSays> {
    rows.iter()
        .any(Row::waits_for_permission)
        .then(|| waits_for_you(PERMISSION_WORDS).with_short(waits_for_you_words("a permission")))
}

fn decision_awaited() -> Says {
    waits_for_you("the decision on the review")
}

fn waits_for_you(what: &str) -> Says {
    Mark::Waiting.says(waits_for_you_words(what))
}

fn waits_for_you_words(what: &str) -> String {
    format!("waits for you: {what}")
}

fn as_written(status: Option<&str>) -> Says {
    let text = status.filter(|status| !status.is_empty());
    Mark::Other.says(text.map_or_else(|| "no status".to_owned(), |text| text.replace('_', " ")))
}

/// `None` for a title that is blank.
fn title_of(task: &Task) -> Option<&str> {
    task.title
        .as_deref()
        .filter(|title| !title.trim().is_empty())
}

/// The task's title, or its id for one without a title.
fn name_of(task: &Task) -> String {
    title_of(task).map_or_else(|| format!("Task {}", task.id), str::to_owned)
}

/// "Task 17 Fix Pane Keys", or "Task 17" for one without a title.
fn id_and_title(task: &Task) -> String {
    let title = title_of(task).map_or_else(String::new, |title| format!(" {title}"));
    format!("Task {}{title}", task.id)
}

/// " and 2 more", or nothing for no others.
fn and_more(others: usize) -> String {
    match others {
        0 => String::new(),
        others => format!(" and {others} more"),
    }
}

/// "Task 13 is not", "Tasks 13 and 14 are not".
fn are_not(noun: &str, ids: &[&str]) -> String {
    let are = if ids.len() == 1 { "is" } else { "are" };
    format!("{} {are} not", named(noun, ids))
}

/// "Task 4", "Tasks 4 and 5", "Tasks 4, 5 and 6".
fn named<T: AsRef<str>>(noun: &str, ids: &[T]) -> String {
    let plural = if ids.len() == 1 { "" } else { "s" };
    format!("{noun}{plural} {}", joined(ids, " and "))
}

/// The ids with commas between them, and with `last` before the last one.
fn joined<T: AsRef<str>>(ids: &[T], last: &str) -> String {
    let mut text = String::new();
    for (index, id) in ids.iter().enumerate() {
        if index > 0 {
            text.push_str(if index + 1 == ids.len() { last } else { ", " });
        }
        text.push_str(id.as_ref());
    }
    text
}

/// The ids without repetitions, in their order.
fn distinct(ids: &[String]) -> impl Iterator<Item = &str> {
    let mut seen = HashSet::new();
    ids.iter()
        .map(String::as_str)
        .filter(move |id| seen.insert(*id))
}

#[cfg(test)]
mod tests;
