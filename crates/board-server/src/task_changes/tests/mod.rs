mod limits;
mod moved_secrets;
mod phases;
mod states;
mod tasks;
mod untouched;

use board_core::commit_address::CommitAddress;
use board_core::task_changes::{CommitId, DenyList, RecordedPhase, RecordedTask};

use super::answer::{ChangedFile, Diff, FileKind, FileList, Withheld};
use super::limits::Limits;
use super::{Asked, AskedTask, TaskChanges};
use crate::repository_reads::RepositoryReads;
use crate::repository_reads::tests::fixture::Fixture;

fn changes(fixture: &Fixture) -> TaskChanges {
    TaskChanges::new(
        RepositoryReads::open(fixture.settings()),
        DenyList::default(),
    )
}

fn changes_within(fixture: &Fixture, limits: Limits) -> TaskChanges {
    TaskChanges {
        limits,
        ..changes(fixture)
    }
}

const fn not_shown(reason: Withheld) -> Diff {
    Diff::NotShown { reason }
}

fn commit_id(fixture: &Fixture, revision: &str) -> CommitId {
    CommitId::from_text(fixture.id(revision).as_str()).expect("a commit id")
}

fn address(fixture: &Fixture, revision: &str) -> CommitAddress {
    let id = commit_id(fixture, revision);
    CommitAddress::from_url(&commit_page(&id)).expect("an address")
}

fn commit_page(id: &CommitId) -> String {
    format!("https://github.com/owner/repo/commit/{id}")
}

/// A finished task whose commit has the subject `message`.
fn finished(id: &str, message: &str) -> RecordedTask {
    RecordedTask {
        id: id.to_owned(),
        completed_implementation: true,
        message: Some(message.to_owned()),
        ..RecordedTask::default()
    }
}

/// A phase in the repository of `fixture`, with nothing more recorded than its tasks.
fn phase_with(fixture: &Fixture, tasks: Vec<RecordedTask>) -> Asked {
    let repository = fixture.path("repository");
    Asked {
        phase: RecordedPhase {
            repository: Some(repository.to_str().expect("text").to_owned()),
            tasks,
            ..RecordedPhase::default()
        },
        ..Asked::default()
    }
}

/// The task `id` of the phase, whose workspace is recorded to be the directory `workspace`.
fn task_of(asked: &Asked, fixture: &Fixture, id: &str, workspace: Option<&str>) -> Asked {
    Asked {
        task: Some(AskedTask {
            id: id.to_owned(),
            workspace: workspace.map(|name| fixture.path(name)),
        }),
        ..asked.clone()
    }
}

/// Makes `revision` the default branch of the remote, as it was last fetched.
fn set_remote_head(fixture: &Fixture, revision: &str) {
    let id = fixture.id(revision);
    let remote = "https://example.invalid/repository";
    fixture.git("repository", &["remote", "add", "origin", remote]);
    let branch = "refs/remotes/origin/main";
    fixture.git("repository", &["update-ref", branch, id.as_str()]);
    let head = "refs/remotes/origin/HEAD";
    fixture.git("repository", &["symbolic-ref", head, branch]);
}

fn names(list: &FileList) -> Vec<&str> {
    list.files.iter().map(|file| file.path.as_str()).collect()
}

/// The path, the old path, the kind and the counts of a file.
type Row<'a> = (&'a str, Option<&'a str>, FileKind, Option<u64>, Option<u64>);

fn rows(list: &FileList) -> Vec<Row<'_>> {
    list.files
        .iter()
        .map(|file| {
            let old_path = file.old_path.as_deref();
            (
                file.path.as_str(),
                old_path,
                file.kind,
                file.added,
                file.removed,
            )
        })
        .collect()
}

fn named<'a>(list: &'a FileList, path: &str) -> &'a ChangedFile {
    list.files
        .iter()
        .find(|file| file.path == path)
        .expect("the file is listed")
}

fn text(file: &ChangedFile) -> &str {
    match &file.diff {
        Diff::Shown { text } => text,
        other => panic!("{} is not shown: {other:?}", file.path),
    }
}
