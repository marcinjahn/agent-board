//! The two states that a change lies between.

use crate::repository_reads::{
    Attributes, Change, CommitReads, MissingFile, NewFile, ObjectId, ReadFailure, RepositoryPath,
    WorkspaceReads,
};

/// An open read, with or without working files.
#[derive(Debug)]
pub enum Reads {
    Commits(Box<CommitReads>),
    Workspace(Box<WorkspaceReads>),
}

impl Reads {
    pub fn commits(&self) -> &CommitReads {
        match self {
            Self::Commits(commits) => commits,
            Self::Workspace(workspace) => workspace.commits(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Comparison<'a> {
    /// The working files with `HEAD`.
    Working(&'a WorkspaceReads),
    /// A commit with its first parent.
    Commit {
        reads: &'a CommitReads,
        id: &'a ObjectId,
    },
    Range {
        reads: &'a CommitReads,
        from: &'a ObjectId,
        to: &'a ObjectId,
    },
}

impl Comparison<'_> {
    pub async fn changes(self) -> Result<Vec<Change>, ReadFailure> {
        match self {
            Self::Working(workspace) => workspace.changes().await,
            Self::Commit { reads, id } => reads.changes_of(id).await,
            Self::Range { reads, from, to } => reads.changes(from, to).await,
        }
    }

    /// The working files that version control has not seen.
    pub async fn new_files(self) -> Result<Vec<RepositoryPath>, ReadFailure> {
        match self {
            Self::Working(workspace) => workspace.new_files().await,
            Self::Commit { .. } | Self::Range { .. } => Ok(Vec::new()),
        }
    }

    pub async fn new_file(self, path: &RepositoryPath) -> Result<NewFile, ReadFailure> {
        match self {
            Self::Working(workspace) => workspace.new_file(path).await,
            Self::Commit { .. } | Self::Range { .. } => Err(ReadFailure::CannotBeRead),
        }
    }

    pub async fn patch(
        self,
        path: &RepositoryPath,
        old_path: Option<&RepositoryPath>,
    ) -> Result<Vec<u8>, ReadFailure> {
        match self {
            Self::Working(workspace) => workspace.patch(path, old_path).await,
            Self::Commit { reads, id } => reads.patch_of(id, path, old_path).await,
            Self::Range { reads, from, to } => reads.patch(from, to, path, old_path).await,
        }
    }

    pub async fn attributes(
        self,
        paths: &[RepositoryPath],
    ) -> Result<Vec<Attributes>, ReadFailure> {
        match self {
            Self::Working(workspace) => workspace.attributes(paths).await,
            Self::Commit { reads, id } => reads.attributes(id, paths).await,
            Self::Range { reads, to, .. } => reads.attributes(to, paths).await,
        }
    }

    /// The size of a working file; `None` for one that cannot be read, and between commits.
    pub async fn working_size(self, path: &RepositoryPath) -> Option<u64> {
        match self {
            Self::Working(workspace) => workspace.size(path).await.ok(),
            Self::Commit { .. } | Self::Range { .. } => None,
        }
    }

    /// The files that the index still has and the workspace has not. Between commits there are none:
    /// what is gone there is a change.
    pub async fn missing_files(self) -> Result<Vec<MissingFile>, ReadFailure> {
        match self {
            Self::Working(workspace) => workspace.missing_files().await,
            Self::Commit { .. } | Self::Range { .. } => Ok(Vec::new()),
        }
    }

    /// The sizes of committed contents, in their order.
    pub async fn sizes(self, contents: &[ObjectId]) -> Result<Vec<u64>, ReadFailure> {
        self.commits().sizes(contents).await
    }

    /// A committed content.
    pub async fn content(self, content: &ObjectId) -> Result<Vec<u8>, ReadFailure> {
        self.commits().content(content).await
    }
}

impl<'a> Comparison<'a> {
    const fn commits(self) -> &'a CommitReads {
        match self {
            Self::Working(workspace) => workspace.commits(),
            Self::Commit { reads, .. } | Self::Range { reads, .. } => reads,
        }
    }
}
