//! Reduces the planning files to what is shown of them, and counts it.
//!
//! The files are written by others and hold much more than is shown, so only the fields named here
//! are ever taken out, each by itself: one odd value costs that value and nothing else.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use serde_json::{Map, Value};
use unicode_segmentation::UnicodeSegmentation;

use super::groups::Groups;
use super::sentences::PhaseSays;
use super::{PlanningFile, Problem};
use crate::commit_address::CommitAddress;
use crate::json::to_compact_text;
use crate::task_activity::{ActivityPhase, ActivityPlan, ActivityTask};
use crate::task_changes::{BranchName, CommitId, RecordedPhase, RecordedTask};
use crate::time;
use crate::tool_call::absolute_path;

/// The most characters kept of a title, a branch, a decision and the initiative's name.
pub(super) const TEXT_CHARS: usize = 300;
/// The most characters kept of an id, a status and the other texts that are one word.
const WORD_CHARS: usize = 80;
/// The longest address of a pull request or a commit that is kept; a longer one is none.
const ADDRESS_CHARS: usize = 2048;
/// How far ahead of the time of a look the clock of who writes a file may be.
const CLOCK_TOLERANCE: SignedDuration = SignedDuration::from_mins(5);

pub(super) const COMPLETED: &str = "completed";
pub(super) const IN_PROGRESS: &str = "in_progress";
/// The type of the tasks that change the code.
const IMPLEMENTATION: &str = "implementation";
/// The statuses of what is no longer part of the plan.
const LEFT_OUT: [&str; 2] = ["reverted", "dropped"];

/// What a planning file holds that could not be used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub(super) struct LeftOut {
    /// Entries that are no objects or have no usable id.
    entries: usize,
    /// Fields of the other entries that are there, not null, and cannot be used.
    fields: usize,
}

/// The reduced `PHASES.json`.
#[derive(Debug, Default)]
pub(super) struct ReducedPhases {
    pub initiative: Option<String>,
    /// The phases of the plan.
    pub phases: Vec<Phase>,
    /// The ids of the phases no longer part of the plan.
    pub dropped: Vec<String>,
    pub left_out: Option<LeftOut>,
}

/// The reduced `TASKS.json`.
#[derive(Debug, Default)]
pub(super) struct Tasks {
    /// The tasks of the plan.
    pub listed: Vec<Task>,
    /// The tasks no longer part of the plan.
    pub dropped: Vec<Task>,
    /// Since when the file says that the phase is being split into tasks.
    pub split_started_at: Option<Timestamp>,
    pub now: Option<NowLine>,
    pub left_out: Option<LeftOut>,
}

/// The plan's own sentence on what a phase waits for.
#[derive(Debug, Clone)]
pub(super) struct NowLine {
    pub text: String,
    /// When it was written.
    pub since: Timestamp,
}

/// A phase as `PHASES.json` has it. `dir` is for finding its tasks and is not shown.
#[derive(Debug)]
pub(super) struct Phase {
    pub dir: Option<String>,
    pub shown: PhaseFields,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PhaseFields {
    pub id: String,
    title: Option<String>,
    pub status: Option<String>,
    pub blocked_by: Vec<String>,
    pub upstream_gate: Option<String>,
    branch: Option<String>,
    pub pr_url: Option<String>,
    pub commit_url: Option<CommitAddress>,
    started_at: Option<String>,
    pub completed_at: Option<String>,
    description: Option<String>,
    /// The absolute path of its repository, for its changes: never sent.
    #[serde(skip)]
    repository: Option<String>,
    #[serde(skip)]
    base_commit: Option<CommitId>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Task {
    pub id: String,
    pub title: Option<String>,
    pub r#type: Option<String>,
    model: Option<String>,
    pub status: Option<String>,
    pub blocked_by: Vec<String>,
    pub outcome: Option<String>,
    pub decision: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
    description: Option<String>,
    /// What came of it, in one sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<String>,
    /// The absolute path of its workspace, for the tie to agents: never sent.
    #[serde(skip)]
    pub workspace: Option<String>,
    #[serde(skip)]
    commit_id: Option<CommitId>,
    #[serde(skip)]
    commit_message: Option<String>,
}

/// Why an initiative cannot be read as it is now, and since when.
#[derive(Debug, Clone, Serialize)]
pub(super) struct ShownProblem {
    pub reason: String,
    pub since: String,
    /// When the reading that is shown in its place was made.
    #[serde(rename = "readAt", skip_serializing_if = "Option::is_none")]
    pub read_at: Option<String>,
}

/// A phase of a [`Plan`] with its tasks, `None` while it has none.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PlannedPhase {
    #[serde(flatten)]
    pub fields: PhaseFields,
    pub tasks: Option<Vec<Task>>,
    /// The tasks no longer part of the plan: known to the rule, never sent.
    #[serde(skip)]
    pub dropped: Vec<Task>,
    /// As the `TASKS.json` has it, whatever has become of the split.
    #[serde(skip)]
    pub split_started_at: Option<Timestamp>,
    /// As the `TASKS.json` has it, whether or not it still holds.
    #[serde(skip)]
    pub now: Option<NowLine>,
    #[serde(flatten)]
    pub file: TasksFile,
}

/// What is told of the `TASKS.json` of a phase beside its tasks.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TasksFile {
    /// When the `TASKS.json` that the tasks are from last changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<String>,
    pub left_out: Option<LeftOut>,
    pub problem: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem_since: Option<String>,
    /// When the tasks shown in spite of the problem were read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_at: Option<String>,
}

