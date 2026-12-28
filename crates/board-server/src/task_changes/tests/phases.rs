use board_core::task_changes::NotRecorded;

use super::super::ChangesFailure;
use super::super::answer::PhaseAnswer;
use super::*;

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
