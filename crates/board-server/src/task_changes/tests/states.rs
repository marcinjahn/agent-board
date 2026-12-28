use std::fs;
use std::os::unix::fs::symlink;

use super::super::ChangesFailure;
use super::*;
use crate::repository_reads::ReadSettings;

/// Runs the real `git`, and writes down with what.
const RECORDER: &str = "printf '%s\\n' \"$*\" >> \"${0%/*}/marks/calls\"\nexec git \"$@\"";

/// `TaskChanges` whose calls of `git` are written down.
fn recorded_changes(fixture: &Fixture) -> TaskChanges {
    let settings = ReadSettings {
        program: fixture.script("recorder", RECORDER).into(),
        ..fixture.settings()
    };
    TaskChanges::new(RepositoryReads::open(settings), DenyList::default())
}

fn calls(fixture: &Fixture) -> Vec<String> {
    let calls = fs::read_to_string(fixture.path("marks/calls")).expect("calls");
    calls.lines().map(str::to_owned).collect()
}

/// The branch `phase` with one commit, "Add all", of the task 1. `before` prepares `main`, and
/// `change` makes the files of the commit.
fn with_commit(fixture: &Fixture, before: impl FnOnce(), change: impl FnOnce()) -> Asked {
    before();
    fixture.git("repository", &["add", "-A"]);
    fixture.git(
        "repository",
        &["commit", "-q", "--allow-empty", "-m", "before"],
    );
    fixture.git("repository", &["switch", "-q", "-c", "phase"]);
    change();
    fixture.commit("repository", "Add all");
    let mut asked = phase_with(fixture, vec![finished("1", "Add all")]);
    asked.phase.base = Some(commit_id(fixture, "main"));
    asked.phase.commit_url = Some(address(fixture, "phase"));
    asked
}

#[tokio::test]
async fn a_denied_file_has_counts_and_never_a_diff() {
    let fixture = Fixture::new();
    let asked = with_commit(
        &fixture,
        || fixture.write("repository/old.pem", "one\ntwo\nthree\n"),
        || {
            fixture.write("repository/.env", "NAME=value\n");
            fixture.write("repository/plain.txt", "plain\n");
            fixture.git("repository", &["mv", "old.pem", "moved.txt"]);
        },
    );
    let changes = recorded_changes(&fixture);
    let of_task = task_of(&asked, &fixture, "1", None);

    for list in [
        changes.phase(&asked).await.expect("the changes").changes,
        changes.task(&of_task).await.expect("the changes").changes,
    ] {
        let denied = named(&list, ".env");
        assert_eq!((denied.kind, denied.added), (FileKind::Added, Some(1)));
        assert_eq!(denied.diff, not_shown(Withheld::DenyList));
        let moved = named(&list, "moved.txt");
        assert_eq!(moved.kind, FileKind::Renamed);
        assert_eq!(moved.old_path.as_deref(), Some("old.pem"));
        assert_eq!(moved.diff, not_shown(Withheld::DenyList));
        text(named(&list, "plain.txt"));
    }

    for asked in [&asked, &of_task] {
        for name in [".env", "moved.txt"] {
            let file = changes.file(asked, name.as_bytes()).await;
            let diff = file.expect("the file").diff;
            assert_eq!(diff, not_shown(Withheld::DenyList));
        }
        let by_old_name = changes.file(asked, b"old.pem").await;
        let failure = by_old_name.expect_err("no such file");
        assert_eq!(failure, ChangesFailure::NotInList);
    }

    let calls = calls(&fixture);
    let patches: Vec<_> = calls
        .iter()
        .filter(|call| call.contains(" --patch "))
        .collect();
    assert!(patches.iter().any(|call| call.ends_with(" plain.txt")));
    for call in patches {
        assert!(
            [".env", "old.pem", "moved.txt"]
                .iter()
                .all(|name| !call.contains(name)),
            "{call}"
        );
    }
}

#[tokio::test]
async fn a_path_that_is_not_in_the_list_never_reaches_git() {
    let fixture = Fixture::new();
    let asked = with_commit(
        &fixture,
        || (),
        || fixture.write("repository/plain.txt", "plain\n"),
    );
    let changes = recorded_changes(&fixture);
    let outside = fixture.path("home/outside.txt");
    let outside = outside.to_str().expect("text");
    let paths = [
        "changed.txt",
        "../home/outside.txt",
        outside,
        "./plain.txt",
        "plain.txt/",
        ":(glob)**",
        "",
    ];
    for path in paths {
        let file = changes.file(&asked, path.as_bytes()).await;
        let failure = file.expect_err("no such file");
        assert_eq!(failure, ChangesFailure::NotInList, "{path}");
    }
    for call in calls(&fixture) {
        assert!(
            paths
                .iter()
                .filter(|path| !path.is_empty())
                .all(|path| !call.contains(path)),
            "{call}"
        );
    }
}

