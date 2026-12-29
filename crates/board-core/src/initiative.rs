//! An initiative as its planning files tell it: its phases, their tasks and how far they are.
//!
//! The files are `PHASES.json` in the initiative directory and `TASKS.json` in the directory of
//! each phase. The directory is named by a session, so it is not trusted: only those files are
//! ever opened, never through a symlink below the directory, and only up to fixed sizes. Only the
//! reduced [`Plan`] and [`Summary`] leave this module, and a [`Problem`] never tells a path or
//! anything a file holds.

mod answers;
mod groups;
mod open;
mod plan;
mod sentences;

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde_json::Value;

use self::open::{Directory, Identity, OpenFile};
use self::plan::{PlannedPhase, ReducedPhases, ShownProblem, Tasks, TasksFile};
use crate::time::format_seconds;

pub use self::answers::{AgentsAnswer, Stamped, TimelineAnswer};
pub use self::plan::{Plan, Summary};
pub use self::sentences::{
    Checks, GithubAddresses, GithubAnswers, HandedBackItem, OpenItem, PullRequestAnswer,
    PullRequestState, SessionFacts, ToldPlan, UserAct,
};

/// The most bytes read of all the `TASKS.json` of one initiative together.
const MAX_BYTES_OF_ALL_TASKS: u64 = 16 * 1024 * 1024;

/// A kind of file that is read of an initiative.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanningFile {
    /// `PHASES.json`, the phases of the initiative.
    Phases,
    /// `TASKS.json`, the tasks of one phase.
    Tasks,
}

impl PlanningFile {
    const fn name(self) -> &'static str {
        match self {
            Self::Phases => "PHASES.json",
            Self::Tasks => "TASKS.json",
        }
    }

    /// The field that holds the phases or the tasks.
    const fn list(self) -> &'static str {
        match self {
            Self::Phases => "phases",
            Self::Tasks => "tasks",
        }
    }

    const fn max_bytes(self) -> u64 {
        match self {
            Self::Phases => 4 * 1024 * 1024,
            Self::Tasks => 1024 * 1024,
        }
    }

    const fn max_entries(self) -> usize {
        match self {
            Self::Phases => 500,
            Self::Tasks => 200,
        }
    }
}

impl fmt::Display for PlanningFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Why an initiative, or the tasks of one of its phases, cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("the initiative directory must be given as an absolute path")]
    NotAbsolute,
    #[error("the initiative directory does not exist")]
    DirectoryMissing,
    #[error("the initiative directory is not a directory")]
    NotADirectory,
    #[error("the initiative directory cannot be opened")]
    DirectoryUnreadable,
    #[error("the path of the initiative directory is not valid UTF-8")]
    PathNotText,
    #[error("the phase does not name one directory in the initiative directory")]
    InvalidPhaseDirectory,
    #[error("the phase's directory is not a directory")]
    PhaseNotADirectory,
    #[error("the phase's directory cannot be opened")]
    PhaseDirectoryUnreadable,
    #[error("{0} is missing")]
    Missing(PlanningFile),
    #[error("{0} is not a regular file")]
    NotAFile(PlanningFile),
    #[error("{0} cannot be read")]
    Unreadable(PlanningFile),
    #[error("{0} is too large")]
    TooLarge(PlanningFile),
    #[error("the TASKS.json files of the initiative are too large together")]
    TasksTooLargeTogether,
    #[error("{0} was changed while it was read")]
    ChangedWhileRead(PlanningFile),
    #[error("{0} is not valid JSON")]
    InvalidJson(PlanningFile),
    #[error("{0} has no list of {list}", list = .0.list())]
    NoList(PlanningFile),
    #[error("{0} has too many {list}", list = .0.list())]
    TooMany(PlanningFile),
}

