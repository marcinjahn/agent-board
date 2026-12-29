//! What a read gives, what it refuses and what it leaves.

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::Duration;

use board_core::task_changes::BranchName;

use super::super::{
    ChangeKind, Lines, NewFile, ObjectId, ReadFailure, ReadSettings, RepositoryPath,
    RepositoryReads,
};
use super::fixture::{Fixture, path};

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("text")
}

#[tokio::test]
async fn the_changes_of_a_workspace_are_listed_with_their_lines() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_format(format);
        let reads = fixture.workspace().await;

        let changes = reads.changes().await.expect("the changes");

        let listed: Vec<_> = changes
            .iter()
            .map(|change| {
                (
                    change.kind,
                    change.path.clone(),
                    change.old_path.clone(),
                    change.lines,
                )
            })
            .collect();
        let counted = |added, removed| Some(Lines::Counted { added, removed });
        assert_eq!(
            listed,
            [
                (
                    ChangeKind::Modified,
                    path("changed.txt"),
                    None,
                    counted(1, 1)
                ),
                (ChangeKind::Deleted, path("gone.txt"), None, counted(0, 5)),
                (
                    ChangeKind::Renamed,
                    path("new name.txt"),
                    Some(path("old name.txt")),
                    counted(0, 0)
                ),
            ],
            "{format}"
        );
        assert_eq!(reads.head(), &fixture.id("main"));
        let patch = reads.patch(&path("changed.txt"), None).await;
        assert!(text(&patch.expect("a patch")).contains("\n-changed.txt\n+changed\n one\n"));
    }
}

#[tokio::test]
async fn a_read_changes_nothing_and_leaves_nothing() {
    let fixture = Fixture::new();
    let before = fixture.files();

    fixture.read_everything().await;

    assert!(fixture.files() == before, "a file changed");
    assert_eq!(fixture.left(), 0);
}

#[tokio::test]
async fn new_files_are_listed_under_any_name_and_read_without_following_a_link() {
    let fixture = Fixture::new();
    fixture.write("outside", "outside\n");
    symlink(fixture.path("outside"), fixture.path("workspace/link")).expect("a link");
    let names = ["a space", "a\nbreak", "-dash", ":(top)"];
    for name in names {
        fixture.write(&format!("workspace/{name}"), name);
    }
    let reads = fixture.workspace().await;

    let mut listed = reads.new_files().await.expect("the new files");

    listed.sort();
    let mut expected: Vec<_> = names
        .iter()
        .chain(&["link", "new.txt"])
        .map(|name| path(name))
        .collect();
    expected.sort();
    assert_eq!(listed, expected);
    for name in names {
        assert_eq!(
            reads.new_file(&path(name)).await,
            Ok(NewFile::File {
                size: name.len() as u64,
                is_executable: false,
                content: Some(name.into()),
            })
        );
    }
    let target = fixture.path("outside").to_str().expect("text").into();
    assert_eq!(
        reads.new_file(&path("link")).await,
        Ok(NewFile::Link { target })
    );
    let attributes = reads.attributes(&expected).await.expect("attributes");
    let answered: Vec<_> = attributes.into_iter().map(|file| file.path).collect();
    assert_eq!(answered, expected);
}

#[tokio::test]
async fn a_file_that_only_the_index_still_has_is_told_as_missing() {
    let fixture = Fixture::new();
    fixture.write("workspace/added.txt", "added\n");
    fixture.git("workspace", &["add", "added.txt"]);
    let added = fixture.git("workspace", &["rev-parse", ":added.txt"]);
    fixture.write("workspace/intended.txt", "intended\n");
    fixture.git("workspace", &["add", "-N", "intended.txt"]);
    for name in ["added.txt", "intended.txt"] {
        fs::remove_file(fixture.path("workspace").join(name)).expect("removed");
    }

    let missing = fixture.workspace().await.missing_files().await;

    let told: Vec<_> = missing
        .expect("the missing files")
        .into_iter()
        .map(|file| (file.path, file.id))
        .collect();
    let expected = [
        (path("added.txt"), ObjectId::new(added.trim_end())),
        (path("gone.txt"), Some(fixture.id("main:gone.txt"))),
        (path("intended.txt"), None),
        (path("old name.txt"), Some(fixture.id("main:old name.txt"))),
    ];
    assert_eq!(told, expected);
}

