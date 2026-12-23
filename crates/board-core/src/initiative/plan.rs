//! Reduces the planning files to what is shown of them, and counts it.
//!
//! The files are written by others and hold much more than is shown, so only the fields named here
//! are ever taken out, each by itself: one odd value costs that value and nothing else.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};

use serde::Serialize;
use serde_json::{Map, Value};

use super::{PlanningFile, Problem};
use crate::json::to_compact_text;

/// The most characters kept of a title, a branch, a decision and the initiative's name.
const TEXT_CHARS: usize = 300;
/// The most characters kept of an id, a status and the other texts that are one word.
const WORD_CHARS: usize = 80;
/// The longest address of a pull request that is kept; a longer one is none.
const ADDRESS_CHARS: usize = 2048;

const COMPLETED: &str = "completed";
const IN_PROGRESS: &str = "in_progress";
/// The statuses of what is no longer part of the plan.
const LEFT_OUT: [&str; 2] = ["reverted", "dropped"];

/// The reduced `PHASES.json`.
#[derive(Debug, Default)]
pub(super) struct Phases {
    pub initiative: Option<String>,
    pub phases: Vec<Phase>,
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
    id: String,
    title: Option<String>,
    status: Option<String>,
    blocked_by: Vec<String>,
    upstream_gate: Option<String>,
    branch: Option<String>,
    pr_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Task {
    id: String,
    title: Option<String>,
    r#type: Option<String>,
    model: Option<String>,
    status: Option<String>,
    blocked_by: Vec<String>,
    outcome: Option<String>,
    decision: Option<String>,
}

/// Why an initiative cannot be read as it is now, and since when.
#[derive(Debug, Clone, Serialize)]
pub(super) struct ShownProblem {
    pub reason: String,
    pub since: String,
}

/// A phase of a [`Plan`] with its tasks, `None` while it has none.
#[derive(Debug, Clone, Serialize)]
pub(super) struct PlannedPhase {
    #[serde(flatten)]
    pub fields: PhaseFields,
    pub tasks: Option<Vec<Task>>,
    pub problem: Option<String>,
}

/// The phases of an initiative with their tasks, serialised as the page gets them.
#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    slug: String,
    stamp: String,
    problem: Option<ShownProblem>,
    phases: Vec<PlannedPhase>,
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
}

impl Plan {
    pub(super) fn new(
        slug: String,
        problem: Option<ShownProblem>,
        phases: Vec<PlannedPhase>,
    ) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write(to_compact_text(&(&slug, &problem, &phases)).as_bytes());
        Self {
            stamp: format!("{:016x}", hasher.finish()),
            slug,
            problem,
            phases,
        }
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
            total: total(self.phases.iter().map(PlannedPhase::status)),
            counts,
            current: current.map(PlannedPhase::as_current),
            current_count: usize::from(current.is_some()) + in_progress.count(),
            problem: self.problem.clone(),
        }
    }
}

impl PlannedPhase {
    fn status(&self) -> Option<&str> {
        self.fields.status.as_deref()
    }

    fn as_current(&self) -> CurrentPhase {
        let tasks = self.tasks.as_deref().unwrap_or_default();
        let statuses = || tasks.iter().map(|task| task.status.as_deref());
        CurrentPhase {
            id: self.fields.id.clone(),
            title: self.fields.title.clone(),
            done: statuses()
                .filter(|status| *status == Some(COMPLETED))
                .count(),
            total: total(statuses()),
            split: self.tasks.is_some(),
        }
    }
}

/// How many of the phases or tasks with these statuses count.
fn total<'a>(statuses: impl Iterator<Item = Option<&'a str>>) -> usize {
    statuses
        .filter(|status| status.is_none_or(|status| !LEFT_OUT.contains(&status)))
        .count()
}

/// Reduces the content of a `PHASES.json`.
pub(super) fn phases(document: &Value) -> Result<Phases, Problem> {
    let entries = entries(document, PlanningFile::Phases)?;
    Ok(Phases {
        initiative: document
            .get("initiative")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .map(|name| cut(name, TEXT_CHARS)),
        phases: entries.filter_map(phase).collect(),
    })
}

/// Reduces the content of a `TASKS.json`.
pub(super) fn tasks(document: &Value) -> Result<Vec<Task>, Problem> {
    Ok(entries(document, PlanningFile::Tasks)?
        .filter_map(task)
        .collect())
}

/// The name of an initiative that names itself by its directory only.
pub(super) fn name_of_directory(last_part: &str) -> String {
    cut(last_part, TEXT_CHARS)
}

fn entries(
    document: &Value,
    file: PlanningFile,
) -> Result<impl Iterator<Item = &Map<String, Value>>, Problem> {
    let entries = document
        .get(file.list())
        .and_then(Value::as_array)
        .ok_or(Problem::NoList(file))?;
    if entries.len() > file.max_entries() {
        return Err(Problem::TooMany(file));
    }
    Ok(entries.iter().filter_map(Value::as_object))
}

fn phase(fields: &Map<String, Value>) -> Option<Phase> {
    Some(Phase {
        dir: fields.get("dir").and_then(Value::as_str).map(str::to_owned),
        shown: PhaseFields {
            id: id(fields.get("id")?)?,
            title: text(fields, "title", TEXT_CHARS),
            status: text(fields, "status", WORD_CHARS),
            blocked_by: blocked_by(fields, PlanningFile::Phases),
            upstream_gate: text(fields, "upstreamGate", WORD_CHARS),
            branch: text(fields, "branch", TEXT_CHARS),
            pr_url: fields
                .get("prUrl")
                .and_then(Value::as_str)
                .filter(|address| is_web_address(address))
                .map(str::to_owned),
        },
    })
}

fn task(fields: &Map<String, Value>) -> Option<Task> {
    let review = fields.get("review").and_then(Value::as_object);
    Some(Task {
        id: id(fields.get("id")?)?,
        title: text(fields, "title", TEXT_CHARS),
        r#type: text(fields, "type", WORD_CHARS),
        model: text(fields, "model", WORD_CHARS),
        status: text(fields, "status", WORD_CHARS),
        blocked_by: blocked_by(fields, PlanningFile::Tasks),
        outcome: review.and_then(|review| text(review, "outcome", WORD_CHARS)),
        decision: review.and_then(|review| text(review, "decision", TEXT_CHARS)),
    })
}

/// An id as text; the files have numbers and texts.
fn id(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(cut(text, WORD_CHARS)),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The ids in `blockedBy`, at most as many as the file may have entries to be blocked by.
fn blocked_by(fields: &Map<String, Value>, file: PlanningFile) -> Vec<String> {
    fields
        .get("blockedBy")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(id)
        .take(file.max_entries())
        .collect()
}

fn text(fields: &Map<String, Value>, name: &str, max_chars: usize) -> Option<String> {
    let text = fields.get(name)?.as_str()?;
    Some(cut(text, max_chars))
}

/// `text` in at most `max_chars` characters, the last one `…` when some were cut off.
fn cut(text: &str, max_chars: usize) -> String {
    if text.chars().nth(max_chars).is_none() {
        return text.to_owned();
    }
    text.chars().take(max_chars - 1).chain(['…']).collect()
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
