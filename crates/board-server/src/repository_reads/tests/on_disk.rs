//! No content of a working file is ever on the disk, also while a read runs.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use rustix::fs::{CWD, FileType, Mode, mknodat};

use super::super::{ReadFailure, ReadSettings, RepositoryReads, WorkspaceReads};
use super::fixture::{Fixture, path};

const SECRET: &str = "made-up-secret-4711";

/// A `git` that waits for a search of the directory of the reads before the real one starts, while
/// it runs, and after it has ended.
///
/// The real one is held at the first byte that it prints. It cannot end there when it has more to
/// print than a pipe holds, nor when its input is still open, as that of `hash-object` is.
const WATCHING_GIT: &str = r#"#!/bin/sh
command="$*"
ask() {
  printf '%s\n' "$1 $$ $command" > "${0%/*}/asked"
  read -r _ < "${0%/*}/answered"
}
run() {
  git "$@"
  echo "$?" > "$0.status"
}
hold() {
  head -c 1 > "$0.first"
  ask during
}
ask before
case " $command " in
*" hash-object "*)
  { cat; read -r _ < "${0%/*}/input-ends"; } | run "$@" |
    { hold; echo > "${0%/*}/input-ends"; cat "$0.first" -; } ;;
*)
  run "$@" | { hold; cat "$0.first" -; } ;;
esac
ask after
read -r status < "$0.status"
exit "$status"
"#;

fn has_secret(bytes: &[u8]) -> bool {
    bytes
        .windows(SECRET.len())
        .any(|window| window == SECRET.as_bytes())
}

/// What the directory of the reads held at one moment of a call.
struct Look {
    moment: String,
    command: String,
    git_runs: bool,
    files: Vec<PathBuf>,
    has_secret: bool,
}

struct Search {
    directory: PathBuf,
    /// Its repository takes copies of the objects that are found, for `git` to decompress.
    objects: Fixture,
}

impl Search {
    fn look(&self, asked: &str) -> Look {
        let mut words = asked.trim_end().splitn(3, ' ').map(str::to_owned);
        let mut word = || words.next().expect("a word");
        let (moment, pid, command) = (word(), word(), word());
        let files = self.files();
        Look {
            moment,
            command,
            git_runs: runs_git(&pid),
            has_secret: self.finds_secret(&files),
            files,
        }
    }

    /// The files on the disk. The links lead to memory.
    fn files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut directories = vec![self.directory.clone()];
        while let Some(directory) = directories.pop() {
            // The first calls come before there is any.
            let Ok(entries) = fs::read_dir(directory) else {
                continue;
            };
            for entry in entries {
                let entry = entry.expect("an entry");
                let kind = entry.file_type().expect("a kind");
                if kind.is_dir() {
                    directories.push(entry.path());
                } else if kind.is_file() {
                    files.push(entry.path());
                }
            }
        }
        files
    }

    fn finds_secret(&self, files: &[PathBuf]) -> bool {
        let is_plain = files
            .iter()
            .any(|file| has_secret(&fs::read(file).expect("content")));
        is_plain || has_secret(&self.decompressed(files))
    }

    /// The contents of the objects among `files`, loose ones and those in packs.
    fn decompressed(&self, files: &[PathBuf]) -> Vec<u8> {
        let objects = self.objects.path("repository/.git/objects");
        fs::remove_dir_all(&objects).expect("removed");
        fs::create_dir_all(objects.join("pack")).expect("a directory");
        for file in files {
            let name = file.file_name().expect("a name");
            if file
                .extension()
                .is_some_and(|extension| extension == "pack")
            {
                let copy = objects.join("pack").join(name);
                fs::copy(file, &copy).expect("copied");
                let copy = copy.to_str().expect("text");
                self.objects.git("repository", &["index-pack", copy]);
            } else if is_loose_object(file) {
                let start = file.parent().and_then(Path::file_name).expect("a name");
                let directory = objects.join(start);
                fs::create_dir_all(&directory).expect("a directory");
                fs::copy(file, directory.join(name)).expect("copied");
            }
        }
        let print = ["cat-file", "--batch", "--batch-all-objects"];
        let printed = self.objects.try_git("repository", &print);
        assert!(printed.status.success(), "{printed:?}");
        printed.stdout
    }
}

fn is_loose_object(file: &Path) -> bool {
    let lengths = [Some(file), file.parent()]
        .map(|part| part.and_then(Path::file_name).map_or(0, OsStr::len));
    lengths == [38, 2]
}

/// Whether a `git` runs below the process `pid`.
fn runs_git(pid: &str) -> bool {
    let mut pids = vec![pid.to_owned()];
    while let Some(pid) = pids.pop() {
        let process = Path::new("/proc").join(&pid);
        let name = fs::read_to_string(process.join("comm")).unwrap_or_default();
        if name.trim_end() == "git" {
            return true;
        }
        let children = fs::read_to_string(process.join("task").join(&pid).join("children"));
        pids.extend(
            children
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned),
        );
    }
    false
}

