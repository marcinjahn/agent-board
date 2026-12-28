//! A denied file that is gone does not come back under another name.

use std::fs;

use super::*;

const SECRET: &str = "USER=somebody\nPASSWORD=correct horse battery\nHOST=example.com\n";
const UNRELATED: &str = "fn main() {}\n";

/// The task 1, which works in the workspace. `.env` is committed there, and nothing is changed.
fn with_secret(fixture: &Fixture) -> Asked {
    fixture.write("workspace/.env", SECRET);
    fixture.commit("workspace", "Keep a secret");
    working_task(fixture)
}

fn working_task(fixture: &Fixture) -> Asked {
    let phase = phase_with(fixture, vec![finished("1", "Add all")]);
    task_of(&phase, fixture, "1", Some("workspace"))
}

fn remove_secret(fixture: &Fixture) {
    fs::remove_file(fixture.path("workspace/.env")).expect("removed");
}

/// Asserts that `name` is withheld in the list and when it is asked for.
async fn assert_is_withheld(changes: &TaskChanges, asked: &Asked, name: &str) {
    let answer = changes.task(asked).await.expect("the changes");
    let withheld = not_shown(Withheld::DenyList);
    assert_eq!(named(&answer.changes, name).diff, withheld, "{name}");
    let json = serde_json::to_string(&answer).expect("JSON");
    assert!(!json.contains("correct horse"), "{name}");
    let file = changes.file(asked, name.as_bytes()).await;
    assert_eq!(file.expect("the file").diff, withheld, "{name}");
}

#[tokio::test]
async fn a_moved_secret_is_withheld_under_its_new_name() {
    let edited = SECRET.replace("somebody", "nobody") + "PORT=1\n";
    let among_others = format!("changed.txt\none\n{SECRET}two\n");
    for (name, content) in [
        ("plain.txt", SECRET),
        ("plain.txt", edited.as_str()),
        ("directory/plain.txt", SECRET),
        ("directory/plain.txt", edited.as_str()),
        ("changed.txt", among_others.as_str()),
        // It is folded, so only the request for it could show it.
        ("yarn.lock", SECRET),
    ] {
        let fixture = Fixture::new();
        let asked = with_secret(&fixture);
        fs::create_dir(fixture.path("workspace/directory")).expect("a directory");
        remove_secret(&fixture);
        fixture.write(&format!("workspace/{name}"), content);
        let changes = changes(&fixture);

        if name == "yarn.lock" {
            let answer = changes.task(&asked).await.expect("the changes");
            assert_eq!(named(&answer.changes, name).diff, Diff::Folded);
            let file = changes.file(&asked, name.as_bytes()).await;
            let diff = file.expect("the file").diff;
            assert_eq!(diff, not_shown(Withheld::DenyList));
        } else {
            assert_is_withheld(&changes, &asked, name).await;
        }
    }
}

#[tokio::test]
async fn a_secret_that_only_the_index_had_is_withheld_too() {
    let fixture = Fixture::new();
    fixture.write("workspace/.env", SECRET);
    fixture.git("workspace", &["add", ".env"]);
    remove_secret(&fixture);
    fixture.write("workspace/plain.txt", SECRET);

    let asked = working_task(&fixture);
    assert_is_withheld(&changes(&fixture), &asked, "plain.txt").await;
}

#[tokio::test]
async fn an_unrelated_file_beside_a_deleted_secret_is_shown() {
    let fixture = Fixture::new();
    let asked = with_secret(&fixture);
    remove_secret(&fixture);
    fixture.write("workspace/other.txt", UNRELATED);
    fixture.write("workspace/second.txt", "another line\n");
    let changes = changes(&fixture);

    let answer = changes.task(&asked).await.expect("the changes");
    let secret = named(&answer.changes, ".env");
    assert_eq!(secret.kind, FileKind::Deleted);
    assert_eq!(secret.diff, not_shown(Withheld::DenyList));
    for name in ["other.txt", "second.txt"] {
        text(named(&answer.changes, name));
        let file = changes.file(&asked, name.as_bytes()).await;
        text(&file.expect("the file"));
    }
}

#[tokio::test]
async fn nothing_is_shown_while_a_deleted_secret_cannot_be_compared() {
    let fixture = Fixture::new();
    let asked = with_secret(&fixture);
    remove_secret(&fixture);
    fixture.write("workspace/other.txt", UNRELATED);
    for limits in [
        Limits {
            gone_files: 0,
            ..Limits::default()
        },
        Limits {
            gone_bytes: SECRET.len() as u64 - 1,
            ..Limits::default()
        },
    ] {
        let changes = changes_within(&fixture, limits);
        assert_is_withheld(&changes, &asked, "other.txt").await;
    }

    let at_the_limit = Limits {
        gone_files: 1,
        gone_bytes: SECRET.len() as u64,
        ..Limits::default()
    };
    let changes = changes_within(&fixture, at_the_limit);
    let answer = changes.task(&asked).await.expect("the changes");
    text(named(&answer.changes, "other.txt"));
}

#[tokio::test]
async fn nothing_is_shown_beside_a_deleted_secret_that_a_filter_transforms() {
    let fixture = Fixture::new();
    fixture.write("workspace/.gitattributes", ".env filter=crypt\n");
    let asked = with_secret(&fixture);
    remove_secret(&fixture);
    fixture.write("workspace/other.txt", UNRELATED);

    assert_is_withheld(&changes(&fixture), &asked, "other.txt").await;
}

#[tokio::test]
async fn a_secret_that_came_and_moved_within_a_phase_is_withheld() {
    let fixture = Fixture::new();
    fixture.git("repository", &["switch", "-q", "-c", "phase"]);
    fixture.write("repository/.env", SECRET);
    fixture.commit("repository", "Add one");
    fs::remove_file(fixture.path("repository/.env")).expect("removed");
    let edited = SECRET.replace("somebody", "nobody");
    fixture.write("repository/plain.txt", &edited);
    fixture.write("repository/other.txt", UNRELATED);
    fixture.commit("repository", "Add two");
    let tasks = vec![finished("1", "Add one"), finished("2", "Add two")];
    let mut asked = phase_with(&fixture, tasks);
    asked.phase.base = Some(commit_id(&fixture, "main"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    let changes = changes(&fixture);

    let answer = changes.phase(&asked).await.expect("the changes");
    assert_eq!(names(&answer.changes), ["other.txt", "plain.txt"]);
    let withheld = not_shown(Withheld::DenyList);
    assert_eq!(named(&answer.changes, "plain.txt").diff, withheld);
    text(named(&answer.changes, "other.txt"));
    let file = changes.file(&asked, b"plain.txt").await;
    assert_eq!(file.expect("the file").diff, withheld);
    text(&changes.file(&asked, b"other.txt").await.expect("the file"));

    let of_task = task_of(&asked, &fixture, "2", None);
    assert_is_withheld(&changes, &of_task, "plain.txt").await;
}