/// Checks a directory that is being named as an initiative directory and returns its canonical
/// path, which is what a [`Reading`] is made from.
///
/// # Errors
///
/// When it is no absolute path of a directory whose `PHASES.json` can be read.
pub fn check(directory: &str) -> Result<String, Problem> {
    if !Path::new(directory).is_absolute() {
        return Err(Problem::NotAbsolute);
    }
    let canonical = fs::canonicalize(directory).map_err(|error| match error.kind() {
        ErrorKind::NotFound => Problem::DirectoryMissing,
        ErrorKind::NotADirectory => Problem::NotADirectory,
        _ => Problem::DirectoryUnreadable,
    })?;
    look_at_phases(&Directory::open(&canonical)?, &mut None, Timestamp::now())?;
    canonical
        .into_os_string()
        .into_string()
        .map_err(|_| Problem::PathNotText)
}

/// What was last read of an initiative directory.
///
/// What can no longer be read stays as it was last read, with the problem.
#[derive(Debug)]
pub struct Reading {
    directory: PathBuf,
    phases: Option<Good<ReducedPhases>>,
    /// The tasks of each phase, in the order of `phases`.
    tasks: Vec<PhaseTasks>,
    problem: Option<Failure>,
    plan: Plan,
}

/// The reduced content of a file, which file it was and when it was read.
#[derive(Debug)]
struct Good<T> {
    identity: Identity,
    read_at: Timestamp,
    content: T,
}

impl<T> Good<T> {
    fn changed(&self) -> Option<String> {
        self.identity.modified().map(format_seconds)
    }

    fn read_at(&self) -> String {
        format_seconds(self.read_at)
    }
}

/// Why the last look at a file failed, and when the first of the looks that failed since was.
#[derive(Debug, Clone, Copy)]
struct Failure {
    problem: Problem,
    since: Timestamp,
}

impl Failure {
    /// The failure of a look at `now`, which goes on from the one of the look before, if any.
    fn following(before: Option<Self>, problem: Problem, now: Timestamp) -> Self {
        let since = before.map_or(now, |failure| failure.since);
        Self { problem, since }
    }
}

#[derive(Debug, Default)]
struct PhaseTasks {
    dir: Option<String>,
    good: Option<Good<Tasks>>,
    problem: Option<Failure>,
}

impl Reading {
    /// A reading of the directory at a canonical path as [`check`] returns it. It has no phases
    /// until the first [`look`](Self::look).
    #[must_use]
    pub fn new(directory: PathBuf) -> Self {
        let plan = Plan::new(
            name_from(&directory),
            None,
            None,
            None,
            Vec::new(),
            Vec::new(),
        );
        Self {
            directory,
            phases: None,
            tasks: Vec::new(),
            problem: None,
            plan,
        }
    }

    /// Reads the files that changed since the last look, and those that could not be read then.
    /// `now` is the time a file read by this look, and a problem that begins with it, get.
    pub fn look(&mut self, now: Timestamp) {
        let looked = Directory::open(&self.directory).and_then(|directory| {
            let phases = look_at_phases(&directory, &mut self.phases, now);
            self.look_at_tasks(&directory, now);
            phases
        });
        self.problem = looked
            .err()
            .map(|problem| Failure::following(self.problem, problem, now));
        self.plan = self.reduced();
    }

    /// The plan as of the last look.
    #[must_use]
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    fn look_at_tasks(&mut self, directory: &Directory, now: Timestamp) {
        // Phases can move within the file, so what was known of their tasks is found again by
        // directory. Several phases can name the same one: each has its own reading and counts
        // towards the total, so that a single file cannot be multiplied beyond it.
        let mut before: HashMap<Option<String>, VecDeque<PhaseTasks>> = HashMap::new();
        for tasks in self.tasks.drain(..) {
            before
                .entry(tasks.dir.clone())
                .or_default()
                .push_back(tasks);
        }
        let mut bytes_left = MAX_BYTES_OF_ALL_TASKS;
        let phases = self.phases.iter().flat_map(|good| &good.content.phases);
        self.tasks = phases
            .map(|phase| {
                let last = before
                    .get_mut(&phase.dir)
                    .and_then(VecDeque::pop_front)
                    .unwrap_or_default();
                let mut good = last.good;
                let looked = look_at_tasks_of(
                    directory,
                    phase.dir.as_deref(),
                    &mut bytes_left,
                    &mut good,
                    now,
                );
                PhaseTasks {
                    dir: phase.dir.clone(),
                    good,
                    problem: looked
                        .err()
                        .map(|problem| Failure::following(last.problem, problem, now)),
                }
            })
            .collect();
    }