/// The phases of an initiative's plan with their tasks, serialised as the page gets them.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub(super) slug: String,
    pub(super) stamp: String,
    /// When the `PHASES.json` that the phases are from last changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) changed: Option<String>,
    pub(super) left_out: Option<LeftOut>,
    pub(super) problem: Option<ShownProblem>,
    pub(super) phases: Vec<PlannedPhase>,
    /// The ids of the phases no longer part of the plan: known to the rule, never sent.
    #[serde(skip)]
    pub(super) dropped: Vec<String>,
}

/// How far an initiative is, serialised as the page gets it with the session.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    slug: String,
    /// The stamp of the plan this sums up: another stamp means another plan.
    stamp: String,
    total: usize,
    counts: BTreeMap<String, usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    groups: Option<Groups>,
    current: Option<CurrentPhase>,
    current_count: usize,
    problem: Option<ShownProblem>,
}

/// The first phase in progress. `split` tells whether it has tasks yet.
#[derive(Debug, Clone, Serialize)]
struct CurrentPhase {
    id: String,
    title: Option<String>,
    done: usize,
    total: usize,
    split: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    changed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    says: Option<PhaseSays>,
}

impl Plan {
    pub(super) fn new(
        slug: String,
        changed: Option<String>,
        left_out: Option<LeftOut>,
        problem: Option<ShownProblem>,
        phases: Vec<PlannedPhase>,
        dropped: Vec<String>,
    ) -> Self {
        let mut hasher = DefaultHasher::new();
        let shown = (&slug, &changed, &left_out, &problem, &phases);
        hasher.write(to_compact_text(&shown).as_bytes());
        Self {
            stamp: format!("{:016x}", hasher.finish()),
            slug,
            changed,
            left_out,
            problem,
            phases,
            dropped,
        }
    }

    /// What the agents of a session are tied to. Tasks no longer part of the plan are in it, so
    /// that their agents still count for their phase.
    #[must_use]
    pub fn activity_plan(&self) -> ActivityPlan {
        let activity_phase = |phase: &PlannedPhase| {
            let tasks = phase.tasks.iter().flatten().chain(&phase.dropped);
            ActivityPhase {
                id: phase.fields.id.clone(),
                tasks: tasks
                    .map(|task| ActivityTask {
                        id: task.id.clone(),
                        workspace: task.workspace.clone(),
                    })
                    .collect(),
            }
        };
        ActivityPlan {
            slug: self.slug.clone(),
            phases: self.phases.iter().map(activity_phase).collect(),
        }
    }

    /// What the changes of the phase with this id are found with, `None` when the plan has no
    /// such phase.
    #[must_use]
    pub fn recorded_phase(&self, id: &str) -> Option<RecordedPhase> {
        let phase = self.phases.iter().find(|phase| phase.fields.id == id)?;
        let tasks = phase.tasks.iter().flatten().chain(&phase.dropped);
        Some(RecordedPhase {
            repository: phase.fields.repository.clone(),
            base: phase.fields.base_commit.clone(),
            branch: phase
                .fields
                .branch
                .as_deref()
                .and_then(BranchName::from_text),
            in_progress: phase.status() == Some(IN_PROGRESS),
            commit_url: phase.fields.commit_url.clone(),
            pr_url: phase.fields.pr_url.clone(),
            tasks: tasks.map(Task::recorded).collect(),
        })
    }

