//! Where the changes of a task or of a phase are.

use std::io;
use std::path::Path;

use board_core::task_changes::{
    BaseOrigin, Commit, CommitId, HostedRepository, NotRecorded, Range, RecordedPhase,
    RecordedTask, is_conflicted,
};

use super::comparison::{Comparison, Reads};
use super::{Asked, AskedTask, ChangesFailure};
use crate::repository_reads::{
    self, CommitReads, ObjectId, ReadFailure, RepositoryPath, RepositoryReads, WorkspaceReads,
};

#[derive(Debug)]
pub enum FoundTask {
    /// It is still in its working files.
    Working(Box<WorkspaceReads>),
    Committed {
        reads: Reads,
        commit: repository_reads::Commit,
        /// The page of the commit.
        link: Option<String>,
    },
}

impl FoundTask {
    pub fn comparison(&self) -> Comparison<'_> {
        match self {
            Self::Working(workspace) => Comparison::Working(workspace),
            Self::Committed { reads, commit, .. } => Comparison::Commit {
                reads: reads.commits(),
                id: &commit.id,
            },
        }
    }

    pub fn commit(&self) -> Option<&repository_reads::Commit> {
        match self {
            Self::Working(_) => None,
            Self::Committed { commit, .. } => Some(commit),
        }
    }

    pub fn link(&self) -> Option<&str> {
        match self {
            Self::Working(_) => None,
            Self::Committed { link, .. } => link.as_deref(),
        }
    }
}

#[derive(Debug)]
pub struct FoundPhase {
    pub reads: Reads,
    base: ObjectId,
    head: ObjectId,
    /// The oldest first, and at least one.
    pub commits: Vec<FoundCommit>,
    /// The page that compares its head with its base.
    pub link: Option<String>,
}

#[derive(Debug)]
pub struct FoundCommit {
    pub id: ObjectId,
    pub subject: String,
    /// The id of the task that it is of, if that is certain.
    pub task: Option<String>,
    pub link: Option<String>,
}

impl FoundPhase {
    pub fn comparison(&self) -> Comparison<'_> {
        Comparison::Range {
            reads: self.reads.commits(),
            from: &self.base,
            to: &self.head,
        }
    }

    /// What each of its commits changed.
    pub fn steps(&self) -> impl Iterator<Item = Comparison<'_>> {
        self.commits.iter().map(|commit| Comparison::Commit {
            reads: self.reads.commits(),
            id: &commit.id,
        })
    }

    pub fn subject(&self) -> &str {
        self.commits.last().map_or("", |commit| &commit.subject)
    }
}

/// The changes of `task`: in its workspace while that stands, else in the commits of its phase,
/// of which there are at most `most_commits`.
pub async fn task(
    reads: &RepositoryReads,
    asked: &Asked,
    task: &AskedTask,
    most_commits: usize,
) -> Result<FoundTask, ChangesFailure> {
    let root = repository_of(&asked.phase)?;
    let recorded = asked
        .phase
        .tasks
        .iter()
        .find(|recorded| recorded.id == task.id)
        .ok_or(NotRecorded::NothingKnown)?;
    let mut unread = None;
    if let Some(workspace) = &task.workspace {
        match reads.workspace(root, workspace).await {
            Ok(workspace) => return in_workspace(workspace, asked, recorded).await,
            Err(failure @ (ReadFailure::CannotBeRead | ReadFailure::PrivateDirectoryOpen)) => {
                unread = stands(workspace).await.then_some(failure);
            }
            Err(failure) => return Err(failure.into()),
        }
    }
    match in_range(reads, asked, recorded, most_commits).await {
        Err(ChangesFailure::NotRecorded(reason)) => {
            Err(unread.map_or_else(|| reason.into(), Into::into))
        }
        // The workspace told why, which says more than a failure that names no reason.
        Err(ChangesFailure::CannotBeRead(ReadFailure::CannotBeRead))
            if unread == Some(ReadFailure::PrivateDirectoryOpen) =>
        {
            Err(ReadFailure::PrivateDirectoryOpen.into())
        }
        found => found,
    }
}

