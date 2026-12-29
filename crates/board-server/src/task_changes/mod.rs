//! The files that a task or a phase has changed, read from its repository when they are asked for.
//!
//! Everything that is needed of the plan comes in as one owned value, so that nobody holds a lock
//! during a read. Nothing is kept for the next answer, and nothing is logged.

mod answer;
mod budget;
mod comparison;
mod finding;
mod gone_secrets;
mod limits;
mod listing;
mod new_file_patch;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use board_core::task_changes::{CommitId, DenyList, NotRecorded, RecordedPhase};

pub use self::answer::{Answer, ChangedFile, PhaseAnswer, TaskAnswer, Unavailable, Unreadable};
use self::answer::{FileList, ShownFrom, TaskFiles};
use self::budget::Budget;
use self::comparison::Comparison;
use self::gone_secrets::GoneSecrets;
use self::limits::Limits;
use self::listing::{Described, Source};
use crate::repository_reads::{MissingFile, ReadFailure, RepositoryPath, RepositoryReads};

/// What the plan says of the phase, or of the task in it, whose changes are asked for.
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub phase: RecordedPhase,
    /// The phase's own workspace.
    pub phase_workspace: Option<PathBuf>,
    /// The head of the phase's pull request, as last read.
    pub pull_request_head: Option<CommitId>,
    /// `None` for the changes of the whole phase.
    pub task: Option<AskedTask>,
}

#[derive(Debug, Clone, Default)]
pub struct AskedTask {
    pub id: String,
    pub workspace: Option<PathBuf>,
}