    pub(super) fn summary(&self) -> Summary {
        let mut counts = BTreeMap::new();
        for status in self.phases.iter().filter_map(|phase| phase.status()) {
            *counts.entry(status.to_owned()).or_default() += 1;
        }
        let mut in_progress = self
            .phases
            .iter()
            .filter(|phase| phase.status() == Some(IN_PROGRESS));
        let current = in_progress.next();
        Summary {
            slug: self.slug.clone(),
            stamp: self.stamp.clone(),
            total: self.phases.len(),
            counts,
            groups: None,
            current: current.map(PlannedPhase::as_current),
            current_count: usize::from(current.is_some()) + in_progress.count(),
            problem: self.problem.clone(),
        }
    }
}

impl Summary {
    /// The summary with the groups of its phases and with what the current one says, under the
    /// stamp of the plan that says it.
    pub(super) fn telling(
        mut self,
        stamp: String,
        groups: Groups,
        says: Option<PhaseSays>,
    ) -> Self {
        self.stamp = stamp;
        self.groups = Some(groups);
        if let Some(current) = &mut self.current {
            current.says = says;
        }
        self
    }
}

impl Task {
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn started_at(&self) -> Option<Timestamp> {
        recorded_time(self.started_at.as_deref())
    }

    pub fn completed_at(&self) -> Option<Timestamp> {
        recorded_time(self.completed_at.as_deref())
    }

    fn recorded(&self) -> RecordedTask {
        RecordedTask {
            id: self.id.clone(),
            completed_implementation: self.status() == Some(COMPLETED)
                && self.r#type.as_deref() == Some(IMPLEMENTATION),
            commit: self.commit_id.clone(),
            message: self.commit_message.clone(),
        }
    }
}

impl PlannedPhase {
    pub fn status(&self) -> Option<&str> {
        self.fields.status.as_deref()
    }

    pub fn started_at(&self) -> Option<Timestamp> {
        recorded_time(self.fields.started_at.as_deref())
    }

    /// When a completed phase ended, by the best that is known: the recorded time, else the last
    /// change of its `TASKS.json`, which may be later than the end.
    pub fn ended(&self) -> Option<&str> {
        if self.status() != Some(COMPLETED) {
            return None;
        }
        let recorded = self.fields.completed_at.as_deref();
        recorded.or(self.file.changed.as_deref())
    }

    fn as_current(&self) -> CurrentPhase {
        let tasks = self.tasks.as_deref().unwrap_or_default();
        CurrentPhase {
            id: self.fields.id.clone(),
            title: self.fields.title.clone(),
            done: tasks
                .iter()
                .filter(|task| task.status() == Some(COMPLETED))
                .count(),
            total: tasks.len(),
            split: self.tasks.is_some(),
            changed: self.file.changed.clone(),
            says: None,
        }
    }
}

/// The time that [`Entry::time`] wrote as `text`.
fn recorded_time(text: Option<&str>) -> Option<Timestamp> {
    time::parse(text?).ok()
}

/// Whether what has this status is no longer part of the plan.
fn is_left_out(status: Option<&str>) -> bool {
    status.is_some_and(|status| LEFT_OUT.contains(&status))
}

/// Reduces the content of a `PHASES.json`.
pub(super) fn phases(document: &Value) -> Result<ReducedPhases, Problem> {
    let (entries, left_out) =
        reduce_entries(document, PlanningFile::Phases, phase, LeftOut::default())?;
    let (dropped, phases): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|phase: &Phase| is_left_out(phase.shown.status.as_deref()));
    Ok(ReducedPhases {
        initiative: document
            .get("initiative")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .map(|name| cut(name, TEXT_CHARS)),
        phases,
        dropped: dropped.into_iter().map(|phase| phase.shown.id).collect(),
        left_out,
    })
}

