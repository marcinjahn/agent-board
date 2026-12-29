use board_core::task_changes::{BranchName, NotRecorded};

use super::super::ChangesFailure;
use super::super::answer::PhaseAnswer;
use super::*;
use crate::repository_reads::ObjectId;

const PULL_REQUEST: &str = "https://github.com/owner/repo/pull/1";

/// Three commits on the branch `phase`, each of its own task, on top of `main`. Neither a base nor
/// a head is recorded.
fn with_three_commits(fixture: &Fixture) -> Asked {
    fixture.git("repository", &["switch", "-q", "-c", "phase"]);
    let mut tasks = Vec::new();
    for (id, name) in [("1", "one"), ("2", "two"), ("3", "three")] {
        let subject = format!("Add {name}");
        fixture.write(&format!("repository/{name}.txt"), &format!("{name}\n"));
        fixture.commit("repository", &subject);
        tasks.push(finished(id, &subject));
    }
    phase_with(fixture, tasks)
}

fn assert_is_whole(answer: &PhaseAnswer) {
    assert_eq!(answer.subject, "Add three");
    assert_eq!(names(&answer.changes), ["one.txt", "three.txt", "two.txt"]);
    let tasks: Vec<_> = answer
        .tasks
        .iter()
        .map(|task| (task.task.as_deref(), names(&task.changes)))
        .collect();
    assert_eq!(
        tasks,
        [
            (Some("1"), vec!["one.txt"]),
            (Some("2"), vec!["two.txt"]),
            (Some("3"), vec!["three.txt"]),
        ]
    );
}

async fn failure(fixture: &Fixture, asked: &Asked) -> ChangesFailure {
    let answer = changes(fixture).phase(asked).await;
    answer.expect_err("no changes")
}

#[tokio::test]
async fn a_phase_is_read_up_to_its_recorded_commit() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    let (base, head) = (commit_id(&fixture, "main"), commit_id(&fixture, "phase"));
    asked.phase.base = Some(base.clone());
    asked.phase.commit_url = Some(address(&fixture, "phase"));

    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    assert_is_whole(&answer);
    text(named(&answer.changes, "one.txt"));
    let compare = format!("https://github.com/owner/repo/compare/{base}...{head}");
    assert_eq!(answer.link, Some(compare));
    assert_eq!(answer.tasks[2].link, Some(commit_page(&head)));
    for task in &answer.tasks {
        assert_eq!(task.changes.files[0].diff, Diff::OnRequest);
    }
}

#[tokio::test]
async fn a_phase_is_read_up_to_the_head_of_its_pull_request() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.pr_url = Some(PULL_REQUEST.to_owned());
    asked.pull_request_head = Some(commit_id(&fixture, "phase"));

    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    assert_is_whole(&answer);
    assert!(answer.link.is_some());

    let unheld = commit_page(&CommitId::from_text(&"a".repeat(40)).expect("an id"));
    asked.phase.commit_url = CommitAddress::from_url(&unheld);
    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    assert_is_whole(&answer);
}

#[tokio::test]
async fn a_phase_in_work_is_read_up_to_the_head_of_its_workspace() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    let add = [
        "worktree",
        "add",
        "-q",
        "--detach",
        "../of the phase",
        "phase",
    ];
    fixture.git("repository", &add);
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.pr_url = Some(PULL_REQUEST.to_owned());
    asked.phase_workspace = Some(fixture.path("of the phase"));
    let unknown = ChangesFailure::NotRecorded(NotRecorded::NothingKnown);
    assert_eq!(failure(&fixture, &asked).await, unknown);

    asked.phase.in_progress = true;
    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    assert_is_whole(&answer);
    assert_eq!(answer.link, None);
    assert!(answer.tasks.iter().all(|task| task.link.is_none()));
}

/// The three commits of [`with_three_commits`], recorded as pushed to the branch `phase` and then
/// rebased, which the plan does not tell.
struct Rebased {
    asked: Asked,
    recorded: CommitId,
    head: CommitId,
    base: CommitId,
}