/// Searches whenever the watching `git` asks for it.
struct Watch {
    looks: Arc<Mutex<Vec<Look>>>,
    asked: PathBuf,
    searching: Option<JoinHandle<()>>,
}

impl Watch {
    fn start(fixture: &Fixture) -> Self {
        let (asked, answered) = (fixture.path("asked"), fixture.path("answered"));
        for pipe in [&asked, &answered, &fixture.path("input-ends")] {
            let mode = Mode::RUSR | Mode::WUSR;
            mknodat(CWD, pipe, FileType::Fifo, mode, 0).expect("a pipe");
        }
        let looks = Arc::<Mutex<Vec<Look>>>::default();
        let searching = thread::spawn({
            let (asked, looks) = (asked.clone(), Arc::clone(&looks));
            let search = Search {
                directory: fixture.path("state/private"),
                objects: Fixture::new(),
            };
            move || {
                loop {
                    let question = fs::read_to_string(&asked).expect("a question");
                    if question.is_empty() {
                        break;
                    }
                    let look = search.look(&question);
                    looks.lock().expect("no panic").push(look);
                    fs::write(&answered, "\n").expect("answered");
                }
            }
        });
        Self {
            looks,
            asked,
            searching: Some(searching),
        }
    }

    /// The looks since the last time.
    fn looks(&self) -> Vec<Look> {
        std::mem::take(&mut *self.looks.lock().expect("no panic"))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // After a failure the search may wait for a program that is gone.
        if !thread::panicking() {
            fs::write(&self.asked, "").expect("told to end");
            let searching = self.searching.take().expect("ended once");
            searching.join().expect("no panic");
        }
    }
}

fn assert_never_on_disk(looks: &[Look]) {
    for look in looks {
        let Look {
            moment, command, ..
        } = look;
        assert!(!look.has_secret, "{moment} {command}");
        for file in &look.files {
            let name = file.file_name().and_then(|name| name.to_str());
            let is_known = matches!(name, Some("HEAD" | "config" | "index" | "attribute-index"));
            assert!(
                is_known || is_loose_object(file),
                "{moment} {command}: {}",
                file.display()
            );
        }
    }
}

impl Fixture {
    async fn watched(&self) -> Result<WorkspaceReads, ReadFailure> {
        self.write("watching-git", WATCHING_GIT);
        self.set_mode("watching-git", 0o755);
        RepositoryReads::open(ReadSettings {
            program: self.path("watching-git").into(),
            ..self.settings()
        })
        .workspace(&self.path("repository"), &self.path("workspace"))
        .await
    }

    fn directory_of_the_read(&self) -> PathBuf {
        fs::read_dir(self.path("state/private/repository-reads"))
            .expect("listed")
            .next()
            .expect("the read's directory")
            .expect("an entry")
            .path()
    }

    /// The kinds of the loose objects that a read has written.
    fn loose_objects(&self) -> Vec<String> {
        let directory = self.directory_of_the_read();
        let git_directory = format!("--git-dir={}", directory.display());
        let mut kinds = Vec::new();
        for entry in fs::read_dir(directory.join("objects")).expect("listed") {
            let entry = entry.expect("an entry");
            let start = entry.file_name().into_string().expect("text");
            if start.len() != 2 {
                continue;
            }
            for object in fs::read_dir(entry.path()).expect("listed") {
                let rest = object.expect("an entry").file_name();
                let id = format!("{start}{}", rest.to_str().expect("text"));
                let kind = self.git("", &[&git_directory, "cat-file", "-t", &id]);
                kinds.push(kind.trim_end().to_owned());
            }
        }
        kinds
    }

    fn hard_link(&self, name: &str) {
        let place = self.path(name);
        fs::create_dir_all(place.parent().expect("a directory")).expect("a directory");
        let _ = fs::remove_file(&place);
        fs::hard_link(self.path("workspace/secret"), place).expect("a hard link");
    }

    /// Puts the secret where the reads are: as a file, as a loose object and in a pack.
    fn plant(&self) -> [PathBuf; 3] {
        let directory = self.directory_of_the_read();
        let plain = directory.join("control");
        fs::write(&plain, SECRET).expect("written");

        let secret = self.path("workspace/secret");
        let secret = secret.to_str().expect("text");
        let store = ["hash-object", "-w", "--no-filters", secret];
        let id = self.git("repository", &store);
        let (start, rest) = id.trim_end().split_at(2);
        let objects = self.path("repository/.git/objects");
        let loose = directory.join("objects").join(start).join(rest);
        fs::create_dir_all(loose.parent().expect("a directory")).expect("a directory");
        fs::copy(objects.join(start).join(rest), &loose).expect("copied");

        fs::copy(secret, self.path("repository/copy")).expect("copied");
        self.commit("repository", "Pack the secret");
        self.git("repository", &["repack", "-a", "-d", "-q"]);
        let pack = fs::read_dir(objects.join("pack"))
            .expect("listed")
            .map(|entry| entry.expect("an entry").path())
            .find(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "pack")
            })
            .expect("a pack");
        let packed = directory.join("objects/pack/control.pack");
        fs::copy(pack, &packed).expect("copied");
        [plain, loose, packed]
    }
}