#[tokio::test]
async fn a_file_of_the_phase_is_no_file_of_another_task() {
    let fixture = Fixture::new();
    let mut asked = with_commit(
        &fixture,
        || (),
        || fixture.write("repository/one.txt", "one\n"),
    );
    fixture.write("repository/two.txt", "two\n");
    fixture.commit("repository", "Add two");
    asked.phase.tasks.push(finished("2", "Add two"));
    asked.phase.commit_url = Some(address(&fixture, "phase"));
    let changes = changes(&fixture);

    let file = changes.file(&asked, b"two.txt").await.expect("the file");
    assert!(text(&file).ends_with("+two\n"));
    let of_task = task_of(&asked, &fixture, "1", None);
    let file = changes.file(&of_task, b"two.txt").await;
    let failure = file.expect_err("not of this task");
    assert_eq!(failure, ChangesFailure::NotInList);
}

#[tokio::test]
async fn a_folded_file_is_shown_when_asked_for() {
    let fixture = Fixture::new();
    let asked = with_commit(
        &fixture,
        || (),
        || {
            fixture.write("repository/.gitattributes", "made.txt linguist-generated\n");
            fixture.write("repository/made.txt", "made\n");
            fixture.write("repository/Cargo.lock", "lock\n");
        },
    );
    let changes = changes(&fixture);
    let list = changes.phase(&asked).await.expect("the changes").changes;
    for name in ["made.txt", "Cargo.lock"] {
        assert_eq!(named(&list, name).diff, Diff::Folded);
        assert_eq!(named(&list, name).added, Some(1));
        let file = changes.file(&asked, name.as_bytes()).await;
        assert!(text(&file.expect("the file")).starts_with("diff --git"));
    }
}

#[tokio::test]
async fn a_binary_file_has_its_sizes() {
    let fixture = Fixture::new();
    let asked = with_commit(
        &fixture,
        || fixture.write("repository/image", "\0before"),
        || {
            fixture.write("repository/image", "\0after it");
            fixture.write("repository/other", "\0new");
        },
    );
    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    let sizes = |name| named(&answer.changes, name).diff.clone();
    let (before, after) = (Some(7), Some(9));
    assert_eq!(sizes("image"), Diff::Binary { before, after });
    let (before, after) = (None, Some(4));
    assert_eq!(sizes("other"), Diff::Binary { before, after });
    assert_eq!(answer.changes.sums.uncounted, 2);
}

#[tokio::test]
async fn a_file_that_a_filter_transforms_has_neither_counts_nor_a_diff() {
    let fixture = Fixture::new();
    let asked = with_commit(
        &fixture,
        || (),
        || {
            fixture.write("repository/.gitattributes", "*.dat filter=lfs\n");
            fixture.write("repository/stored.dat", "one\ntwo\n");
        },
    );
    let changes = changes(&fixture);
    let list = changes.phase(&asked).await.expect("the changes").changes;
    let stored = named(&list, "stored.dat");
    assert_eq!((stored.added, stored.removed), (None, None));
    assert_eq!(stored.diff, not_shown(Withheld::Filter));
    assert_eq!((list.sums.added, list.sums.uncounted), (1, 1));
    let file = changes.file(&asked, b"stored.dat").await.expect("the file");
    assert_eq!(file.diff, not_shown(Withheld::Filter));
}

#[tokio::test]
async fn a_submodule_is_never_shown() {
    let fixture = Fixture::new();
    let asked = with_commit(
        &fixture,
        || (),
        || {
            fixture.git("", &["init", "-q", "repository/module"]);
            fixture.write("repository/module/inside.txt", "inside\n");
            fixture.commit("repository/module", "inside");
        },
    );
    let answer = changes(&fixture).phase(&asked).await.expect("the changes");
    let module = named(&answer.changes, "module");
    assert_eq!(module.diff, not_shown(Withheld::Submodule));
    assert_eq!(module.added, None);
}

#[tokio::test]
async fn a_file_in_place_of_a_directory_does_not_show_the_files_of_that() {
    let fixture = Fixture::new();
    let asked = with_commit(
        &fixture,
        || {
            fs::create_dir(fixture.path("repository/place")).expect("a directory");
            fixture.write("repository/place/.env", "NAME=value\n");
        },
        || {
            fs::remove_dir_all(fixture.path("repository/place")).expect("removed");
            fixture.write("repository/place", "a file\n");
        },
    );
    let changes = changes(&fixture);
    let file = changes.file(&asked, b"place").await.expect("the file");
    assert_eq!(file.diff, not_shown(Withheld::Directory));
}