    fn reduced(&self) -> Plan {
        let read = self.phases.as_ref().map(|good| &good.content);
        let slug = read
            .and_then(|phases| phases.initiative.clone())
            .unwrap_or_else(|| name_from(&self.directory));
        let problem = self.problem.map(|failure| ShownProblem {
            reason: failure.problem.to_string(),
            since: format_seconds(failure.since),
            read_at: self.phases.as_ref().map(Good::read_at),
        });
        let phases = read
            .into_iter()
            .flat_map(|phases| &phases.phases)
            .zip(&self.tasks)
            .map(|(phase, tasks)| {
                let good = tasks.good.as_ref();
                let failure = tasks.problem;
                PlannedPhase {
                    fields: phase.shown.clone(),
                    tasks: good.map(|good| good.content.listed.clone()),
                    dropped: good.map_or_else(Vec::new, |good| good.content.dropped.clone()),
                    split_started_at: good.and_then(|good| good.content.split_started_at),
                    now: good.and_then(|good| good.content.now.clone()),
                    file: TasksFile {
                        changed: good.and_then(Good::changed),
                        left_out: good.and_then(|good| good.content.left_out),
                        problem: failure.map(|failure| failure.problem.to_string()),
                        problem_since: failure.map(|failure| format_seconds(failure.since)),
                        read_at: failure.and(good).map(Good::read_at),
                    },
                }
            })
            .collect();
        Plan::new(
            slug,
            self.phases.as_ref().and_then(Good::changed),
            read.and_then(|phases| phases.left_out),
            problem,
            phases,
            read.map_or_else(Vec::new, |phases| phases.dropped.clone()),
        )
    }
}

fn look_at_phases(
    directory: &Directory,
    good: &mut Option<Good<ReducedPhases>>,
    now: Timestamp,
) -> Result<(), Problem> {
    let file = directory
        .file(PlanningFile::Phases)?
        .ok_or(Problem::Missing(PlanningFile::Phases))?;
    read_if_changed(file, PlanningFile::Phases, good, plan::phases, now)
}

/// Looks at the `TASKS.json` of the phase in `dir`. That there is none is a problem only when
/// there was one before.
fn look_at_tasks_of(
    initiative: &Directory,
    dir: Option<&str>,
    bytes_left: &mut u64,
    good: &mut Option<Good<Tasks>>,
    now: Timestamp,
) -> Result<(), Problem> {
    let phase = initiative.phase(dir.ok_or(Problem::InvalidPhaseDirectory)?)?;
    let file = match phase {
        Some(phase) => phase.file(PlanningFile::Tasks)?,
        None => None,
    };
    let Some(file) = file else {
        return match good {
            Some(_) => Err(Problem::Missing(PlanningFile::Tasks)),
            None => Ok(()),
        };
    };
    *bytes_left = bytes_left
        .checked_sub(file.size())
        .ok_or(Problem::TasksTooLargeTogether)?;
    let reduce = |document: &Value| plan::tasks(document, now);
    read_if_changed(file, PlanningFile::Tasks, good, reduce, now)
}

/// Puts the reduced content of `file` in `good`, unless that was read from the same file. `good`
/// stays as it is when the file cannot be read.
fn read_if_changed<T>(
    file: OpenFile,
    name: PlanningFile,
    good: &mut Option<Good<T>>,
    reduce: impl FnOnce(&Value) -> Result<T, Problem>,
    now: Timestamp,
) -> Result<(), Problem> {
    let identity = file.identity();
    if good.as_ref().is_some_and(|good| good.identity == identity) {
        return Ok(());
    }
    let document = serde_json::from_slice(&file.read()?).map_err(|_| Problem::InvalidJson(name))?;
    *good = Some(Good {
        identity,
        read_at: now,
        content: reduce(&document)?,
    });
    Ok(())
}

/// The last part of the directory's path, which names an initiative that has no name of its own.
fn name_from(directory: &Path) -> String {
    let last_part = directory.file_name().unwrap_or_default();
    plan::name_of_directory(&last_part.to_string_lossy())
}

#[cfg(test)]
mod tests;
