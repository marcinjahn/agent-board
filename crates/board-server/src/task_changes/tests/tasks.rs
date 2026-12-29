use board_core::task_changes::{CommitId, NotRecorded};

use super::super::ChangesFailure;
use super::super::answer::{Sums, Unavailable, Unreadable};
use super::*;
use crate::repository_reads::ReadFailure;

/// The first task has the commit "Add one" on the branch `phase`, and the second "Add two".
fn with_two_commits(fixture: &Fixture) -> Asked {
    fixture.git("repository", &["switch", "-q", "-c", "phase"]);
    fixture.write("repository/one.txt", "one\n");
    fixture.commit("repository", "Add one");
    fixture.write("repository/two.txt", "two\n");
    fixture.commit("repository", "Add two");
    let tasks = vec![finished("1", "Add one"), finished("2", "Add two")];
    let mut asked = phase_with(fixture, tasks);
    asked.phase.base = Some(commit_id(fixture, "main"));
    asked.phase.commit_url = Some(address(fixture, "phase"));
    asked
}

#[tokio::test]
async fn a_task_in_work_shows_its_working_files() {
    let fixture = Fixture::new();
    fixture.write("workspace/.gitignore", "ignored.txt\n");
    fixture.write("workspace/ignored.txt", "ignored\n");
    fixture.write("workspace/noted.txt", "noted\n");
    fixture.git("workspace", &["add", "-N", "noted.txt"]);
    let phase = phase_with(&fixture, vec![finished("1", "Add one")]);

    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    let answer = changes(&fixture).task(&asked).await.expect("the changes");

    let moved = Some("old name.txt");
    assert_eq!(
        rows(&answer.changes),
        [
            (".gitignore", None, FileKind::Added, Some(1), Some(0)),
            ("changed.txt", None, FileKind::Modified, Some(1), Some(1)),
            ("gone.txt", None, FileKind::Deleted, Some(0), Some(5)),
            ("new name.txt", moved, FileKind::Renamed, Some(0), Some(0)),
            ("new.txt", None, FileKind::Added, Some(1), Some(0)),
            ("noted.txt", None, FileKind::Added, Some(1), Some(0)),
        ]
    );
    let sums = Sums {
        files: 6,
        added: 4,
        removed: 6,
        uncounted: 0,
    };
    assert_eq!(answer.changes.sums, sums);
    assert_eq!(answer.changes.more, 0);
    assert_eq!(
        (answer.subject, answer.commit, answer.link),
        (None, None, None)
    );
    assert!(text(named(&answer.changes, "changed.txt")).contains("\n-changed.txt\n+changed\n"));
    assert_eq!(
        text(named(&answer.changes, "new.txt")),
        "diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n\
         @@ -0,0 +1 @@\n+new\n"
    );
}

#[tokio::test]
async fn a_rename_that_version_control_has_not_seen_is_a_deleted_and_an_added_file() {
    let fixture = Fixture::new();
    fixture.git("workspace", &["reset", "-q"]);
    let phase = phase_with(&fixture, vec![finished("1", "Add one")]);

    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    let answer = changes(&fixture).task(&asked).await.expect("the changes");

    let kind = |name| {
        let file = named(&answer.changes, name);
        (file.kind, file.old_path.is_some())
    };
    assert_eq!(kind("old name.txt"), (FileKind::Deleted, false));
    assert_eq!(kind("new name.txt"), (FileKind::Added, false));
}

#[tokio::test]
async fn a_workspace_at_the_commit_of_its_task_shows_that_commit() {
    let fixture = Fixture::new();
    fixture.commit("workspace", "Change files");
    fixture.write("workspace/later.txt", "later\n");
    let head = fixture.git("workspace", &["rev-parse", "HEAD"]);
    let tasks = vec![finished("1", "Change files"), finished("2", "Add two")];
    let phase = phase_with(&fixture, tasks);
    let changes = changes(&fixture);

    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    let answer = changes.task(&asked).await.expect("the changes");
    assert_eq!(answer.subject.as_deref(), Some("Change files"));
    assert_eq!(answer.commit.as_deref(), Some(head.trim_end()));
    assert_eq!(answer.link, None);
    assert_eq!(
        names(&answer.changes),
        ["changed.txt", "gone.txt", "new name.txt", "new.txt"]
    );

    let asked = task_of(&phase, &fixture, "2", Some("workspace"));
    let answer = changes.task(&asked).await.expect("the changes");
    assert_eq!(answer.commit, None);
    assert_eq!(names(&answer.changes), ["later.txt"]);
}