#[tokio::test]
async fn a_working_file_in_conflict_is_told_without_its_diff() {
    let fixture = Fixture::new();
    fixture.commit("workspace", "ours");
    fixture.write("repository/changed.txt", "theirs\none\ntwo\nthree\nfour\n");
    fixture.commit("repository", "theirs");
    let merge = fixture.try_git("workspace", &["merge", "-q", "main"]);
    assert!(!merge.status.success(), "no conflict");
    let phase = phase_with(&fixture, vec![finished("1", "Add all")]);
    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    let changes = changes(&fixture);

    let answer = changes.task(&asked).await.expect("the changes");
    let listed = named(&answer.changes, "changed.txt");
    assert_eq!(listed.diff, not_shown(Withheld::Conflict));
    assert_eq!((listed.added, listed.removed), (None, None));
    let file = changes.file(&asked, b"changed.txt").await;
    assert_eq!(&file.expect("the file"), listed);
}

#[tokio::test]
async fn a_working_file_that_cannot_be_read_is_told_as_not_read() {
    let fixture = Fixture::new();
    fixture.write("workspace/second.txt", "closed\n");
    for name in ["workspace/second.txt", "workspace/new.txt"] {
        fixture.set_mode(name, 0o000);
    }
    let phase = phase_with(&fixture, vec![finished("1", "Add all")]);
    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    let changes = changes(&fixture);

    let answer = changes.task(&asked).await.expect("the changes");
    for name in ["second.txt", "new.txt"] {
        let listed = named(&answer.changes, name);
        assert_eq!(listed.diff, not_shown(Withheld::NotRead), "{name}");
        assert_eq!(listed.added, None, "{name}");
        let file = changes.file(&asked, name.as_bytes()).await;
        assert_eq!(&file.expect("the file"), listed);
    }
    text(named(&answer.changes, "changed.txt"));
}

#[tokio::test]
async fn new_working_files_are_told_by_their_content() {
    let fixture = Fixture::new();
    let phase = phase_with(&fixture, vec![finished("1", "Add all")]);
    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    fixture.write("workspace/.env", "NAME=value\n");
    fixture.write("workspace/image", "\0new");
    fixture.write("workspace/huge.txt", &"line\n".repeat(300_000));
    fixture.write("workspace/yarn.lock", "lock\n");
    fixture.write("workspace/empty.txt", "");
    fixture.write("workspace/run", "#!/bin/sh\n");
    fixture.set_mode("workspace/run", 0o755);
    symlink("/etc/hostname", fixture.path("workspace/link")).expect("a link");

    let answer = changes(&fixture).task(&asked).await.expect("the changes");
    let file = |name| named(&answer.changes, name);
    assert_eq!(file(".env").diff, not_shown(Withheld::DenyList));
    assert_eq!(
        (file(".env").kind, file(".env").added),
        (FileKind::Added, None)
    );
    let (before, after) = (None, Some(4));
    assert_eq!(file("image").diff, Diff::Binary { before, after });
    assert_eq!(
        (&file("huge.txt").diff, file("huge.txt").added),
        (&Diff::TooLarge, None)
    );
    assert_eq!(file("yarn.lock").diff, Diff::Folded);
    assert_eq!(file("empty.txt").added, Some(0));
    assert!(text(file("run")).contains("\nnew file mode 100755\n"));
    let link = text(file("link"));
    assert!(link.contains("\nnew file mode 120000\n"));
    assert!(link.ends_with("+/etc/hostname\n\\ No newline at end of file\n"));
}

#[tokio::test]
async fn the_diff_of_a_new_file_makes_that_file() {
    let fixture = Fixture::new();
    let phase = phase_with(&fixture, vec![finished("1", "Add all")]);
    let asked = task_of(&phase, &fixture, "1", Some("workspace"));
    let changes = changes(&fixture);
    let files = [
        ("with a space.txt", "one\ntwo\n"),
        ("za\u{17c}\u{f3}\u{142}\u{107}.txt", "without an end"),
        ("a\ttab \"and\" quotes\\.txt", "one\n\nthree"),
        ("empty.txt", ""),
        ("returns.txt", "one\r\ntwo\r\n"),
    ];
    fixture.git("", &["init", "-q", "applied"]);
    for (name, content) in files {
        fixture.write(&format!("workspace/{name}"), content);
        let file = changes.file(&asked, name.as_bytes()).await;
        fixture.write("one.patch", text(&file.expect("the file")));
        fixture.git("applied", &["apply", "../one.patch"]);
        let applied = fs::read_to_string(fixture.path("applied").join(name));
        assert_eq!(applied.expect("the file"), content, "{name}");
    }
}
