//! A repository with a workspace of its own, in a temporary directory.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use board_core::task_changes::BranchName;
use tempfile::TempDir;

use super::super::{
    CommitReads, ObjectId, ReadSettings, RepositoryPath, RepositoryReads, UserConfiguration,
    WorkspaceReads,
};

/// The repository has two commits. Its workspace is at the second one, with `changed.txt` changed,
/// `old name.txt` moved to `new name.txt`, `gone.txt` deleted and `new.txt` new.
pub struct Fixture {
    root: TempDir,
    /// The committer time of the next run of `git`, so that what is committed later is newer.
    clock: AtomicU64,
}

pub fn path(path: &str) -> RepositoryPath {
    RepositoryPath::new(path.as_bytes()).expect("a path in a repository")
}

/// How the repository holds its objects.
#[derive(Debug, Clone, Copy)]
pub enum Objects {
    Loose,
    Packed,
}

impl Fixture {
    /// A [`Fixture::new`] whose repository already holds a tree of nothing but the
    /// `.gitattributes` of `directory`: the one of that directory in `main`, or for `""` the root
    /// of the branch `alone`. The branch `phase` adds a generated `{directory}result.out` to
    /// `main` in the commit "Add all". The workspace `task`, at `main`, has it as a new file.
    pub fn with_attributes_alone(directory: &str, objects: Objects) -> Self {
        let fixture = Self::new();
        let rules = format!("{directory}.gitattributes");
        let made = format!("{directory}result.out");
        let repository_git = |arguments: &[&str]| drop(fixture.git("repository", arguments));
        let write = |tree: &str, name: &str, content: &str| {
            let file = fixture.path(tree).join(name);
            fs::create_dir_all(file.parent().expect("a directory")).expect("directories");
            fs::write(file, content).expect("written");
        };
        let attributes = "*.out linguist-generated\n";
        if directory.is_empty() {
            repository_git(&["switch", "-q", "--orphan", "alone"]);
            write("repository", &rules, attributes);
            fixture.commit("repository", "Only attributes");
            repository_git(&["switch", "-q", "main"]);
        }
        write("repository", &rules, attributes);
        fixture.commit("repository", "Add attributes");
        repository_git(&["switch", "-q", "-c", "phase"]);
        write("repository", &made, "made\n");
        fixture.commit("repository", "Add all");
        repository_git(&["switch", "-q", "main"]);
        repository_git(&["worktree", "add", "-q", "--detach", "../task", "main"]);
        write("task", &made, "made\n");
        write("task", "changed.txt", "changed\n");
        if matches!(objects, Objects::Packed) {
            repository_git(&["repack", "-q", "-a", "-d"]);
        }
        fixture
    }