#[tokio::test]
async fn a_task_without_a_workspace_is_found_by_the_subject_of_its_commit() {
    let fixture = Fixture::new();
    let phase = with_two_commits(&fixture);

    for workspace in [None, Some("absent")] {
        let asked = task_of(&phase, &fixture, "1", workspace);
        let answer = changes(&fixture).task(&asked).await.expect("the changes");
        let commit = commit_id(&fixture, "phase~");
        assert_eq!(answer.commit.as_deref(), Some(commit.as_str()));
        assert_eq!(answer.link, Some(commit_page(&commit)));
        assert_eq!(names(&answer.changes), ["one.txt"]);
    }
}

#[tokio::test]
async fn of_two_commits_with_one_subject_the_recorded_one_is_the_task_s() {
    let fixture = Fixture::new();
    let mut phase = with_two_commits(&fixture);
    fixture.write("repository/three.txt", "three\n");
    fixture.commit("repository", "Add one");
    phase.phase.commit_url = Some(address(&fixture, "phase"));
    let changes = changes(&fixture);

    let failure = changes.task(&task_of(&phase, &fixture, "1", None)).await;
    let ambiguous = ChangesFailure::NotRecorded(NotRecorded::CommitAmbiguous);
    assert_eq!(failure.expect_err("no commit"), ambiguous);

    phase.phase.tasks[0].commit = Some(commit_id(&fixture, "phase"));
    let answer = changes.task(&task_of(&phase, &fixture, "1", None)).await;
    assert_eq!(names(&answer.expect("the changes").changes), ["three.txt"]);
}

#[tokio::test]
async fn a_subject_that_two_tasks_have_tells_neither_of_them_its_commit() {
    let fixture = Fixture::new();
    let mut phase = with_two_commits(&fixture);
    phase.phase.tasks.push(finished("3", "Add one"));
    let changes = changes(&fixture);
    let ambiguous = ChangesFailure::NotRecorded(NotRecorded::CommitAmbiguous);

    for id in ["1", "3"] {
        let failure = changes.task(&task_of(&phase, &fixture, id, None)).await;
        assert_eq!(failure.expect_err("no commit"), ambiguous);
    }
    let answer = changes.phase(&phase).await.expect("the changes");
    let of: Vec<_> = answer
        .tasks
        .iter()
        .map(|task| task.task.as_deref())
        .collect();
    assert_eq!(of, [None, Some("2")]);

    phase.phase.tasks[0].commit = Some(commit_id(&fixture, "phase~"));
    let answer = changes.task(&task_of(&phase, &fixture, "1", None)).await;
    assert_eq!(names(&answer.expect("the changes").changes), ["one.txt"]);
    let answer = changes.phase(&phase).await.expect("the changes");
    let of: Vec<_> = answer
        .tasks
        .iter()
        .map(|task| task.task.as_deref())
        .collect();
    assert_eq!(of, [Some("1"), Some("2")]);
}

#[tokio::test]
async fn a_private_directory_open_to_others_keeps_only_working_files_from_being_read() {
    let fixture = Fixture::new();
    let mut phase = with_two_commits(&fixture);
    phase.phase.tasks.push(finished("3", "Add three"));
    let add = ["worktree", "add", "-q", "--detach", "../task", "main"];
    fixture.git("repository", &add);
    fixture.write("task/three.txt", "three\n");
    std::fs::create_dir(fixture.path("state/private")).expect("a directory");
    fixture.set_mode("state/private", 0o755);
    let changes = changes(&fixture);

    let asked = task_of(&phase, &fixture, "3", Some("task"));
    let failure = changes.task(&asked).await.expect_err("unread");
    let reason = Some(Unreadable::PrivateDirectoryOpen);
    assert_eq!(
        failure.unavailable(),
        Some(Unavailable::CannotBeRead { reason })
    );

    let asked = task_of(&phase, &fixture, "1", Some("task"));
    let answer = changes.task(&asked).await.expect("the changes");
    assert_eq!(names(&answer.changes), ["one.txt"]);

    phase.phase.in_progress = true;
    phase.phase_workspace = Some(fixture.path("task"));
    let answer = changes.phase(&phase).await.expect("the changes");
    assert_eq!(names(&answer.changes), ["one.txt", "two.txt"]);

    phase.phase.commit_url = None;
    let failure = changes.phase(&phase).await.expect_err("no head");
    let unread = ChangesFailure::CannotBeRead(ReadFailure::PrivateDirectoryOpen);
    assert_eq!(failure, unread);
}