#[tokio::test]
async fn a_secret_that_the_repository_names_as_a_list_is_never_on_disk() {
    let fixture = Fixture::new();
    fixture.write("workspace/secret", &format!("{SECRET}\nnew.txt\n"));
    fixture.write(
        "workspace/.gitattributes",
        &format!("*.txt note={SECRET}\n"),
    );
    // Its patch is larger than what a pipe holds.
    let large = format!("{SECRET}\n") + &"another line\n".repeat(20_000);
    fixture.write("workspace/changed.txt", &large);
    fixture.git("repository", &["config", "core.excludesFile", "secret"]);
    fixture.hard_link("repository/.git/info/exclude");
    fixture.hard_link("repository/.git/info/attributes");
    let watch = Watch::start(&fixture);

    let reads = fixture.watched().await.expect("the workspace");
    let changes = reads.changes().await.expect("the changes");
    let before_the_patch = watch.looks();
    let patch = reads
        .patch(&path("changed.txt"), None)
        .await
        .expect("a patch");
    let of_the_patch = watch.looks();
    let new_files = reads.new_files().await.expect("the new files");
    reads
        .attributes(&[path("changed.txt")])
        .await
        .expect("attributes");
    reads.new_file(&path("secret")).await.expect("a new file");

    assert_eq!(changes.len(), 3);
    assert!(has_secret(&patch));
    // The rules of the list still count.
    assert_eq!(new_files, [path(".gitattributes"), path("secret")]);
    let while_git_runs = |looks: &[Look], command: &str| {
        looks.iter().any(|look| {
            look.moment == "during"
                && look.git_runs
                && !look.files.is_empty()
                && look.command.contains(command)
        })
    };
    assert!(while_git_runs(&before_the_patch, " hash-object "));
    assert!(while_git_runs(&of_the_patch, " diff "));
    for looks in [before_the_patch, of_the_patch, watch.looks()] {
        assert_never_on_disk(&looks);
    }
    assert_eq!(fixture.loose_objects(), ["tree"]);

    drop(reads);
    drop(watch);
    assert_eq!(fixture.left(), 0);
}

#[tokio::test]
async fn the_search_finds_a_secret_that_is_on_the_disk() {
    let fixture = Fixture::new();
    fixture.write("workspace/secret", &format!("{SECRET}\n"));
    let watch = Watch::start(&fixture);
    let reads = fixture.watched().await.expect("the workspace");
    assert_never_on_disk(&watch.looks());

    let planted = fixture.plant();
    for file in &planted[1..] {
        assert!(
            !has_secret(&fs::read(file).expect("content")),
            "not compressed"
        );
    }
    let aside = planted.clone().map(|file| {
        let name = file.file_name().expect("a name").to_owned();
        let aside = fixture.path("marks").join(name);
        fs::rename(&file, &aside).expect("moved");
        aside
    });
    for (file, aside) in planted.iter().zip(&aside) {
        fs::rename(aside, file).expect("moved");
        reads
            .commits()
            .commit(reads.head())
            .await
            .expect("a commit");
        fs::rename(file, aside).expect("moved");

        let looks = watch.looks();
        let moments: Vec<_> = looks.iter().map(|look| look.moment.as_str()).collect();
        assert_eq!(moments, ["before", "during", "after"]);
        for look in &looks {
            assert!(look.has_secret, "{} {}", look.moment, file.display());
        }
    }
    reads
        .commits()
        .commit(reads.head())
        .await
        .expect("a commit");
    assert_never_on_disk(&watch.looks());
}

#[tokio::test]
async fn a_secret_in_place_of_a_file_of_the_repository_is_never_on_disk() {
    for name in [
        "repository/.git/shallow",
        "repository/.git/worktrees/workspace/index",
    ] {
        let fixture = Fixture::new();
        fixture.write("workspace/secret", &format!("{SECRET}\n"));
        fixture.hard_link(name);
        let watch = Watch::start(&fixture);

        let failed = match fixture.watched().await {
            Ok(reads) => reads.changes().await.is_err(),
            Err(_) => true,
        };

        assert!(failed, "{name}");
        let looks = watch.looks();
        assert!(!looks.is_empty(), "{name}");
        assert_never_on_disk(&looks);
        assert_eq!(fixture.left(), 0, "{name}");
    }
}