/// Why changes are not told. No reason holds a name or a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChangesFailure {
    #[error("the changes are not recorded: {0}")]
    NotRecorded(#[from] NotRecorded),
    #[error("a commit has a conflict")]
    HasConflict,
    #[error("the file is not one of the changed ones")]
    NotInList,
    #[error("the repository cannot be read: {0}")]
    CannotBeRead(#[from] ReadFailure),
}

impl ChangesFailure {
    /// What is answered instead of the changes; `None` when it is the question that is wrong.
    pub const fn unavailable(self) -> Option<Unavailable> {
        Some(match self {
            Self::NotRecorded(reason) => Unavailable::NotRecorded { reason },
            Self::HasConflict => Unavailable::HasConflict,
            Self::NotInList => return None,
            Self::CannotBeRead(failure) => match failure {
                ReadFailure::NotStarted(_) => Unavailable::NotStarted,
                ReadFailure::TimedOut => Unavailable::TimedOut,
                ReadFailure::Failed(_) => Unavailable::Failed,
                ReadFailure::CannotBeRead => Unavailable::CannotBeRead { reason: None },
                ReadFailure::PrivateDirectoryOpen => Unavailable::CannotBeRead {
                    reason: Some(Unreadable::PrivateDirectoryOpen),
                },
                ReadFailure::GitTooOld => Unavailable::CannotBeRead {
                    reason: Some(Unreadable::GitTooOld),
                },
                ReadFailure::Busy => Unavailable::Busy,
            },
        })
    }
}

/// Tells the changes of tasks and phases.
#[derive(Debug, Clone)]
pub struct TaskChanges {
    reads: RepositoryReads,
    deny: DenyList,
    limits: Limits,
}

/// The files of a comparison, and the denied ones that are gone in it.
struct Told {
    described: Vec<Described>,
    gone: Vec<MissingFile>,
}

impl TaskChanges {
    pub fn new(reads: RepositoryReads, deny: DenyList) -> Self {
        Self {
            reads,
            deny,
            limits: Limits::default(),
        }
    }

    /// The changes of the task that is asked for, with as many diffs as an answer holds.
    pub async fn task(&self, asked: &Asked) -> Result<TaskAnswer, ChangesFailure> {
        let task = asked.task.as_ref().ok_or(NotRecorded::NothingKnown)?;
        let found = finding::task(&self.reads, asked, task, self.limits.commits).await?;
        let comparison = found.comparison();
        let Told { described, gone } = self.told(comparison).await?;
        let secrets = GoneSecrets::read(comparison, gone, &self.limits).await?;

        let mut budget = Budget::new(self.limits.answer_bytes);
        let mut answer = TaskAnswer {
            from: found
                .commit()
                .map_or(ShownFrom::WorkingFiles, |_| ShownFrom::Commit),
            subject: found.commit().map(|commit| commit.subject.clone()),
            commit: found.commit().map(|commit| commit.id.to_string()),
            link: found.link().map(str::to_owned),
            changes: FileList::without_files(&described),
        };
        budget.spend(&answer);
        let sources = answer
            .changes
            .fill(described, self.limits.files, &mut budget);
        let files = &mut answer.changes.files;
        self.add_diffs(comparison, files, sources, &secrets, &mut budget)
            .await?;
        Ok(answer)
    }

    /// The changes of the whole phase, with as many diffs as an answer holds, and the files that
    /// each of its commits changed.
    pub async fn phase(&self, asked: &Asked) -> Result<PhaseAnswer, ChangesFailure> {
        let found = finding::phase(&self.reads, asked, self.limits.commits).await?;
        let comparison = found.comparison();
        let Told {
            described,
            mut gone,
        } = self.told(comparison).await?;
        let mut of_commits = Vec::with_capacity(found.commits.len());
        for step in found.steps() {
            let told = self.told(step).await?;
            // A file that came and went within the phase is in none of its changes as a whole.
            gone.extend(told.gone);
            of_commits.push(told.described);
        }
        let secrets = GoneSecrets::read(comparison, gone, &self.limits).await?;

        let mut budget = Budget::new(self.limits.answer_bytes);
        let mut answer = PhaseAnswer {
            subject: found.subject().to_owned(),
            link: found.link.clone(),
            changes: FileList::without_files(&described),
            tasks: found
                .commits
                .iter()
                .zip(&of_commits)
                .map(|(commit, described)| TaskFiles {
                    task: commit.task.clone(),
                    subject: commit.subject.clone(),
                    link: commit.link.clone(),
                    changes: FileList::without_files(described),
                })
                .collect(),
        };
        budget.spend(&answer);
        let sources = answer
            .changes
            .fill(described, self.limits.files, &mut budget);
        for (task, described) in answer.tasks.iter_mut().zip(of_commits) {
            task.changes.fill(described, self.limits.files, &mut budget);
        }
        let files = &mut answer.changes.files;
        self.add_diffs(comparison, files, sources, &secrets, &mut budget)
            .await?;
        Ok(answer)
    }

    /// One file of the task that is asked for, or of the phase, with its diff unless its state
    /// keeps that back. `path` has to be exactly that of a changed file.
    pub async fn file(&self, asked: &Asked, path: &[u8]) -> Result<ChangedFile, ChangesFailure> {
        let path = RepositoryPath::new(path).ok_or(ChangesFailure::NotInList)?;
        if let Some(task) = &asked.task {
            let found = finding::task(&self.reads, asked, task, self.limits.commits).await?;
            self.file_of(found.comparison(), &[], &path).await
        } else {
            let found = finding::phase(&self.reads, asked, self.limits.commits).await?;
            let steps: Vec<_> = found.steps().collect();
            self.file_of(found.comparison(), &steps, &path).await
        }
    }

    /// The file at `path` in `comparison`, which is made up of `steps` when it has any.
    async fn file_of(
        &self,
        comparison: Comparison<'_>,
        steps: &[Comparison<'_>],
        path: &RepositoryPath,
    ) -> Result<ChangedFile, ChangesFailure> {
        let entries = listing::entries(comparison).await?;
        let mut gone = gone_secrets::gone_files(comparison, &entries, &self.deny).await?;
        let described =
            listing::describe_one(comparison, entries, path, &self.deny, &self.limits).await?;
        if !described.file.diff.is_kept_back() {
            return Ok(described.file);
        }
        for step in steps {
            let entries = listing::entries(*step).await?;
            gone.extend(gone_secrets::gone_files(*step, &entries, &self.deny).await?);
        }
        let secrets = GoneSecrets::read(comparison, gone, &self.limits).await?;
        Ok(listing::with_diff(comparison, described, &secrets, &self.limits).await?)
    }

    async fn told(&self, comparison: Comparison<'_>) -> Result<Told, ReadFailure> {
        let entries = listing::entries(comparison).await?;
        let gone = gone_secrets::gone_files(comparison, &entries, &self.deny).await?;
        let described = listing::describe(comparison, entries, &self.deny, &self.limits).await?;
        Ok(Told { described, gone })
    }

    async fn add_diffs(
        &self,
        comparison: Comparison<'_>,
        files: &mut [ChangedFile],
        sources: Vec<Source>,
        secrets: &GoneSecrets,
        budget: &mut Budget,
    ) -> Result<(), ReadFailure> {
        let most = self.limits.diff_calls;
        listing::add_diffs(comparison, files, sources, secrets, most, budget).await
    }
}