    /// Gives every file that holds objects of the repository a time long past, so that a renewed
    /// one shows.
    pub fn age_objects(&self) {
        let long_ago = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let mut directories = vec![self.path("repository/.git/objects")];
        while let Some(directory) = directories.pop() {
            for entry in fs::read_dir(directory).expect("listed") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    directories.push(path);
                } else {
                    let file = File::open(path).expect("opened");
                    file.set_modified(long_ago).expect("a time");
                }
            }
        }
    }

    pub fn new() -> Self {
        Self::with_format("sha1")
    }

    pub fn with_format(format: &str) -> Self {
        let fixture = Self {
            root: tempfile::tempdir().expect("temporary directory"),
            clock: AtomicU64::new(1_700_000_000),
        };
        for name in ["home", "marks", "state"] {
            fs::create_dir(fixture.path(name)).expect("a directory");
        }
        fixture.set_mode("state", 0o700);
        let format = format!("--object-format={format}");
        fixture.git("", &["init", "-q", "-b", "main", &format, "repository"]);
        for name in ["changed.txt", "old name.txt", "gone.txt"] {
            fixture.write(
                &format!("repository/{name}"),
                &format!("{name}\none\ntwo\nthree\nfour\n"),
            );
        }
        fixture.commit("repository", "first");
        fixture.write("repository/second.txt", "second\n");
        fixture.commit("repository", "second");
        fixture.git(
            "repository",
            &["worktree", "add", "-q", "--detach", "../workspace"],
        );
        fixture.write("workspace/changed.txt", "changed\none\ntwo\nthree\nfour\n");
        fs::rename(
            fixture.path("workspace/old name.txt"),
            fixture.path("workspace/new name.txt"),
        )
        .expect("moved");
        fixture.git("workspace", &["add", "-N", "new name.txt"]);
        fs::remove_file(fixture.path("workspace/gone.txt")).expect("removed");
        fixture.write("workspace/new.txt", "new\n");
        fixture
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    pub fn write(&self, name: &str, content: &str) {
        fs::write(self.path(name), content).expect("written");
    }

    pub fn set_mode(&self, name: &str, mode: u32) {
        fs::set_permissions(self.path(name), fs::Permissions::from_mode(mode)).expect("mode");
    }

    /// A program at `name` that runs `text`.
    pub fn script(&self, name: &str, text: &str) -> PathBuf {
        self.write(name, &format!("#!/bin/sh\n{text}\n"));
        self.set_mode(name, 0o755);
        self.path(name)
    }

    /// Runs the real `git` in the directory `name`, whether it ends well or not.
    pub fn try_git(&self, name: &str, arguments: &[&str]) -> Output {
        let now = self.clock.fetch_add(60, Ordering::Relaxed);
        self.run_git(name, arguments, now)
    }

    fn run_git(&self, name: &str, arguments: &[&str], committed_at: u64) -> Output {
        Command::new("git")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").expect("a search path"))
            .env("HOME", self.path("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_AUTHOR_NAME", "Example")
            .env("GIT_AUTHOR_EMAIL", "example@example.com")
            .env("GIT_COMMITTER_NAME", "Example")
            .env("GIT_COMMITTER_EMAIL", "example@example.com")
            .env("GIT_COMMITTER_DATE", format!("@{committed_at} +0000"))
            // The maintenance a commit leaves running can prune the worktree that the next
            // command is adding.
            .args(["-c", "maintenance.auto=false"])
            .arg("-C")
            .arg(self.path(name))
            .args(arguments)
            .stdin(Stdio::null())
            .output()
            .expect("git runs")
    }

    pub fn git(&self, name: &str, arguments: &[&str]) -> String {
        text_of(self.try_git(name, arguments), arguments)
    }

    /// As [`Fixture::git`], with what it commits committed at `time`, in seconds.
    pub fn git_at(&self, name: &str, arguments: &[&str], time: u64) -> String {
        text_of(self.run_git(name, arguments, time), arguments)
    }

    pub fn commit(&self, name: &str, subject: &str) {
        self.git(name, &["add", "-A"]);
        self.git(name, &["commit", "-q", "-m", subject]);
    }

    pub fn id(&self, revision: &str) -> ObjectId {
        let id = self.git("repository", &["rev-parse", revision]);
        ObjectId::new(id.trim_end()).expect("an id")
    }

    pub fn settings(&self) -> ReadSettings {
        ReadSettings {
            private_directory: Some(self.path("state/private")),
            user_configuration: UserConfiguration {
                home: Some(self.path("home")),
                config_home: None,
            },
            ..ReadSettings::default()
        }
    }

    pub async fn workspace(&self) -> WorkspaceReads {
        self.read_workspace("workspace").await
    }

    /// As [`Fixture::workspace`], for the workspace in the directory `name`.
    pub async fn read_workspace(&self, name: &str) -> WorkspaceReads {
        RepositoryReads::open(self.settings())
            .workspace(&self.path("repository"), &self.path(name))
            .await
            .expect("the workspace")
    }

    pub async fn commits(&self) -> CommitReads {
        RepositoryReads::open(self.settings())
            .commits(&self.path("repository"))
            .await
            .expect("the repository")
    }

    /// What is left in the directory of the reads.
    pub fn left(&self) -> usize {
        fs::read_dir(self.path("state/private/repository-reads")).map_or(0, Iterator::count)
    }

    /// The content and time of every file of the repository, its git directory included, and of
    /// the workspace.
    pub fn files(&self) -> BTreeMap<PathBuf, (Vec<u8>, i64, i64)> {
        let mut files = BTreeMap::new();
        let mut directories = vec![self.path("repository"), self.path("workspace")];
        while let Some(directory) = directories.pop() {
            for entry in fs::read_dir(directory).expect("listed") {
                let path = entry.expect("an entry").path();
                let metadata = fs::symlink_metadata(&path).expect("metadata");
                if metadata.is_dir() {
                    directories.push(path);
                    continue;
                }
                let content = if metadata.is_symlink() {
                    let target = fs::read_link(&path).expect("a link");
                    target.as_os_str().as_bytes().to_vec()
                } else {
                    fs::read(&path).expect("content")
                };
                files.insert(path, (content, metadata.mtime(), metadata.mtime_nsec()));
            }
        }
        files
    }

    /// Makes every kind of call that a read has, and gives back where it found the branch `phase`
    /// of the remote.
    pub async fn read_everything(&self) -> Option<ObjectId> {
        let (first, second) = (self.id("main^{/first}"), self.id("main^{/second}"));
        let reads = self.workspace().await;
        let changes = reads.changes().await.expect("the changes");
        assert!(
            changes
                .iter()
                .any(|change| change.path == path("changed.txt"))
        );
        for change in &changes {
            reads
                .patch(&change.path, change.old_path.as_ref())
                .await
                .expect("a patch");
        }
        let new_files = reads.new_files().await.expect("the new files");
        assert!(new_files.contains(&path("new.txt")));
        reads.missing_files().await.expect("the missing files");
        reads.new_file(&path("new.txt")).await.expect("a new file");
        reads.size(&path("changed.txt")).await.expect("a size");
        let paths = [path("changed.txt"), path("new.txt")];
        reads.attributes(&paths).await.expect("attributes");

        let commits = reads.commits();
        commits.changes(&first, &second).await.expect("changes");
        commits
            .patch(&first, &second, &path("second.txt"), None)
            .await
            .expect("a patch");
        commits.changes_of(&first).await.expect("changes");
        let patch = commits.patch_of(&first, &paths[0], None).await;
        assert_ne!(patch.expect("a patch"), b"");
        commits.commit(&second).await.expect("a commit");
        commits.commits(&first, &second, 9).await.expect("commits");
        commits.is_ancestor(&first, &second).await.expect("asked");
        commits.merge_base(&first, &second).await.expect("asked");
        let branch = BranchName::from_text("phase").expect("a name");
        commits
            .default_branch_heads(Some(&branch))
            .await
            .expect("asked");
        let tracked = commits.remote_branch_head(&branch).await.expect("asked");
        commits.held(second.as_str()).await.expect("asked");
        commits.root_names(&second).await.expect("names");
        let content = self.id(&format!("{second}:changed.txt"));
        let sizes = commits.sizes(std::slice::from_ref(&content)).await;
        sizes.expect("a size");
        commits.content(&content).await.expect("content");
        commits
            .attributes(&second, &paths)
            .await
            .expect("attributes");
        tracked
    }
}

fn text_of(output: Output, arguments: &[&str]) -> String {
    assert!(output.status.success(), "{arguments:?}: {output:?}");
    String::from_utf8(output.stdout).expect("text")
}
