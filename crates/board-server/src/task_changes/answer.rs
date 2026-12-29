//! What is told of changes.

use board_core::task_changes::NotRecorded;
use serde::Serialize;

use super::budget::Budget;
use super::listing::{Described, Source};
use crate::repository_reads::ChangeKind;

/// What a question about changes is answered with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer<T> {
    /// Those of a task or of a phase.
    Changes(T),
    File(ChangedFile),
    Unavailable(Unavailable),
}

/// Why there is nothing to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Unavailable {
    /// `git` could not be started.
    NotStarted,
    TimedOut,
    Failed,
    CannotBeRead {
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<Unreadable>,
    },
    NotRecorded {
        reason: NotRecorded,
    },
    HasConflict,
    /// Nothing of the work on tasks is kept, by the server's setting.
    SwitchedOff,
    Busy,
}

/// What is known about why something cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Unreadable {
    GitTooOld,
    PrivateDirectoryOpen,
}

/// The changes of a task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskAnswer {
    pub from: ShownFrom,
    /// The subject of the commit that is shown; absent for working files, as are its id and page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// Not told, as it may be the id that the plan records.
    #[serde(skip)]
    pub commit: Option<String>,
    #[serde(rename = "url", skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(flatten)]
    pub changes: FileList,
}

/// What the changes of a task are those of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ShownFrom {
    WorkingFiles,
    Commit,
}

/// The changes of a phase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhaseAnswer {
    /// The subject of the commit that the phase ends at.
    #[serde(rename = "endsAt")]
    pub subject: String,
    #[serde(rename = "compareUrl", skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(flatten)]
    pub changes: FileList,
    /// One for each commit of the phase, the oldest first. Their files have no diffs.
    pub tasks: Vec<TaskFiles>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFiles {
    /// The id of the task, unless its commit is not certain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    pub subject: String,
    #[serde(rename = "url", skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(flatten)]
    pub changes: FileList,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileList {
    pub files: Vec<ChangedFile>,
    /// How many files there are beyond those listed.
    #[serde(rename = "moreFiles")]
    pub more: usize,
    #[serde(rename = "sum")]
    pub sums: Sums,
}

/// Sums over the whole change, the files that are not listed included.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sums {
    pub files: usize,
    pub added: u64,
    pub removed: u64,
    /// How many of the files have no counts, and so no part in the other sums.
    pub uncounted: usize,
}

impl FileList {
    /// The list of `described` before any file is in it.
    pub fn without_files(described: &[Described]) -> Self {
        let mut sums = Sums {
            files: described.len(),
            ..Sums::default()
        };
        for Described { file, .. } in described {
            if let (Some(added), Some(removed)) = (file.added, file.removed) {
                sums.added += added;
                sums.removed += removed;
            } else {
                sums.uncounted += 1;
            }
        }
        Self {
            files: Vec::new(),
            more: described.len(),
            sums,
        }
    }

    /// Takes in as many files as `budget` holds, and at most `most`. Gives back where the diffs of
    /// these come from.
    pub fn fill(
        &mut self,
        described: Vec<Described>,
        most: usize,
        budget: &mut Budget,
    ) -> Vec<Source> {
        let mut sources = Vec::new();
        for Described { file, source } in described.into_iter().take(most) {
            if !budget.spend(&file) {
                break;
            }
            self.files.push(file);
            self.more -= 1;
            sources.push(source);
        }
        sources
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    /// Relative to the top of the repository. What is not UTF-8 in it is replaced.
    pub path: String,
    /// The path before a rename.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    #[serde(rename = "change")]
    pub kind: FileKind,
    /// How many lines were added; absent, as is `removed`, when they are not counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u64>,
    pub diff: Diff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    TypeChanged,
}

impl From<ChangeKind> for FileKind {
    fn from(kind: ChangeKind) -> Self {
        match kind {
            ChangeKind::Added => Self::Added,
            ChangeKind::Modified | ChangeKind::Unmerged => Self::Modified,
            ChangeKind::Deleted => Self::Deleted,
            ChangeKind::Renamed => Self::Renamed,
            ChangeKind::TypeChanged => Self::TypeChanged,
        }
    }
}

/// What is told of the diff of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Diff {
    Shown {
        text: String,
    },
    /// Kept back until it is asked for, since it is seldom read.
    Folded,
    /// Kept back until it is asked for, since the answer holds no more.
    OnRequest,
    TooLarge,
    /// Not text. The sizes are in bytes.
    Binary {
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
    },
    NotShown {
        reason: Withheld,
    },
}

impl Diff {
    /// Whether it may be shown once it is asked for.
    pub const fn is_kept_back(&self) -> bool {
        matches!(self, Self::Folded | Self::OnRequest)
    }
}

/// Why the diff of a file is not shown, whatever is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Withheld {
    /// Its name is one of those that hold secrets, or its content is, or may be, that of such a
    /// file that is gone.
    #[serde(rename = "denied")]
    DenyList,
    /// A filter transforms it, so that its content is not what is committed.
    #[serde(rename = "filtered")]
    Filter,
    Submodule,
    /// The workspace has it in conflict.
    Conflict,
    /// It took the place of a directory or gave way to one, whose files its diff would hold.
    Directory,
    /// It could not be read, or there were too many new files to read them all.
    NotRead,
}