fn rebased(fixture: &Fixture) -> Rebased {
    let mut asked = with_three_commits(fixture);
    let recorded = commit_id(fixture, "phase");
    asked.phase.base = Some(commit_id(fixture, "main"));
    asked.phase.commit_url = Some(address(fixture, "phase"));
    asked.phase.branch = BranchName::from_text("phase");
    rebase_phase(fixture);
    set_remote_head(fixture, "main");
    Rebased {
        asked,
        recorded,
        head: commit_id(fixture, "phase"),
        base: commit_id(fixture, "main"),
    }
}

/// The phase is worked on in a workspace at `revision`.
fn add_phase_workspace(fixture: &Fixture, asked: &mut Asked, revision: &str) {
    let add = ["worktree", "add", "-q", "--detach", "../of the phase"];
    fixture.git("repository", &[&add[..], &[revision]].concat());
    asked.phase.in_progress = true;
    asked.phase_workspace = Some(fixture.path("of the phase"));
}

/// The pages of the comparison and of the last commit, and the task that the latter is of.
async fn links_and_task(
    fixture: &Fixture,
    asked: &Asked,
) -> (Option<String>, Option<String>, Option<String>) {
    let answer = changes(fixture).phase(asked).await.expect("the changes");
    assert_is_whole(&answer);
    let last = answer.tasks.last().expect("a commit");
    (answer.link.clone(), last.link.clone(), last.task.clone())
}

#[tokio::test]
async fn a_rebased_phase_is_read_from_the_branch_it_was_pushed_to() {
    let fixture = Fixture::new();
    let Rebased {
        asked,
        recorded,
        head,
        base,
    } = rebased(&fixture);
    let third = Some("3".to_owned());

    let (_, link, _) = links_and_task(&fixture, &asked).await;
    assert_eq!(link, Some(commit_page(&recorded)));

    set_remote_branch(&fixture, "phase", "phase");
    let links = (
        Some(compare_page(&base, &head)),
        Some(commit_page(&head)),
        third,
    );
    assert_eq!(links_and_task(&fixture, &asked).await, links);
    let of_task = task_of(&asked, &fixture, "3", None);
    let answer = changes(&fixture).task(&of_task).await.expect("the changes");
    assert_eq!(answer.link, Some(commit_page(&head)));
    assert_eq!(names(&answer.changes), ["three.txt"]);
}

#[tokio::test]
async fn a_rebased_phase_is_read_from_its_workspace_with_pages_once_it_is_pushed() {
    let fixture = Fixture::new();
    let Rebased {
        mut asked,
        head,
        base,
        ..
    } = rebased(&fixture);
    add_phase_workspace(&fixture, &mut asked, "phase");
    let third = Some("3".to_owned());

    assert_eq!(
        links_and_task(&fixture, &asked).await,
        (None, None, third.clone())
    );
    let of_task = task_of(&asked, &fixture, "3", None);
    let answer = changes(&fixture).task(&of_task).await.expect("the changes");
    assert_eq!(answer.commit.as_deref(), Some(head.as_str()));
    assert_eq!(answer.link, None);

    set_remote_branch(&fixture, "phase", "phase");
    let links = (
        Some(compare_page(&base, &head)),
        Some(commit_page(&head)),
        third,
    );
    assert_eq!(links_and_task(&fixture, &asked).await, links);
}

#[tokio::test]
async fn a_rebased_head_without_all_of_the_pushed_work_is_not_taken() {
    let fixture = Fixture::new();
    let Rebased {
        asked, recorded, ..
    } = rebased(&fixture);
    // On the recorded base, so that only what it lacks speaks against it.
    let onto = ["rebase", "-q", "--onto", "main~", "phase~2", "phase"];
    fixture.git("repository", &onto);
    set_remote_branch(&fixture, "phase", "phase");

    let (_, link, _) = links_and_task(&fixture, &asked).await;

    assert_eq!(link, Some(commit_page(&recorded)));
}

#[tokio::test]
async fn the_pushed_branch_is_read_where_the_rewrite_in_the_workspace_lacks_work() {
    let fixture = Fixture::new();
    let Rebased {
        mut asked, head, ..
    } = rebased(&fixture);
    set_remote_branch(&fixture, "phase", "phase");
    add_phase_workspace(&fixture, &mut asked, "phase");
    let without_the_first = ["rebase", "-q", "--onto", "main", "HEAD~2"];
    fixture.git("of the phase", &without_the_first);

    let (_, link, _) = links_and_task(&fixture, &asked).await;

    assert_eq!(link, Some(commit_page(&head)));
}