#[tokio::test]
async fn a_new_file_that_is_too_large_is_told_by_its_size() {
    let fixture = Fixture::new();
    fixture.set_mode("workspace/new.txt", 0o755);
    let reads = RepositoryReads::open(ReadSettings {
        file_limit: 3,
        ..fixture.settings()
    });
    let read = reads
        .workspace(&fixture.path("repository"), &fixture.path("workspace"))
        .await
        .expect("the workspace");

    assert_eq!(
        read.new_file(&path("new.txt")).await,
        Ok(NewFile::File {
            size: 4,
            is_executable: true,
            content: None,
        })
    );
}

#[tokio::test]
async fn a_changed_file_with_an_unusual_name_has_its_own_patch() {
    let fixture = Fixture::new();
    let names = ["a space", "a\nbreak", "-dash", ":(top)"];
    for name in names {
        fixture.write(&format!("workspace/{name}"), "before\n");
    }
    fixture.commit("workspace", "names");
    for name in names {
        fixture.write(
            &format!("workspace/{name}"),
            &format!("after {}\n", name.len()),
        );
    }
    let reads = fixture.workspace().await;

    for name in names {
        let patch = reads.patch(&path(name), None).await.expect("a patch");
        let patch = text(&patch);
        assert!(
            patch.ends_with(&format!("-before\n+after {}\n", name.len())),
            "{patch}"
        );
        assert_eq!(patch.matches("diff --git").count(), 1);
    }
}

#[tokio::test]
async fn a_link_is_shown_by_its_target_and_never_followed() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.path("workspace/directory")).expect("a directory");
    fixture.write("workspace/directory/file", "inside\n");
    fixture.commit("workspace", "directory");
    fs::create_dir(fixture.path("outside")).expect("a directory");
    fixture.write("outside/file", "outside\n");
    fs::remove_dir_all(fixture.path("workspace/directory")).expect("removed");
    symlink("../outside", fixture.path("workspace/directory")).expect("a link");
    fs::remove_file(fixture.path("workspace/changed.txt")).expect("removed");
    symlink("../outside/file", fixture.path("workspace/changed.txt")).expect("a link");
    let reads = fixture.workspace().await;

    let below = path("directory/file");
    let patch = reads.patch(&below, None).await.expect("a patch");
    assert!(text(&patch).contains("deleted file"));
    assert!(!text(&patch).contains("outside"));
    assert_eq!(reads.new_file(&below).await, Err(ReadFailure::CannotBeRead));
    assert_eq!(reads.size(&below).await, Err(ReadFailure::CannotBeRead));
    let patch = reads.patch(&path("changed.txt"), None).await;
    assert!(text(&patch.expect("a patch")).contains("+../outside/file\n"));
}

#[tokio::test]
async fn a_read_shows_the_files_as_they_were_at_its_first_call() {
    let fixture = Fixture::new();
    let reads = fixture.workspace().await;
    let before = reads.changes().await.expect("the changes");

    fixture.write("workspace/changed.txt", "later\n");
    fixture.write("workspace/later.txt", "later\n");

    assert_eq!(reads.changes().await.expect("the changes"), before);
    let patch = reads
        .patch(&path("changed.txt"), None)
        .await
        .expect("a patch");
    assert!(!text(&patch).contains("later"));
    assert_eq!(reads.new_files().await, Ok(vec![path("new.txt")]));
}