async fn in_workspace(
    workspace: WorkspaceReads,
    asked: &Asked,
    recorded: &RecordedTask,
) -> Result<FoundTask, ChangesFailure> {
    let commits = workspace.commits();
    let head = commits.commit(workspace.head()).await?;
    if recorded.message.as_deref() != Some(head.subject.as_str()) {
        refuse_conflict(commits, &[&head.id]).await?;
        return Ok(FoundTask::Working(Box::new(workspace)));
    }
    refuse_conflict(commits, &with_first_parent(&head)).await?;
    let is_pushed = match pushed_head(commits, asked).await? {
        Pushed::Held(pushed) => commits.is_ancestor(&head.id, &pushed).await?,
        Pushed::Missing | Pushed::NotNamed => false,
    };
    let link = commit_link(&asked.phase, &head.id).filter(|_| is_pushed);
    Ok(FoundTask::Committed {
        reads: Reads::Workspace(Box::new(workspace)),
        commit: head,
        link,
    })
}

async fn in_range(
    reads: &RepositoryReads,
    asked: &Asked,
    recorded: &RecordedTask,
    most_commits: usize,
) -> Result<FoundTask, ChangesFailure> {
    let open = open_range(reads, asked, most_commits).await?;
    let found = open.range.commit_of(recorded, &asked.phase.tasks)?;
    let id = ObjectId::new(found.id.as_str()).ok_or(NotRecorded::CommitNotFound)?;
    let commits = open.reads.commits();
    let commit = commits.commit(&id).await?;
    refuse_conflict(commits, &with_first_parent(&commit)).await?;
    let link = commit_link(&asked.phase, &id).filter(|_| open.is_pushed);
    Ok(FoundTask::Committed {
        reads: open.reads,
        commit,
        link,
    })
}

/// The changes of the phase, between its base and its head, with at most `most_commits`.
pub async fn phase(
    reads: &RepositoryReads,
    asked: &Asked,
    most_commits: usize,
) -> Result<FoundPhase, ChangesFailure> {
    let open = open_range(reads, asked, most_commits).await?;
    let phase = &asked.phase;
    let commits: Vec<_> = open
        .range
        .commits
        .iter()
        .filter_map(|commit| {
            let id = ObjectId::new(commit.id.as_str())?;
            let mut claiming = phase.tasks.iter().filter(|task| {
                open.range
                    .commit_of(task, &phase.tasks)
                    .is_ok_and(|found| found.id == commit.id)
            });
            let task = claiming.next().filter(|_| claiming.next().is_none());
            Some(FoundCommit {
                link: commit_link(phase, &id).filter(|_| open.is_pushed),
                id,
                subject: commit.subject.clone(),
                task: task.map(|task| task.id.clone()),
            })
        })
        .collect();
    let mut read = vec![&open.base];
    read.extend(commits.iter().map(|commit| &commit.id));
    refuse_conflict(open.reads.commits(), &read).await?;
    let link = compare_link(phase, &open.base, &open.head).filter(|_| open.is_pushed);
    Ok(FoundPhase {
        reads: open.reads,
        base: open.base,
        head: open.head,
        commits,
        link,
    })
}

/// The commits of a phase, which can be taken as its own.
struct OpenRange {
    reads: Reads,
    base: ObjectId,
    head: ObjectId,
    /// The oldest commit first.
    range: Range,
    /// Whether the remote is known to have the head, and so every commit.
    is_pushed: bool,
}