#[tokio::test]
async fn a_rebased_head_with_a_commit_of_nobody_is_not_taken() {
    let fixture = Fixture::new();
    let Rebased {
        mut asked,
        recorded,
        ..
    } = rebased(&fixture);
    fixture.write("repository/other.txt", "other\n");
    fixture.commit("repository", "Something else");
    add_phase_workspace(&fixture, &mut asked, "phase");

    let (_, link, _) = links_and_task(&fixture, &asked).await;

    assert_eq!(link, Some(commit_page(&recorded)));
}

#[tokio::test]
async fn a_workspace_that_did_not_rewrite_the_pushed_commits_leaves_them_as_they_are() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    let head = commit_id(&fixture, "phase");
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    asked.phase.tasks.push(RecordedTask {
        completed_implementation: false,
        ..finished("4", "Add four")
    });
    add_phase_workspace(&fixture, &mut asked, "main");
    let pushed = (Some("3".to_owned()), Some(commit_page(&head)));
    let shown = async |fixture: &Fixture, asked: &Asked| {
        let (_, link, task) = links_and_task(fixture, asked).await;
        (task, link)
    };

    // At the base with an empty commit, as one that only coordinates the work is.
    let empty = [
        "commit",
        "-q",
        "--allow-empty",
        "--allow-empty-message",
        "-m",
        "",
    ];
    fixture.git("of the phase", &empty);
    assert_eq!(shown(&fixture, &asked).await, pushed);

    let behind = fixture.id("phase~");
    let checkout = ["checkout", "-q", "--detach", behind.as_str()];
    fixture.git("of the phase", &checkout);
    assert_eq!(shown(&fixture, &asked).await, pushed);

    let checkout = ["checkout", "-q", "--detach", head.as_str()];
    fixture.git("of the phase", &checkout);
    fixture.write("of the phase/four.txt", "four\n");
    fixture.commit("of the phase", "Add four");
    assert_eq!(shown(&fixture, &asked).await, pushed);
}

#[tokio::test]
async fn an_earlier_commit_in_the_workspace_does_not_stand_in_for_a_pushed_head() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.base = Some(commit_id(&fixture, "main"));
    fixture.write("repository/other.txt", "other\n");
    fixture.commit("repository", "Something else");
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    add_phase_workspace(&fixture, &mut asked, "phase~");

    let no_fit = ChangesFailure::NotRecorded(NotRecorded::BaseDoesNotFit);
    assert_eq!(failure(&fixture, &asked).await, no_fit);
}

/// Rebases the three commits of [`with_three_commits`] and records the new base and head, and gives
/// back the head that they were rebased from.
fn rebase_and_record(fixture: &Fixture, asked: &mut Asked) -> ObjectId {
    let left = fixture.id("phase");
    rebase_phase(fixture);
    set_remote_head(fixture, "main");
    asked.phase.base = Some(commit_id(fixture, "main"));
    asked.phase.commit_url = Some(address(fixture, "phase"));
    left
}

/// That the phase is told as it ends at `head`, with the page of that commit.
async fn assert_ends_at(fixture: &Fixture, asked: &Asked, head: &CommitId) {
    let (compare, last, _) = links_and_task(fixture, asked).await;
    let base = asked.phase.base.as_ref().expect("a recorded base");
    assert_eq!(compare, Some(compare_page(base, head)));
    assert_eq!(last, Some(commit_page(head)));
}

#[tokio::test]
async fn a_workspace_left_at_an_older_head_does_not_stand_in_for_the_recorded_one() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    add_phase_workspace(&fixture, &mut asked, "phase");
    rebase_and_record(&fixture, &mut asked);

    assert_ends_at(&fixture, &asked, &commit_id(&fixture, "phase")).await;
}

