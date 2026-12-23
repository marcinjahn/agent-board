//! An initiative as its planning files tell it: its phases, their tasks and how far they are.
//!
//! The files are `PHASES.json` in the initiative directory and `TASKS.json` in the directory of
//! each phase. The directory is named by a session, so it is not trusted: only those files are
//! ever opened, never through a symlink below the directory, and only up to fixed sizes. Only the
//! reduced [`Plan`] and [`Summary`] leave this module, and a [`Problem`] never tells a path or
//! anything a file holds.

mod open;
mod plan;

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde_json::Value;

use self::open::{Directory, Identity, OpenFile};
use self::plan::{Phases, PlannedPhase, ShownProblem, Task};
use crate::time::format_seconds;

pub use self::plan::{Plan, Summary};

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
    look_at_phases(&Directory::open(&canonical)?, &mut None)?;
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
    phases: Option<Good<Phases>>,
    /// The tasks of each phase, in the order of `phases`.
    tasks: Vec<PhaseTasks>,
    /// Why the last look failed, and when the first of the looks that failed since was.
    problem: Option<(Problem, Timestamp)>,
    plan: Plan,
    summary: Summary,
}

/// The reduced content of a file, and which file it was.
#[derive(Debug)]
struct Good<T> {
    identity: Identity,
    content: T,
}

#[derive(Debug, Default)]
struct PhaseTasks {
    dir: Option<String>,
    good: Option<Good<Vec<Task>>>,
    problem: Option<Problem>,
}

impl Reading {
    /// A reading of the directory at a canonical path as [`check`] returns it. It has no phases
    /// until the first [`look`](Self::look).
    #[must_use]
    pub fn new(directory: PathBuf) -> Self {
        let plan = Plan::new(name_from(&directory), None, Vec::new());
        Self {
            directory,
            phases: None,
            tasks: Vec::new(),
            problem: None,
            summary: plan.summary(),
            plan,
        }
    }

    /// Reads the files that changed since the last look, and those that could not be read then.
    /// `now` is the time a problem that begins with this look gets.
    pub fn look(&mut self, now: Timestamp) {
        let looked = Directory::open(&self.directory).and_then(|directory| {
            let phases = look_at_phases(&directory, &mut self.phases);
            self.look_at_tasks(&directory);
            phases
        });
        self.problem = looked.err().map(|problem| {
            let since = self.problem.map_or(now, |(_, since)| since);
            (problem, since)
        });
        self.plan = self.reduced();
        self.summary = self.plan.summary();
    }

    /// The plan as of the last look.
    #[must_use]
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// The summary of [`plan`](Self::plan).
    #[must_use]
    pub fn summary(&self) -> &Summary {
        &self.summary
    }

    fn look_at_tasks(&mut self, directory: &Directory) {
        // Phases can move within the file, so their tasks are found again by directory. Several
        // phases can name the same one: each has its own reading and counts towards the total, so
        // that a single file cannot be multiplied beyond it.
        let mut before: HashMap<String, VecDeque<Good<Vec<Task>>>> = HashMap::new();
        for tasks in self.tasks.drain(..) {
            if let (Some(dir), Some(good)) = (tasks.dir, tasks.good) {
                before.entry(dir).or_default().push_back(good);
            }
        }
        let mut bytes_left = MAX_BYTES_OF_ALL_TASKS;
        let phases = self.phases.iter().flat_map(|good| &good.content.phases);
        self.tasks = phases
            .map(|phase| {
                let mut good = phase
                    .dir
                    .as_ref()
                    .and_then(|dir| before.get_mut(dir)?.pop_front());
                let looked =
                    look_at_tasks_of(directory, phase.dir.as_deref(), &mut bytes_left, &mut good);
                PhaseTasks {
                    dir: phase.dir.clone(),
                    good,
                    problem: looked.err(),
                }
            })
            .collect();
    }

    fn reduced(&self) -> Plan {
        let read = self.phases.as_ref().map(|good| &good.content);
        let slug = read
            .and_then(|phases| phases.initiative.clone())
            .unwrap_or_else(|| name_from(&self.directory));
        let problem = self.problem.map(|(problem, since)| ShownProblem {
            reason: problem.to_string(),
            since: format_seconds(since),
        });
        let phases = read
            .into_iter()
            .flat_map(|phases| &phases.phases)
            .zip(&self.tasks)
            .map(|(phase, tasks)| PlannedPhase {
                fields: phase.shown.clone(),
                tasks: tasks.good.as_ref().map(|good| good.content.clone()),
                problem: tasks.problem.map(|problem| problem.to_string()),
            })
            .collect();
        Plan::new(slug, problem, phases)
    }
}

fn look_at_phases(directory: &Directory, good: &mut Option<Good<Phases>>) -> Result<(), Problem> {
    let file = directory
        .file(PlanningFile::Phases)?
        .ok_or(Problem::Missing(PlanningFile::Phases))?;
    read_if_changed(file, PlanningFile::Phases, good, plan::phases)
}

/// Looks at the `TASKS.json` of the phase in `dir`. That there is none is a problem only when
/// there was one before.
fn look_at_tasks_of(
    initiative: &Directory,
    dir: Option<&str>,
    bytes_left: &mut u64,
    good: &mut Option<Good<Vec<Task>>>,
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
    read_if_changed(file, PlanningFile::Tasks, good, plan::tasks)
}

/// Puts the reduced content of `file` in `good`, unless that was read from the same file. `good`
/// stays as it is when the file cannot be read.
fn read_if_changed<T>(
    file: OpenFile,
    name: PlanningFile,
    good: &mut Option<Good<T>>,
    reduce: fn(&Value) -> Result<T, Problem>,
) -> Result<(), Problem> {
    let identity = file.identity();
    if good.as_ref().is_some_and(|good| good.identity == identity) {
        return Ok(());
    }
    let document = serde_json::from_slice(&file.read()?).map_err(|_| Problem::InvalidJson(name))?;
    *good = Some(Good {
        identity,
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