#[tokio::test]
async fn a_changed_file_that_is_too_large_or_closed_is_told_but_not_shown() {
    let fixture = Fixture::new();
    fixture.write("workspace/changed.txt", &"line\n".repeat(4_000));
    fixture.write("workspace/second.txt", "closed\n");
    fixture.set_mode("workspace/second.txt", 0o000);
    let reads = RepositoryReads::open(ReadSettings {
        output_limit: 10_000,
        ..fixture.settings()
    });
    let read = reads
        .workspace(&fixture.path("repository"), &fixture.path("workspace"))
        .await
        .expect("the workspace");

    let changes = read.changes().await.expect("the changes");

    let is_counted = |name| {
        let change = changes.iter().find(|change| change.path == path(name));
        change.expect("told").lines.is_some()
    };
    assert!(is_counted("gone.txt"));
    for name in ["changed.txt", "second.txt"] {
        assert!(!is_counted(name), "{name}");
        assert_eq!(
            read.patch(&path(name), None).await,
            Err(ReadFailure::CannotBeRead),
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_file_in_conflict_is_told_as_such() {
    let fixture = Fixture::new();
    fixture.commit("workspace", "ours");
    fixture.write("repository/changed.txt", "theirs\none\ntwo\nthree\nfour\n");
    fixture.commit("repository", "theirs");
    let merge = fixture.try_git("workspace", &["merge", "-q", "main"]);
    assert!(!merge.status.success(), "no conflict");
    let reads = fixture.workspace().await;

    let changes = reads.changes().await.expect("the changes");

    let told: Vec<_> = changes
        .iter()
        .map(|change| (change.kind, change.path.clone(), change.lines))
        .collect();
    assert_eq!(told, [(ChangeKind::Unmerged, path("changed.txt"), None)]);
    let patch = reads
        .patch(&path("changed.txt"), None)
        .await
        .expect("a patch");
    assert!(text(&patch).contains("\n+<<<<<<< HEAD\n"));
}

#[tokio::test]
async fn a_changed_mode_counts_only_where_modes_are_trusted() {
    let fixture = Fixture::new();
    fixture.set_mode("workspace/second.txt", 0o755);

    for (trusted, is_told) in [("true", true), ("false", false)] {
        fixture.git("repository", &["config", "core.fileMode", trusted]);
        let changes = fixture
            .workspace()
            .await
            .changes()
            .await
            .expect("the changes");
        let told = changes
            .iter()
            .any(|change| change.path == path("second.txt"));
        assert_eq!(told, is_told, "{trusted}");
    }
}

#[test]
fn a_path_leads_down_from_the_root_and_not_into_a_git_directory() {
    for refused in [
        "",
        "/etc/passwd",
        "../outside",
        "a/../../outside",
        "a//b",
        "a/",
        "./a",
        ".git/config",
        "module/.GIT/config",
        "a\0b",
    ] {
        assert_eq!(RepositoryPath::new(refused.as_bytes()), None, "{refused:?}");
    }
    for accepted in ["a", "a/b", "..a", ".gitignore", ":(top)", "-dash", "a\nb"] {
        assert!(
            RepositoryPath::new(accepted.as_bytes()).is_some(),
            "{accepted:?}"
        );
    }
}

#[test]
fn an_object_id_has_40_or_64_lower_case_hexadecimal_digits() {
    for length in [40, 64] {
        assert!(ObjectId::new(&"0a".repeat(length / 2)).is_some());
        assert_eq!(ObjectId::new(&"0A".repeat(length / 2)), None);
        assert_eq!(ObjectId::new(&"a".repeat(length - 1)), None);
    }
    assert_eq!(ObjectId::new("HEAD"), None);
    assert_eq!(ObjectId::new(&format!("--{}", "a".repeat(38))), None);
}

#[tokio::test]
async fn a_file_that_only_differs_by_the_configured_line_endings_is_unchanged() {
    let fixture = Fixture::new();
    fixture.git("repository", &["config", "core.autocrlf", "true"]);
    fixture.write(
        "workspace/changed.txt",
        "changed.txt\r\none\r\ntwo\r\nthree\r\nfour\r\n",
    );
    let reads = fixture.workspace().await;

    let changes = reads.changes().await.expect("the changes");
    assert!(
        changes
            .iter()
            .all(|change| change.path != path("changed.txt"))
    );

    drop(reads);
    fixture.write(
        "workspace/changed.txt",
        "changed.txt\r\n1\r\ntwo\r\nthree\r\nfour\r\n",
    );
    let reads = fixture.workspace().await;
    let patch = reads.patch(&path("changed.txt"), None).await;
    assert!(text(&patch.expect("a patch")).contains("-one\n+1\n two\n"));
}

#[tokio::test]
async fn ignored_files_are_not_new_whoever_ignores_them() {
    let fixture = Fixture::new();
    for name in ["by-tree", "by-repository", "by-user"] {
        fixture.write(&format!("workspace/{name}"), "");
    }
    fixture.write("workspace/.gitignore", "by-tree\n.gitignore\n");
    fs::create_dir_all(fixture.path("repository/.git/info")).expect("a directory");
    fixture.write("repository/.git/info/exclude", "by-repository\n");

    let new_files = async || {
        let reads = fixture.workspace().await;
        reads.new_files().await.expect("the new files")
    };
    assert_eq!(new_files().await, [path("by-user"), path("new.txt")]);

    fs::create_dir_all(fixture.path("home/.config/git")).expect("a directory");
    fixture.write("home/.config/git/ignore", "by-user\n");
    assert_eq!(new_files().await, [path("new.txt")]);

    fixture.write("home/.gitconfig", "[core]\n\texcludesFile = ~/other\n");
    fixture.write("home/other", "new.txt\n");
    assert_eq!(new_files().await, [path("by-user")]);
}

#[tokio::test]
async fn the_ignore_list_a_repository_names_counts_only_when_it_is_its_own() {
    let fixture = Fixture::new();
    fixture.write("workspace/list", "new.txt\nlist\n");
    fixture.write("outside", "new.txt\nlist\n");

    fixture.git("repository", &["config", "core.excludesFile", "list"]);
    let own = fixture.workspace().await.new_files().await;
    let outside = fixture.path("outside");
    fixture.git(
        "repository",
        &[
            "config",
            "core.excludesFile",
            outside.to_str().expect("text"),
        ],
    );
    let foreign = fixture.workspace().await.new_files().await;

    assert_eq!(own, Ok(vec![]));
    assert_eq!(foreign, Ok(vec![path("list"), path("new.txt")]));
}

#[tokio::test]
async fn attributes_tell_a_files_filter_and_whether_it_is_generated() {
    let fixture = Fixture::new();
    let rules = "*.bin filter=lfs\n*.lock linguist-generated\n*.gen linguist-generated=true\n";
    fixture.write("repository/.gitattributes", rules);
    fixture.commit("repository", "attributes");
    fixture.write("workspace/.gitattributes", rules);
    let paths = [path("a.bin"), path("a.lock"), path("a.gen"), path("a")];
    let expected = [
        (Some("lfs".to_owned()), false),
        (None, true),
        (None, true),
        (None, false),
    ];
    let main = fixture.id("main");
    let reads = fixture.workspace().await;

    for attributes in [
        reads.attributes(&paths).await,
        reads.commits().attributes(&main, &paths).await,
    ] {
        let told: Vec<_> = attributes
            .expect("attributes")
            .into_iter()
            .map(|file| (file.filter, file.generated))
            .collect();
        assert_eq!(told, expected);
    }
}

#[tokio::test]
async fn commits_are_read_with_their_order_and_their_changes() {
    let fixture = Fixture::new();
    let (first, second) = (fixture.id("main~1"), fixture.id("main"));
    let reads = fixture.commits().await;

    let commits = reads.commits(&first, &second, 9).await.expect("commits");
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].id, second);
    assert_eq!(commits[0].parents, std::slice::from_ref(&first));
    assert_eq!(commits[0].subject, "second");
    let root = reads.commit(&first).await.expect("a commit");
    assert_eq!((root.parents.len(), root.subject.as_str()), (0, "first"));

    assert_eq!(reads.is_ancestor(&first, &second).await, Ok(true));
    assert_eq!(reads.is_ancestor(&second, &first).await, Ok(false));
    assert_eq!(
        reads.merge_base(&first, &second).await,
        Ok(Some(first.clone()))
    );

    let between = reads.changes(&first, &second).await.expect("changes");
    assert_eq!(between, reads.changes_of(&second).await.expect("changes"));
    assert_eq!(between.len(), 1);
    assert_eq!(between[0].kind, ChangeKind::Added);
    let content = between[0].new.as_ref().and_then(|side| side.id.clone());
    let content = content.expect("the id of the content");
    let changed = fixture.id("main:changed.txt");
    let sizes = reads
        .sizes(&[content.clone(), changed, content.clone()])
        .await;
    assert_eq!(sizes, Ok(vec![7, 31, 7]));
    let missing = ObjectId::new(&"1".repeat(40)).expect("an id");
    let sizes = reads.sizes(&[content.clone(), missing]).await;
    assert_eq!(sizes, Err(ReadFailure::CannotBeRead));
    assert_eq!(reads.content(&content).await, Ok(b"second\n".to_vec()));
    assert_eq!(reads.changes_of(&first).await.expect("changes").len(), 3);
    let added = path("second.txt");
    let patch = reads.patch(&first, &second, &added, None).await;
    assert_eq!(patch, reads.patch_of(&second, &added, None).await);
    assert!(text(&patch.expect("a patch")).ends_with("+second\n"));

    let names = ["changed.txt", "gone.txt", "old name.txt", "second.txt"];
    let names: Vec<_> = names.into_iter().map(path).collect();
    assert_eq!(reads.root_names(&second).await, Ok(names));
}

#[tokio::test]
async fn the_subject_of_a_commit_is_the_first_line_of_its_message() {
    let fixture = Fixture::new();
    for (message, subject) in [
        ("One\ntwo", "One"),
        ("\n\n  One \n\ntwo\x1fthree\n", "One"),
        ("", ""),
    ] {
        fixture.git(
            "repository",
            &[
                "commit",
                "-q",
                "--allow-empty",
                "--allow-empty-message",
                "--cleanup=verbatim",
                "-m",
                message,
            ],
        );
        let commit = fixture.commits().await.commit(&fixture.id("main")).await;
        assert_eq!(commit.expect("a commit").subject, subject);
    }
}

#[tokio::test]
async fn commits_without_a_common_ancestor_have_no_merge_base() {
    let fixture = Fixture::new();
    fixture.git("repository", &["checkout", "-q", "--orphan", "other"]);
    fixture.git("repository", &["commit", "-q", "-m", "other"]);
    let reads = fixture.commits().await;

    let base = reads
        .merge_base(&fixture.id("main"), &fixture.id("other"))
        .await;

    assert_eq!(base, Ok(None));
}

fn add_remote(fixture: &Fixture, name: &str) {
    fixture.git(
        "repository",
        &["remote", "add", name, "https://example.invalid/r"],
    );
}

#[tokio::test]
async fn the_head_of_origin_or_of_the_only_remote_is_told() {
    let fixture = Fixture::new();
    let first = fixture.id("main~1");
    let reads = fixture.commits().await;
    assert_eq!(reads.default_branch_heads(None).await, Ok(vec![]));

    let add = |name: &str, revision: &str| {
        add_remote(&fixture, name);
        let branch = format!("refs/remotes/{name}/main");
        fixture.git("repository", &["update-ref", &branch, revision]);
        let head = format!("refs/remotes/{name}/HEAD");
        fixture.git("repository", &["symbolic-ref", &head, &branch]);
    };
    add("fork", "main~1");
    assert_eq!(reads.default_branch_heads(None).await, Ok(vec![first]));
    add("other", "main~1");
    assert_eq!(reads.default_branch_heads(None).await, Ok(vec![]));
    add("origin", "main");
    let head = fixture.id("main");
    assert_eq!(reads.default_branch_heads(None).await, Ok(vec![head]));
}

#[tokio::test]
async fn without_a_head_of_the_remote_its_likely_default_branches_are_told() {
    let fixture = Fixture::new();
    let (first, second) = (fixture.id("main~1"), fixture.id("main"));
    let reads = fixture.commits().await;
    add_remote(&fixture, "origin");
    let set = |name: &str, revision: &str| {
        let branch = format!("refs/remotes/origin/{name}");
        fixture.git("repository", &["update-ref", &branch, revision]);
    };
    set("master", "main~1");
    set("main", "main");
    let recorded = BranchName::from_text("feature").expect("a name");

    let heads = reads.default_branch_heads(Some(&recorded)).await;
    assert_eq!(heads, Ok(vec![second.clone(), first.clone()]));

    set("feature", "main~1");
    fixture.git(
        "repository",
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/gone",
        ],
    );
    let heads = reads.default_branch_heads(Some(&recorded)).await;
    assert_eq!(heads, Ok(vec![first.clone(), second, first]));
}