#[tokio::test]
async fn a_branch_of_the_remote_left_at_an_older_head_does_not_stand_in_for_the_recorded_one() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.branch = BranchName::from_text("phase");
    let left = rebase_and_record(&fixture, &mut asked);
    set_remote_branch(&fixture, "phase", left.as_str());

    let (compare, _, _) = links_and_task(&fixture, &asked).await;

    let base = asked.phase.base.as_ref().expect("a recorded base");
    let head = commit_id(&fixture, "phase");
    assert_eq!(compare, Some(compare_page(base, &head)));
}

#[tokio::test]
async fn a_fix_pushed_from_elsewhere_is_shown_while_the_phase_workspace_is_behind() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.branch = BranchName::from_text("phase");
    add_phase_workspace(&fixture, &mut asked, "phase");
    rebase_phase(&fixture);
    set_remote_head(&fixture, "main");
    fixture.write("repository/three.txt", "three\nfixed\n");
    fixture.git(
        "repository",
        &["commit", "-q", "-a", "--amend", "--no-edit"],
    );
    set_remote_branch(&fixture, "phase", "phase");
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    let head = commit_id(&fixture, "phase");

    assert_ends_at(&fixture, &asked, &head).await;
    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    assert!(text(named(&answer.changes, "three.txt")).contains("+fixed"));
    let of_task = task_of(&asked, &fixture, "3", None);
    let answer = changes(&fixture).task(&of_task).await.expect("the changes");
    assert_eq!(answer.commit.as_deref(), Some(head.as_str()));
    assert!(text(named(&answer.changes, "three.txt")).contains("+fixed"));
}

#[tokio::test]
async fn of_two_heads_committed_at_the_same_time_the_recorded_one_is_shown() {
    const TIME: u64 = 1_800_000_000;
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    let amend = ["commit", "-q", "-a", "--amend", "--no-edit"];
    fixture.git_at("repository", &amend, TIME);
    let recorded = commit_id(&fixture, "phase");
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    add_phase_workspace(&fixture, &mut asked, "phase");
    fixture.write("of the phase/three.txt", "three, rewritten\n");
    fixture.git_at("of the phase", &amend, TIME);

    let (_, last, _) = links_and_task(&fixture, &asked).await;

    assert_eq!(last, Some(commit_page(&recorded)));
}

#[tokio::test]
async fn without_a_head_of_the_remote_its_likely_default_branch_tells_the_base() {
    // The recorded branch of the phase, and the branches of the remote.
    let cases: [(&str, &[(&str, &str)]); 5] = [
        ("release", &[("release", "main")]),
        ("phase", &[("phase", "phase"), ("main", "main")]),
        ("phase", &[("phase", "phase~"), ("main", "main")]),
        ("gone", &[("main", "main")]),
        ("gone", &[("master", "main")]),
    ];
    for (recorded, branches) in cases {
        for is_head_broken in [false, true] {
            let fixture = Fixture::new();
            let mut asked = with_three_commits(&fixture);
            asked.phase.commit_url = Some(address(&fixture, "phase"));
            asked.phase.branch = BranchName::from_text(recorded);
            for (name, revision) in branches {
                set_remote_branch(&fixture, name, revision);
            }
            if is_head_broken {
                let head = "refs/remotes/origin/HEAD";
                let gone = "refs/remotes/origin/nowhere";
                fixture.git("repository", &["symbolic-ref", head, gone]);
            }

            let answer = changes(&fixture).phase(&asked).await;
            assert_is_whole(&answer.expect("the changes"));
            let of_task = task_of(&asked, &fixture, "1", None);
            let answer = changes(&fixture).task(&of_task).await;
            assert_eq!(names(&answer.expect("the changes").changes), ["one.txt"]);
        }
    }
}

#[tokio::test]
async fn without_any_default_branch_of_the_remote_the_base_is_not_recorded() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    set_remote_branch(&fixture, "develop", "main");

    let no_base = ChangesFailure::NotRecorded(NotRecorded::BaseNotRecorded);
    assert_eq!(failure(&fixture, &asked).await, no_base);
    let of_task = task_of(&asked, &fixture, "1", None);
    let answer = changes(&fixture).task(&of_task).await;
    assert_eq!(answer.expect_err("no commit"), no_base);
}