async fn open_range(
    reads: &RepositoryReads,
    asked: &Asked,
    most_commits: usize,
) -> Result<OpenRange, ChangesFailure> {
    let root = repository_of(&asked.phase)?;
    // A read of a workspace waits for the repository's turn, which one of its commits holds, so the
    // workspace is opened first and also serves what is asked of the commits.
    let (reads, own_head, unread) = match own_workspace(reads, root, asked).await? {
        OwnWorkspace::Read(workspace) => {
            let head = workspace.head().clone();
            (Reads::Workspace(workspace), Some(head), None)
        }
        OwnWorkspace::Absent => {
            let commits = reads.commits(root).await?;
            (Reads::Commits(Box::new(commits)), None, None)
        }
        OwnWorkspace::Unread(failure) => {
            let commits = reads.commits(root).await?;
            (Reads::Commits(Box::new(commits)), None, Some(failure))
        }
    };
    let commits = reads.commits();
    let phase = &asked.phase;
    let pushed = pushed_head(commits, asked).await?;
    let tracked = match &phase.branch {
        Some(branch) => commits.remote_branch_head(branch).await?,
        None => None,
    };
    let found = match &pushed {
        Pushed::Held(recorded) => {
            let rewritten = [own_head, tracked.clone()].into_iter().flatten();
            current_range(commits, phase, recorded, rewritten, most_commits).await?
        }
        Pushed::Missing | Pushed::NotNamed => {
            let Some(head) = own_head else {
                return Err(match (unread, &pushed) {
                    (Some(failure), _) => failure.into(),
                    (None, Pushed::Missing) => ReadFailure::CannotBeRead.into(),
                    (None, _) => NotRecorded::NothingKnown.into(),
                });
            };
            trusted_range(commits, phase, &head, most_commits)
                .await?
                .map(|(base, range)| (base, head, range))
        }
    };
    let Some((base, head, range)) = found else {
        return Err(if phase.base.is_some() {
            NotRecorded::BaseDoesNotFit.into()
        } else {
            NotRecorded::BaseNotRecorded.into()
        });
    };
    let is_pushed = match (&pushed, &tracked) {
        (Pushed::Held(recorded), _) if *recorded == head => true,
        (_, Some(tracked)) => commits.is_ancestor(&head, tracked).await?,
        (_, None) => false,
    };
    Ok(OpenRange {
        reads,
        base,
        head,
        range,
        is_pushed,
    })
}

/// What the phase's own workspace gives while the phase is worked on.
enum OwnWorkspace {
    Read(Box<WorkspaceReads>),
    /// None is known, or it is gone.
    Absent,
    Unread(ReadFailure),
}

async fn own_workspace(
    reads: &RepositoryReads,
    root: &Path,
    asked: &Asked,
) -> Result<OwnWorkspace, ReadFailure> {
    let Some(path) = asked
        .phase_workspace
        .as_deref()
        .filter(|_| asked.phase.in_progress)
    else {
        return Ok(OwnWorkspace::Absent);
    };
    match reads.workspace(root, path).await {
        Ok(workspace) => Ok(OwnWorkspace::Read(Box::new(workspace))),
        // What the repository's commits could be read with would fail the same way.
        Err(
            failure @ (ReadFailure::Busy | ReadFailure::GitTooOld | ReadFailure::NotStarted(_)),
        ) => Err(failure),
        Err(ReadFailure::CannotBeRead | ReadFailure::PrivateDirectoryOpen)
            if !stands(path).await =>
        {
            Ok(OwnWorkspace::Absent)
        }
        Err(failure) => Ok(OwnWorkspace::Unread(failure)),
    }
}

/// The base, the head and the commits of the phase whose `recorded` head the repository holds: of
/// the first of `rewritten` that a rebase made of it and that was committed later than it, else of
/// the recorded one itself.
async fn current_range(
    commits: &CommitReads,
    phase: &RecordedPhase,
    recorded: &ObjectId,
    rewritten: impl Iterator<Item = ObjectId>,
    most: usize,
) -> Result<Option<(ObjectId, ObjectId, Range)>, ReadFailure> {
    let of_recorded = trusted_range(commits, phase, recorded, most).await?;
    let earlier = of_recorded.as_ref().map(|(_, range)| range);
    let recorded_at = commits.commit(recorded).await?.committed_at;
    for head in rewritten {
        // What the recorded one was rewritten from, such as in a workspace left behind, is older.
        let committed_at = commits.commit(&head).await?.committed_at;
        let is_later = committed_at
            .zip(recorded_at)
            .is_some_and(|(committed_at, recorded_at)| committed_at > recorded_at);
        if !is_later {
            continue;
        }
        // One that descends from the other was not rewritten.
        if commits.is_ancestor(&head, recorded).await?
            || commits.is_ancestor(recorded, &head).await?
        {
            continue;
        }
        if let Some((base, range)) = trusted_range(commits, phase, &head, most).await?
            && range.takes_over(earlier, &phase.tasks)
        {
            return Ok(Some((base, head, range)));
        }
    }
    Ok(of_recorded.map(|(base, range)| (base, recorded.clone(), range)))
}