/// Reduces the content of a `TASKS.json` that is looked at `now`.
pub(super) fn tasks(document: &Value, now: Timestamp) -> Result<Tasks, Problem> {
    let mut left_out = LeftOut::default();
    let (split_started_at, now_line) = document.as_object().map_or((None, None), |fields| {
        let mut file = Entry {
            fields,
            unusable: &mut left_out.fields,
        };
        let split_started_at = file.take("splitStartedAt", |value| {
            let at = time::parse(value.as_str()?).ok()?;
            (at.duration_since(now) <= CLOCK_TOLERANCE).then_some(at)
        });
        (split_started_at, file.take("now", now_line))
    });
    let (entries, left_out) = reduce_entries(document, PlanningFile::Tasks, task, left_out)?;
    let (dropped, listed) = entries
        .into_iter()
        .partition(|task: &Task| is_left_out(task.status()));
    Ok(Tasks {
        listed,
        dropped,
        split_started_at,
        now: now_line,
        left_out,
    })
}

/// A sentence that does not say when it was written is none, since it could not be told from an
/// outdated one.
fn now_line(value: &Value) -> Option<NowLine> {
    let text = value.get("text")?.as_str()?;
    let since = time::parse(value.get("since")?.as_str()?).ok()?;
    (!text.trim().is_empty()).then(|| NowLine {
        text: cut(text, TEXT_CHARS),
        since,
    })
}

/// The name of an initiative that names itself by its directory only.
pub(super) fn name_of_directory(last_part: &str) -> String {
    cut(last_part, TEXT_CHARS)
}

/// Reduces the entries of `file` with `reduce`, which gives `None` for one without a usable id,
/// and adds what had to be left out of them to `left_out`.
fn reduce_entries<T>(
    document: &Value,
    file: PlanningFile,
    reduce: fn(&mut Entry<'_>) -> Option<T>,
    mut left_out: LeftOut,
) -> Result<(Vec<T>, Option<LeftOut>), Problem> {
    let entries = document
        .get(file.list())
        .and_then(Value::as_array)
        .ok_or(Problem::NoList(file))?;
    if entries.len() > file.max_entries() {
        return Err(Problem::TooMany(file));
    }
    let mut kept = Vec::new();
    for entry in entries {
        let reduced = entry.as_object().and_then(|fields| {
            reduce(&mut Entry {
                fields,
                unusable: &mut left_out.fields,
            })
        });
        match reduced {
            Some(reduced) => kept.push(reduced),
            None => left_out.entries += 1,
        }
    }
    let left_out = (left_out != LeftOut::default()).then_some(left_out);
    Ok((kept, left_out))
}

/// An object of a planning file, of which the fields that are there and cannot be used are
/// counted as they are asked for.
struct Entry<'a> {
    fields: &'a Map<String, Value>,
    unusable: &'a mut usize,
}

