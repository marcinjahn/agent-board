//! Reads of the working files of a workspace.

use std::sync::Arc;

use tokio::sync::OnceCell;

use super::changes::{Attributes, Change, changes};
use super::commits::{CommitReads, ObjectId, comparison_with, names, read_attributes};
use super::files::{Found, RepositoryPath, read_up_to};
use super::snapshot::{MissingFile, Snapshot, Workspace};
use super::{ReadFailure, blocking, refused};

/// A read of the working files of a workspace, which holds the repository's turn.
///
/// Its lists, patches and attributes all show the files as they were at the first of these calls.
#[derive(Debug)]
pub struct WorkspaceReads {
    commits: CommitReads,
    workspace: Arc<Workspace>,
    head: ObjectId,
    snapshot: OnceCell<Result<Snapshot, ReadFailure>>,
}

/// A file that the index does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewFile {
    File {
        size: u64,
        is_executable: bool,
        /// `None` for a file that is larger than is read.
        content: Option<Vec<u8>>,
    },
    /// A symbolic link, which is not followed.
    Link { target: Vec<u8> },
}

impl WorkspaceReads {
    pub(super) fn new(commits: CommitReads, workspace: Workspace, head: ObjectId) -> Self {
        Self {
            commits,
            workspace: Arc::new(workspace),
            head,
            snapshot: OnceCell::new(),
        }
    }

    /// The commits of the repository, in the same turn.
    #[must_use]
    pub const fn commits(&self) -> &CommitReads {
        &self.commits
    }

    /// The commit that the working files are compared with.
    #[must_use]
    pub const fn head(&self) -> &ObjectId {
        &self.head
    }

    async fn snapshot(&self) -> Result<&Snapshot, ReadFailure> {
        self.snapshot
            .get_or_init(|| Snapshot::take(&self.commits, &self.workspace))
            .await
            .as_ref()
            .map_err(|failure| *failure)
    }

    /// The files that differ from `HEAD`, without the new ones that the index does not know. One
    /// that cannot be read, or is too large, has no lines.
    pub async fn changes(&self) -> Result<Vec<Change>, ReadFailure> {
        let snapshot = self.snapshot().await?;
        let call = snapshot
            .call(&self.commits)
            .arguments(comparison_with(&self.head, true));
        changes(&self.commits.git().read(call).await?)
            .map(|changes| snapshot.completed(changes))
            .ok_or(ReadFailure::CannotBeRead)
    }

    /// The patch of one file against `HEAD`, with its name before a rename.
    pub async fn patch(
        &self,
        path: &RepositoryPath,
        old_path: Option<&RepositoryPath>,
    ) -> Result<Vec<u8>, ReadFailure> {
        let snapshot = self.snapshot().await?;
        if ![Some(path), old_path]
            .into_iter()
            .flatten()
            .all(|path| snapshot.is_shown(path))
        {
            return Err(ReadFailure::CannotBeRead);
        }
        let call = snapshot
            .call(&self.commits)
            .arguments(comparison_with(&self.head, false))
            .arguments(names(path, old_path));
        self.commits.git().read(call).await
    }

    /// The files that neither the index nor an ignore rule knows. A repository inside the
    /// workspace is one entry, which cannot be read.
    pub async fn new_files(&self) -> Result<Vec<RepositoryPath>, ReadFailure> {
        Ok(self.snapshot().await?.new_files().to_vec())
    }

    /// The files that the index knows and the workspace no longer has, also those that `HEAD` does
    /// not have either. Submodules are left out.
    pub async fn missing_files(&self) -> Result<Vec<MissingFile>, ReadFailure> {
        Ok(self.snapshot().await?.missing().to_vec())
    }

    /// A new file as it is at this moment.
    pub async fn new_file(&self, path: &RepositoryPath) -> Result<NewFile, ReadFailure> {
        let workspace = Arc::clone(&self.workspace);
        let path = path.clone();
        let limit = self.commits.shared().file_limit;
        blocking(move || match workspace.tree.find(path.as_os_str())? {
            Found::File {
                file,
                size,
                is_executable,
            } => Ok(NewFile::File {
                size,
                is_executable,
                content: read_up_to(file, limit)?,
            }),
            Found::Link(target) => Ok(NewFile::Link { target }),
            Found::Directory => Err(refused()),
        })
        .await
    }

    /// The size of a working file at this moment.
    pub async fn size(&self, path: &RepositoryPath) -> Result<u64, ReadFailure> {
        let workspace = Arc::clone(&self.workspace);
        let path = path.clone();
        blocking(move || workspace.tree.size(path.as_os_str())).await
    }

    /// The attributes that the workspace gives to `paths`, in their order.
    pub async fn attributes(
        &self,
        paths: &[RepositoryPath],
    ) -> Result<Vec<Attributes>, ReadFailure> {
        let snapshot = self.snapshot().await?;
        read_attributes(self.commits.git(), paths, || snapshot.call(&self.commits)).await
    }
}