/// The base and the commits of the phase that ends at `head`, if they can be taken as its own: from
/// the recorded base, else from where it left the default branch of the remote.
async fn trusted_range(
    commits: &CommitReads,
    phase: &RecordedPhase,
    head: &ObjectId,
    most: usize,
) -> Result<Option<(ObjectId, Range)>, ReadFailure> {
    if let Some(recorded) = &phase.base
        && let Some(base) = commits.held(recorded.as_str()).await?
    {
        let range = range_between(commits, &base, head, most).await?;
        if range.is_trusted(BaseOrigin::Recorded, &phase.tasks) {
            return Ok(Some((base, range)));
        }
    }
    for default in commits.default_branch_heads(phase.branch.as_ref()).await? {
        if let Some(base) = commits.merge_base(head, &default).await? {
            let range = range_between(commits, &base, head, most).await?;
            if range.is_trusted(BaseOrigin::Derived, &phase.tasks) {
                return Ok(Some((base, range)));
            }
        }
    }
    Ok(None)
}

/// The commits between `base` and `head`. When there are more than `most`, the base is taken to be
/// a wrong one.
async fn range_between(
    commits: &CommitReads,
    base: &ObjectId,
    head: &ObjectId,
    most: usize,
) -> Result<Range, ReadFailure> {
    let unfit = Range {
        base_is_ancestor: false,
        commits: Vec::new(),
    };
    if !commits.is_ancestor(base, head).await? {
        return Ok(unfit);
    }
    let newest_first = commits.commits(base, head, most + 1).await?;
    if newest_first.len() > most {
        return Ok(unfit);
    }
    let commits: Option<Vec<_>> = newest_first
        .into_iter()
        .rev()
        .map(|commit| {
            Some(Commit {
                id: commit_id(&commit.id)?,
                subject: commit.subject,
            })
        })
        .collect();
    Ok(Range {
        base_is_ancestor: true,
        commits: commits.ok_or(ReadFailure::CannotBeRead)?,
    })
}

/// What is known of the phase's head on the remote.
enum Pushed {
    Held(ObjectId),
    /// It is named, but the repository does not hold it.
    Missing,
    NotNamed,
}

async fn pushed_head(commits: &CommitReads, asked: &Asked) -> Result<Pushed, ReadFailure> {
    let of_commit_url = asked
        .phase
        .commit_url
        .as_ref()
        .and_then(|address| CommitId::from_text(address.sha()));
    let mut found = Pushed::NotNamed;
    for id in of_commit_url.iter().chain(&asked.pull_request_head) {
        if let Some(head) = commits.held(id.as_str()).await? {
            return Ok(Pushed::Held(head));
        }
        found = Pushed::Missing;
    }
    Ok(found)
}

/// The two commits that the changes of `commit` lie between; one for the first of all.
fn with_first_parent(commit: &repository_reads::Commit) -> Vec<&ObjectId> {
    commit
        .parents
        .first()
        .into_iter()
        .chain([&commit.id])
        .collect()
}

async fn refuse_conflict(commits: &CommitReads, ids: &[&ObjectId]) -> Result<(), ChangesFailure> {
    for id in ids {
        let names = commits.root_names(id).await?;
        if is_conflicted(names.iter().map(RepositoryPath::as_bytes)) {
            return Err(ChangesFailure::HasConflict);
        }
    }
    Ok(())
}

fn repository_of(phase: &RecordedPhase) -> Result<&Path, NotRecorded> {
    phase
        .repository
        .as_deref()
        .map(Path::new)
        .ok_or(NotRecorded::NothingKnown)
}

fn compare_link(phase: &RecordedPhase, base: &ObjectId, head: &ObjectId) -> Option<String> {
    let hosted = HostedRepository::of(phase.commit_url.as_ref(), phase.pr_url.as_deref())?;
    Some(hosted.compare_url(&commit_id(base)?, &commit_id(head)?))
}

fn commit_link(phase: &RecordedPhase, id: &ObjectId) -> Option<String> {
    let hosted = HostedRepository::of(phase.commit_url.as_ref(), phase.pr_url.as_deref())?;
    Some(hosted.commit_url(&commit_id(id)?))
}

fn commit_id(id: &ObjectId) -> Option<CommitId> {
    CommitId::from_text(id.as_str())
}

/// Whether there is anything at `path`, a link that leads nowhere included.
async fn stands(path: &Path) -> bool {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(error) => !matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        ),
    })
    .await
    .unwrap_or(true)
}