#[tokio::test]
async fn a_head_that_the_repository_does_not_hold_cannot_be_read() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.pull_request_head = CommitId::from_text(&"a".repeat(40));
    let failure = failure(&fixture, &asked).await;
    assert!(
        matches!(failure, ChangesFailure::CannotBeRead(_)),
        "{failure}"
    );
}

#[tokio::test]
async fn a_base_that_does_not_fit_is_replaced_by_where_the_phase_left_the_default_branch() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    asked.phase.base = Some(commit_id(&fixture, "main~"));
    let unfit = ChangesFailure::NotRecorded(NotRecorded::BaseDoesNotFit);
    assert_eq!(failure(&fixture, &asked).await, unfit);

    set_remote_head(&fixture, "main");
    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    assert_is_whole(&answer);
}

#[tokio::test]
async fn a_base_with_too_many_commits_after_it_does_not_fit() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    let with_most = |commits| {
        let limits = Limits {
            commits,
            ..Limits::default()
        };
        changes_within(&fixture, limits)
    };

    let answer = with_most(3).phase(&asked).await.expect("the changes");
    assert_is_whole(&answer);
    let unfit = ChangesFailure::NotRecorded(NotRecorded::BaseDoesNotFit);
    let failure = with_most(2).phase(&asked).await;
    assert_eq!(failure.expect_err("too many"), unfit);
}

#[tokio::test]
async fn without_a_recorded_base_the_default_branch_of_the_remote_tells_it() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    // A check that is done leaves no commit.
    asked.phase.tasks.push(RecordedTask {
        completed_implementation: false,
        ..finished("4", "Check it")
    });
    let no_base = ChangesFailure::NotRecorded(NotRecorded::BaseNotRecorded);
    assert_eq!(failure(&fixture, &asked).await, no_base);

    set_remote_head(&fixture, "main");
    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    assert_is_whole(&answer);

    asked.phase.tasks.push(finished("5", "Add five"));
    assert_eq!(failure(&fixture, &asked).await, no_base);
}

#[tokio::test]
async fn a_phase_on_the_default_branch_is_told_only_from_a_recorded_base() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    set_remote_head(&fixture, "phase");
    let no_base = ChangesFailure::NotRecorded(NotRecorded::BaseNotRecorded);
    assert_eq!(failure(&fixture, &asked).await, no_base);

    asked.phase.base = Some(commit_id(&fixture, "main"));
    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    assert_is_whole(&answer);
}

#[tokio::test]
async fn a_range_with_a_commit_of_nobody_is_not_told() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    fixture.write("repository/other.txt", "other\n");
    fixture.commit("repository", "Something else");
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    set_remote_head(&fixture, "main");
    let unfit = ChangesFailure::NotRecorded(NotRecorded::BaseDoesNotFit);
    assert_eq!(failure(&fixture, &asked).await, unfit);
}

#[tokio::test]
async fn a_commit_with_a_conflict_is_told_without_files() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    std::fs::create_dir(fixture.path("repository/.jjconflict-side-0")).expect("a directory");
    fixture.write("repository/.jjconflict-side-0/one.txt", "one\n");
    fixture.commit("repository", "Add four");
    asked.phase.tasks.push(finished("4", "Add four"));
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    assert_eq!(failure(&fixture, &asked).await, ChangesFailure::HasConflict);

    let changes = changes(&fixture);
    let of_task = changes.task(&task_of(&asked, &fixture, "4", None)).await;
    assert_eq!(
        of_task.expect_err("a conflict"),
        ChangesFailure::HasConflict
    );
    let of_task = changes.task(&task_of(&asked, &fixture, "1", None)).await;
    assert_eq!(names(&of_task.expect("the changes").changes), ["one.txt"]);
}

#[tokio::test]
async fn a_phase_needs_a_repository() {
    let fixture = Fixture::new();
    let mut asked = with_three_commits(&fixture);
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    let home = fixture.path("home");
    asked.phase.repository = Some(home.to_str().expect("text").to_owned());
    let unread = failure(&fixture, &asked).await;
    assert!(
        matches!(unread, ChangesFailure::CannotBeRead(_)),
        "{unread}"
    );

    asked.phase.repository = None;
    let unknown = ChangesFailure::NotRecorded(NotRecorded::NothingKnown);
    assert_eq!(failure(&fixture, &asked).await, unknown);
}
