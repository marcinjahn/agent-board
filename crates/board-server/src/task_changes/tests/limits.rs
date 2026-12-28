use serde::Serialize;

use super::super::listing::{MAX_DIFF_BYTES, MAX_DIFF_LINES};
use super::*;

/// The branch `phase` with one commit, of the task 1, that adds `files`.
fn with_files(fixture: &Fixture, files: impl IntoIterator<Item = (String, String)>) -> Asked {
    fixture.git("repository", &["switch", "-q", "-c", "phase"]);
    for (name, content) in files {
        fixture.write(&format!("repository/{name}"), &content);
    }
    fixture.commit("repository", "Add all");
    let mut asked = phase_with(fixture, vec![finished("1", "Add all")]);
    asked.phase.base = Some(commit_id(fixture, "main"));
    asked.phase.commit_url = Some(address(fixture, "phase"));
    asked
}

fn length(answer: &impl Serialize) -> usize {
    serde_json::to_vec(answer).expect("JSON").len()
}

#[test]
fn an_answer_has_these_limits() {
    let limits = Limits {
        answer_bytes: 1_000_000,
        files: 2_000,
        diff_calls: 200,
        new_files: 2_000,
        new_bytes: 16 * 1_024 * 1_024,
        commits: 200,
        gone_files: 50,
        gone_bytes: 1_024 * 1_024,
    };
    assert_eq!(Limits::default(), limits);
    assert_eq!((MAX_DIFF_LINES, MAX_DIFF_BYTES), (2_000, 200_000));
}

#[tokio::test]
async fn a_diff_is_shown_up_to_its_limit_of_lines() {
    let limit = usize::try_from(MAX_DIFF_LINES).expect("a small number");
    let (at, over) = ("a\n".repeat(limit), "a\n".repeat(limit + 1));
    let fixture = Fixture::new();
    fixture.write("workspace/at.txt", &at);
    fixture.write("workspace/over.txt", &over);
    let files = [("at.txt", at), ("over.txt", over)];
    let phase = with_files(&fixture, files.map(|(name, text)| (name.to_owned(), text)));

    for workspace in [None, Some("workspace")] {
        let asked = task_of(&phase, &fixture, "1", workspace);
        let changes = changes(&fixture);
        let answer = changes.task(&asked).await.expect("the changes");
        text(named(&answer.changes, "at.txt"));
        let over = named(&answer.changes, "over.txt");
        assert_eq!(over.diff, Diff::TooLarge);
        assert_eq!(over.added, Some(MAX_DIFF_LINES + 1));
        let file = changes.file(&asked, b"over.txt").await.expect("the file");
        assert_eq!(file.diff, Diff::TooLarge);
    }
}

#[tokio::test]
async fn a_diff_is_shown_up_to_its_limit_of_bytes() {
    // A new file's diff has a header of fixed length around its content.
    let header = 200;
    let wide = |length| "a".repeat(length);
    let fixture = Fixture::new();
    let names = ["below.txt", "over.txt"];
    let texts = [wide(MAX_DIFF_BYTES - 2 * header), wide(MAX_DIFF_BYTES + 1)];
    for (name, text) in names.iter().zip(&texts) {
        fixture.write(&format!("workspace/{name}"), text);
    }
    let phase = with_files(&fixture, names.map(str::to_owned).into_iter().zip(texts));

    for workspace in [None, Some("workspace")] {
        let asked = task_of(&phase, &fixture, "1", workspace);
        let answer = changes(&fixture).task(&asked).await.expect("the changes");
        text(named(&answer.changes, "below.txt"));
        let over = named(&answer.changes, "over.txt");
        assert_eq!((&over.diff, over.added), (&Diff::TooLarge, Some(1)));
    }
}