#[tokio::test]
async fn a_branch_of_the_remote_is_found_by_its_whole_name_only() {
    let fixture = Fixture::new();
    let reads = fixture.commits().await;
    add_remote(&fixture, "origin");
    fixture.git(
        "repository",
        &["update-ref", "refs/remotes/origin/feature/walks", "main"],
    );
    fixture.git(
        "repository",
        &["update-ref", "refs/remotes/origin/HEAD/walks", "main"],
    );
    let branch = |name| BranchName::from_text(name).expect("a name");

    let head = reads.remote_branch_head(&branch("feature/walks")).await;
    assert_eq!(head, Ok(Some(fixture.id("main"))));
    let head = reads.remote_branch_head(&branch("feature")).await;
    assert_eq!(head, Ok(None));
    assert_eq!(reads.default_branch_heads(None).await, Ok(vec![]));
}

#[tokio::test]
async fn reading_the_branches_of_a_remote_changes_nothing() {
    let fixture = Fixture::new();
    add_remote(&fixture, "origin");
    fixture.git(
        "repository",
        &["update-ref", "refs/remotes/origin/phase", "main"],
    );
    let before = fixture.files();

    fixture.read_everything().await;

    assert_eq!(fixture.files(), before);
}

#[tokio::test]
async fn objects_that_the_repository_borrows_are_read() {
    let fixture = Fixture::new();
    fixture.git(
        "",
        &["clone", "-q", "--shared", "repository", "borrower: \"a\""],
    );
    let reads = RepositoryReads::open(fixture.settings());

    let commits = reads
        .commits(&fixture.path("borrower: \"a\""))
        .await
        .expect("the repository");

    let commit = commits.commit(&fixture.id("main")).await.expect("a commit");
    assert_eq!(commit.subject, "second");
}