impl<'a> Entry<'a> {
    /// What `used` makes of the field, `None` also for one that is absent or null.
    fn take<T>(&mut self, name: &str, used: impl FnOnce(&'a Value) -> Option<T>) -> Option<T> {
        let value = self.fields.get(name).filter(|value| !value.is_null())?;
        let taken = used(value);
        if taken.is_none() {
            *self.unusable += 1;
        }
        taken
    }

    /// Like [`take`](Self::take) for a field that is never shown: nothing shown is missing for one
    /// that cannot be used, so it is not counted as left out.
    fn unshown<T>(&self, name: &str, used: impl FnOnce(&'a Value) -> Option<T>) -> Option<T> {
        self.fields.get(name).and_then(used)
    }

    fn text(&mut self, name: &str, max_chars: usize) -> Option<String> {
        self.take(name, |value| Some(cut(value.as_str()?, max_chars)))
    }

    /// A time with any UTC offset, in the form the board writes times in.
    fn time(&mut self, name: &str) -> Option<String> {
        self.take(name, |value| {
            let at = time::parse(value.as_str()?).ok()?;
            Some(time::format_seconds(at))
        })
    }

    /// The ids in `blockedBy`, at most as many as the file may have entries to be blocked by.
    fn blocked_by(&mut self, file: PlanningFile) -> Vec<String> {
        let values = self.take("blockedBy", Value::as_array);
        let mut ids = Vec::new();
        for value in values
            .into_iter()
            .flatten()
            .filter(|value| !value.is_null())
        {
            match id(value) {
                Some(id) if ids.len() < file.max_entries() => ids.push(id),
                Some(_) => {}
                None => *self.unusable += 1,
            }
        }
        ids
    }

    /// The object in the field `name`, whose own fields count with those of this one.
    fn object(&mut self, name: &str) -> Option<Entry<'_>> {
        let fields = self.take(name, Value::as_object)?;
        Some(Entry {
            fields,
            unusable: self.unusable,
        })
    }
}

fn phase(entry: &mut Entry<'_>) -> Option<Phase> {
    let id = entry.fields.get("id").and_then(id)?;
    Some(Phase {
        dir: entry.take("dir", |value| value.as_str().map(str::to_owned)),
        shown: PhaseFields {
            id,
            title: entry.text("title", TEXT_CHARS),
            status: entry.text("status", WORD_CHARS),
            blocked_by: entry.blocked_by(PlanningFile::Phases),
            upstream_gate: entry.text("upstreamGate", WORD_CHARS),
            branch: entry.text("branch", TEXT_CHARS),
            pr_url: entry.take("prUrl", |value| {
                let address = value.as_str()?;
                is_web_address(address).then(|| address.to_owned())
            }),
            commit_url: entry.take("commitUrl", |value| {
                value
                    .as_str()
                    .filter(|address| address.len() <= ADDRESS_CHARS)
                    .and_then(CommitAddress::from_url)
            }),
            started_at: entry.time("startedAt"),
            completed_at: entry.time("completedAt"),
            description: entry.text("description", TEXT_CHARS),
            repository: entry.unshown("repository", |value| absolute_path(value.as_str()?)),
            base_commit: entry.unshown("baseCommit", commit_id),
        },
    })
}

fn task(entry: &mut Entry<'_>) -> Option<Task> {
    let id = entry.fields.get("id").and_then(id)?;
    let title = entry.text("title", TEXT_CHARS);
    let r#type = entry.text("type", WORD_CHARS);
    let model = entry.text("model", WORD_CHARS);
    let status = entry.text("status", WORD_CHARS);
    let blocked_by = entry.blocked_by(PlanningFile::Tasks);
    let (outcome, decision) = entry.object("review").map_or((None, None), |mut review| {
        (
            review.text("outcome", WORD_CHARS),
            review.text("decision", TEXT_CHARS),
        )
    });
    let started_at = entry.time("startedAt");
    let completed_at = entry.time("completedAt");
    let description = entry.text("description", TEXT_CHARS);
    let result = entry.text("result", TEXT_CHARS);
    let workspace = entry.unshown("workspace", |value| absolute_path(value.as_str()?));
    let recorded_commit = entry.unshown("commitId", commit_id);
    let commit_message = entry.unshown("commitMessage", subject);
    Some(Task {
        id,
        title,
        r#type,
        model,
        status,
        blocked_by,
        outcome,
        decision,
        started_at,
        completed_at,
        description,
        result,
        workspace,
        commit_id: recorded_commit,
        commit_message,
    })
}

fn commit_id(value: &Value) -> Option<CommitId> {
    CommitId::from_text(value.as_str()?)
}

/// The subject a commit is to have. It is compared whole, so a longer one than is kept is none
/// rather than cut.
fn subject(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    let usable = !text.is_empty()
        && text.chars().nth(TEXT_CHARS).is_none()
        && !text.contains(char::is_control);
    usable.then(|| text.to_owned())
}

/// An id as text; the files have numbers and texts.
fn id(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(cut(text, WORD_CHARS)),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// `text` in at most `max_chars` characters, the last one `…` when some were cut off. No grapheme
/// is cut apart, and no whitespace stands before the `…`.
pub(super) fn cut(text: &str, max_chars: usize) -> String {
    if text.chars().nth(max_chars).is_none() {
        return text.to_owned();
    }
    let mut room = max_chars - 1;
    let mut end = 0;
    for grapheme in text.graphemes(true) {
        let Some(left) = room.checked_sub(grapheme.chars().count()) else {
            break;
        };
        room = left;
        end += grapheme.len();
    }
    format!("{}…", text[..end].trim_end())
}

/// Whether `address` is an `http` or `https` address that can be linked to. Browsers drop some
/// control characters from an address, so one that has any is not what it looks like.
fn is_web_address(address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once("://") else {
        return false;
    };
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.is_empty()
        && !rest.starts_with('/')
        && !address.contains(|c: char| c.is_control() || c.is_whitespace())
        && address.chars().nth(ADDRESS_CHARS).is_none()
}