#[tokio::test]
async fn diffs_beyond_the_bound_of_the_answer_are_fetched_when_asked() {
    let fixture = Fixture::new();
    let text_of_file = format!("{}\n", "a".repeat(99)).repeat(10);
    let files = (0..8).map(|number| (format!("{number}.txt"), text_of_file.clone()));
    let phase = with_files(&fixture, files);
    let asked = task_of(&phase, &fixture, "1", None);
    let within = |answer_bytes| {
        let limits = Limits {
            answer_bytes,
            ..Limits::default()
        };
        changes_within(&fixture, limits)
    };

    let answer = within(5_000).task(&asked).await.expect("the changes");
    assert!(length(&answer) <= 5_000);
    text(named(&answer.changes, "0.txt"));
    assert_eq!(named(&answer.changes, "7.txt").diff, Diff::OnRequest);
    let file = within(5_000).file(&asked, b"7.txt").await;
    text(&file.expect("the file"));
    let file = within(1_000).file(&asked, b"7.txt").await;
    assert_eq!(file.expect("the file").diff, Diff::TooLarge);
}

#[tokio::test]
async fn diffs_beyond_the_limit_of_calls_are_fetched_when_asked() {
    let fixture = Fixture::new();
    let files = (0..4).map(|number| (format!("{number}.txt"), format!("{number}\n")));
    let phase = with_files(&fixture, files);
    let asked = task_of(&phase, &fixture, "1", None);
    let limits = Limits {
        diff_calls: 2,
        ..Limits::default()
    };
    let changes = changes_within(&fixture, limits);

    let answer = changes.task(&asked).await.expect("the changes");
    for name in ["0.txt", "1.txt"] {
        text(named(&answer.changes, name));
    }
    for name in ["2.txt", "3.txt"] {
        assert_eq!(named(&answer.changes, name).diff, Diff::OnRequest);
        let file = changes.file(&asked, name.as_bytes()).await;
        text(&file.expect("the file"));
    }
}

#[tokio::test]
async fn new_files_beyond_the_limits_are_read_when_asked_for() {
    let fixture = Fixture::new();
    fixture.write("workspace/a.txt", "a\n");
    fixture.write("workspace/b.txt", "b\n");
    let phase = phase_with(&fixture, vec![finished("1", "Add all")]);
    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    for limits in [
        Limits {
            new_files: 2,
            ..Limits::default()
        },
        // The first file leaves a byte of it, and the second one is read whole.
        Limits {
            new_bytes: 3,
            ..Limits::default()
        },
    ] {
        let changes = changes_within(&fixture, limits);
        let answer = changes.task(&asked).await.expect("the changes");
        for name in ["a.txt", "b.txt"] {
            text(named(&answer.changes, name));
        }
        let beyond = named(&answer.changes, "new.txt");
        assert_eq!(beyond.diff, not_shown(Withheld::NotRead));
        assert_eq!(beyond.added, None);
        let file = changes.file(&asked, b"new.txt").await;
        text(&file.expect("the file"));
    }
}

#[tokio::test]
async fn a_list_has_a_limit_and_sums_have_none() {
    let fixture = Fixture::new();
    let files = (0..4).map(|number| (format!("{number}.txt"), format!("{number}\n")));
    let phase = with_files(&fixture, files);
    let asked = task_of(&phase, &fixture, "1", None);
    let limits = Limits {
        files: 3,
        ..Limits::default()
    };
    let changes = changes_within(&fixture, limits);

    let answer = changes.task(&asked).await.expect("the changes");
    assert_eq!(names(&answer.changes), ["0.txt", "1.txt", "2.txt"]);
    assert_eq!(answer.changes.more, 1);
    let sums = answer.changes.sums;
    assert_eq!((sums.files, sums.added), (4, 4));
    let file = changes.file(&asked, b"3.txt").await;
    text(&file.expect("the file"));
}

#[tokio::test]
async fn lists_that_pass_the_bound_of_the_answer_are_cut() {
    let fixture = Fixture::new();
    let long = "n".repeat(240);
    let files = (10..30).map(|number| (format!("{long}{number}"), String::new()));
    let asked = with_files(&fixture, files);
    // One list of the 20 files has more than 6,000 bytes, and two have more than 12,000.
    let limits = Limits {
        answer_bytes: 10_000,
        ..Limits::default()
    };

    let answer = changes_within(&fixture, limits).phase(&asked).await;
    let answer = answer.expect("the changes");
    assert!(length(&answer) <= 10_000);
    assert_eq!(answer.changes.files.len(), 20);
    let of_task = &answer.tasks[0].changes;
    assert!(of_task.more > 0);
    assert_eq!(of_task.files.len() + of_task.more, 20);
    assert_eq!(of_task.sums.files, 20);
}