#[tokio::test]
async fn a_repository_and_its_workspace_are_found_through_links() {
    let fixture = Fixture::new();
    symlink(fixture.path("repository"), fixture.path("root-link")).expect("a link");
    symlink(fixture.path("workspace"), fixture.path("workspace-link")).expect("a link");

    let read = RepositoryReads::open(fixture.settings())
        .workspace(&fixture.path("root-link"), &fixture.path("workspace-link"))
        .await
        .expect("the workspace");

    assert_eq!(read.changes().await.expect("the changes").len(), 3);
}

#[tokio::test]
async fn a_directory_that_is_no_workspace_of_the_repository_cannot_be_read() {
    let fixture = Fixture::new();
    fixture.git("", &["init", "-q", "other"]);
    fixture.write("other/file", "");
    fixture.commit("other", "other");
    fixture.git(
        "other",
        &["worktree", "add", "-q", "--detach", "../foreign"],
    );
    fs::create_dir(fixture.path("workspace/below")).expect("a directory");
    let reads = RepositoryReads::open(fixture.settings());

    for name in [
        "foreign",
        "workspace/below",
        "missing",
        "home",
        "workspace/new.txt",
        "repository",
    ] {
        let read = reads
            .workspace(&fixture.path("repository"), &fixture.path(name))
            .await;
        assert_eq!(read.err(), Some(ReadFailure::CannotBeRead), "{name}");
    }
    for name in ["missing", "home", "workspace/below"] {
        let read = reads.commits(&fixture.path(name)).await;
        assert_eq!(read.err(), Some(ReadFailure::CannotBeRead), "{name}");
    }
    assert_eq!(fixture.left(), 0);
}