#[tokio::test]
async fn an_open_private_directory_is_told_where_the_commits_give_no_reason_of_their_own() {
    let fixture = Fixture::new();
    let mut phase = with_two_commits(&fixture);
    phase.phase.commit_url = None;
    phase.pull_request_head = CommitId::from_text(&"a".repeat(40));
    let add = ["worktree", "add", "-q", "--detach", "../task", "main"];
    fixture.git("repository", &add);
    std::fs::create_dir(fixture.path("state/private")).expect("a directory");
    fixture.set_mode("state/private", 0o755);

    let asked = task_of(&phase, &fixture, "1", Some("task"));
    let failure = changes(&fixture).task(&asked).await.expect_err("unread");

    let unread = ChangesFailure::CannotBeRead(ReadFailure::PrivateDirectoryOpen);
    assert_eq!(failure, unread);
}

#[tokio::test]
async fn a_commit_that_was_rewritten_is_shown_as_it_is_now() {
    let fixture = Fixture::new();
    let mut phase = with_two_commits(&fixture);
    let old = commit_id(&fixture, "phase");
    phase.phase.tasks[1].commit = Some(old.clone());
    fixture.write("repository/also.txt", "also\n");
    fixture.git("repository", &["add", "-A"]);
    fixture.git("repository", &["commit", "-q", "--amend", "--no-edit"]);
    phase.phase.commit_url = Some(address(&fixture, "phase"));

    let asked = task_of(&phase, &fixture, "2", None);
    let answer = changes(&fixture).task(&asked).await.expect("the changes");
    assert_ne!(answer.commit.as_deref(), Some(old.as_str()));
    assert_eq!(names(&answer.changes), ["also.txt", "two.txt"]);
}

#[tokio::test]
async fn a_commit_that_was_rebased_is_found_by_its_subject() {
    let fixture = Fixture::new();
    let mut phase = with_two_commits(&fixture);
    phase.phase.tasks[0].commit = Some(commit_id(&fixture, "phase~"));
    rebase_phase(&fixture);
    phase.phase.base = Some(commit_id(&fixture, "main"));
    phase.phase.commit_url = Some(address(&fixture, "phase"));
    let changes = changes(&fixture);

    let asked = task_of(&phase, &fixture, "1", Some("absent"));
    let answer = changes.task(&asked).await.expect("the changes");
    assert_eq!(names(&answer.changes), ["one.txt"]);
    let answer = changes.phase(&phase).await.expect("the changes");
    assert_eq!(answer.tasks[0].task.as_deref(), Some("1"));
}

#[tokio::test]
async fn a_workspace_for_a_fix_is_not_taken_for_that_of_the_task() {
    let fixture = Fixture::new();
    let phase = with_two_commits(&fixture);
    for name in ["../task", "../task-fix-1"] {
        fixture.git(
            "repository",
            &["worktree", "add", "-q", "--detach", name, "main"],
        );
    }
    fixture.write("task/of the task.txt", "task\n");
    fixture.write("task-fix-1/of the fix.txt", "fix\n");
    let changes = changes(&fixture);

    let asked = task_of(&phase, &fixture, "1", Some("task"));
    let answer = changes.task(&asked).await.expect("the changes");
    assert_eq!(names(&answer.changes), ["of the task.txt"]);

    let parent = fixture.path("");
    std::fs::rename(parent.join("task"), parent.join("elsewhere")).expect("moved");
    let answer = changes.task(&asked).await.expect("the changes");
    assert_eq!(names(&answer.changes), ["one.txt"]);
}

#[tokio::test]
async fn a_workspace_of_another_repository_is_never_read() {
    let fixture = Fixture::new();
    fixture.git("", &["init", "-q", "other"]);
    fixture.write("other/other.txt", "other\n");
    fixture.commit("other", "Add one");
    let changes = changes(&fixture);

    let alone = phase_with(&fixture, vec![finished("1", "Add one")]);
    let failure = |workspace| {
        let asked = task_of(&alone, &fixture, "1", Some(workspace));
        let changes = changes.clone();
        async move { changes.task(&asked).await.expect_err("no changes") }
    };
    let unread = ChangesFailure::CannotBeRead(ReadFailure::CannotBeRead);
    assert_eq!(failure("other").await, unread);
    let unknown = ChangesFailure::NotRecorded(NotRecorded::NothingKnown);
    assert_eq!(failure("absent").await, unknown);

    let phase = with_two_commits(&fixture);
    let asked = task_of(&phase, &fixture, "1", Some("other"));
    let answer = changes.task(&asked).await.expect("the changes");
    assert_eq!(names(&answer.changes), ["one.txt"]);
}

#[tokio::test]
async fn a_task_that_the_phase_does_not_have_is_not_recorded() {
    let fixture = Fixture::new();
    let phase = phase_with(&fixture, vec![RecordedTask::default()]);
    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    let failure = changes(&fixture).task(&asked).await.expect_err("no task");
    let unknown = ChangesFailure::NotRecorded(NotRecorded::NothingKnown);
    assert_eq!(failure, unknown);
}