#[tokio::test]
async fn a_workspace_whose_files_are_configured_elsewhere_cannot_be_read() {
    let fixture = Fixture::new();
    fixture.git(
        "repository",
        &["config", "extensions.worktreeConfig", "true"],
    );
    let elsewhere = fixture.path("home");
    fixture.git(
        "workspace",
        &[
            "config",
            "--worktree",
            "core.worktree",
            elsewhere.to_str().expect("text"),
        ],
    );

    let read = RepositoryReads::open(fixture.settings())
        .workspace(&fixture.path("repository"), &fixture.path("workspace"))
        .await;

    assert_eq!(read.err(), Some(ReadFailure::CannotBeRead));
}

#[tokio::test]
async fn without_a_usable_private_directory_only_commits_are_read() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.path("open")).expect("a directory");
    fixture.set_mode("open", 0o755);

    for (private_directory, failure) in [
        (None, ReadFailure::CannotBeRead),
        (
            Some(fixture.path("open")),
            ReadFailure::PrivateDirectoryOpen,
        ),
    ] {
        let reads = RepositoryReads::open(ReadSettings {
            private_directory,
            ..fixture.settings()
        });
        let read = reads
            .workspace(&fixture.path("repository"), &fixture.path("workspace"))
            .await;
        assert_eq!(read.err(), Some(failure));
        let commits = reads.commits(&fixture.path("repository")).await;
        let commit = commits
            .expect("the repository")
            .commit(&fixture.id("main"))
            .await;
        assert_eq!(commit.expect("a commit").subject, "second");
    }
}

#[tokio::test]
async fn what_an_earlier_server_left_is_removed_at_the_start() {
    let fixture = Fixture::new();
    std::mem::forget(fixture.workspace().await);
    assert_eq!(fixture.left(), 1);

    let _reads = RepositoryReads::open(fixture.settings());

    assert_eq!(fixture.left(), 0);
}

/// Reads the changes with a `git` that runs `text` in place of the comparison.
async fn compare_with(fixture: &Fixture, text: &str) -> ReadFailure {
    let program = fixture.script(
        "stand-in",
        &format!("case \" $* \" in\n*\" diff \"*) {text} ;;\nesac\nexec git \"$@\""),
    );
    let reads = RepositoryReads::open(ReadSettings {
        program: program.into(),
        call_limit: Duration::from_secs(3),
        output_limit: 10_000,
        ..fixture.settings()
    });
    let read = reads
        .workspace(&fixture.path("repository"), &fixture.path("workspace"))
        .await
        .expect("the workspace");
    assert_eq!(fixture.left(), 1);
    read.changes().await.expect_err("no changes")
}

fn runs(pid: &Path) -> bool {
    let pid = fs::read_to_string(pid).expect("the program started");
    Path::new("/proc").join(pid.trim_end()).exists()
}

#[tokio::test]
async fn a_call_that_fails_is_told_without_what_it_printed() {
    let fixture = Fixture::new();

    let failure = compare_with(&fixture, "echo secret; echo secret >&2; exit 3").await;

    assert!(matches!(failure, ReadFailure::Failed(status) if status.code() == Some(3)));
    assert!(!format!("{failure} {failure:?}").contains("secret"));
    assert_eq!(fixture.left(), 0);
}

#[tokio::test]
async fn a_call_that_hangs_is_killed_when_its_time_is_up() {
    let fixture = Fixture::new();
    let pid = fixture.path("pid");

    let hang = format!("echo $$ > '{}'; exec sleep 60", pid.display());
    let failure = compare_with(&fixture, &hang).await;

    assert_eq!(failure, ReadFailure::TimedOut);
    assert!(!runs(&pid));
    assert_eq!(fixture.left(), 0);
}

#[tokio::test]
async fn a_call_that_prints_without_end_is_killed_at_the_bound() {
    let fixture = Fixture::new();
    let pid = fixture.path("pid");

    let print = format!("echo $$ > '{}'; exec yes", pid.display());
    let failure = compare_with(&fixture, &print).await;

    assert_eq!(failure, ReadFailure::CannotBeRead);
    assert!(!runs(&pid));
    assert_eq!(fixture.left(), 0);
}

#[tokio::test]
async fn a_program_that_is_missing_is_not_started() {
    let fixture = Fixture::new();
    let reads = RepositoryReads::open(ReadSettings {
        program: fixture.path("missing").into(),
        ..fixture.settings()
    });

    let read = reads.commits(&fixture.path("repository")).await;

    assert_eq!(
        read.err(),
        Some(ReadFailure::NotStarted(io::ErrorKind::NotFound))
    );
}

#[tokio::test]
async fn a_dropped_read_removes_its_directory_and_gives_its_turn_back() {
    let fixture = Fixture::new();
    let started = fixture.path("started");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&started)
            .status()
            .expect("mkfifo runs")
            .success()
    );
    let program = fixture.script(
        "hanging-git",
        &format!(
            "case \" $* \" in\n*\" diff \"*) echo > '{}'; exec sleep 60 ;;\nesac\nexec git \"$@\"",
            started.display()
        ),
    );
    let reads = RepositoryReads::open(ReadSettings {
        program: program.into(),
        ..fixture.settings()
    });
    let (root, workspace) = (fixture.path("repository"), fixture.path("workspace"));
    let read = tokio::spawn({
        let (reads, root, workspace) = (reads.clone(), root.clone(), workspace.clone());
        async move {
            let read = reads.workspace(&root, &workspace).await.expect("a read");
            read.changes().await
        }
    });
    // Opening the pipe waits until the program is in the comparison.
    tokio::task::spawn_blocking(move || fs::read(started))
        .await
        .expect("no panic")
        .expect("started");
    assert_eq!(fixture.left(), 1);

    read.abort();
    assert!(read.await.expect_err("aborted").is_cancelled());

    assert_eq!(fixture.left(), 0);
    reads
        .workspace(&root, &workspace)
        .await
        .expect("a free turn");
}
