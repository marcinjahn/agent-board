//! A link that takes the place of a working file, or of a directory on the way to it, is never
//! followed, whenever it does so.

use std::fs;
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use rustix::fs::{CWD, RenameFlags, renameat_with};

use super::super::{Lines, NewFile, ReadSettings, RepositoryReads, WorkspaceReads};
use super::fixture::{Fixture, path};

const OUTSIDE: &str = "content-from-elsewhere";
/// More lines than any file of the workspace has.
const LINES_OUTSIDE: usize = 500;

/// A file and a directory of the workspace, with links to others outside in `aside`.
fn with_links_aside() -> Fixture {
    let fixture = Fixture::new();
    fs::create_dir(fixture.path("workspace/directory")).expect("a directory");
    fixture.write("workspace/directory/file", "before\n");
    fixture.commit("workspace", "directory");
    fixture.write("workspace/changed.txt", "inside\n");
    fixture.write("workspace/directory/file", "inside\n");
    fixture.write("workspace/directory/new", "inside\n");
    fixture.write("workspace/.gitignore", "ignored\n");
    fixture.write("workspace/.gitattributes", "*.txt linguist-generated\n");
    fixture.write("workspace/ignored", "inside\n");
    fixture.write("workspace/fresh.txt", "inside\n");

    fs::create_dir(fixture.path("elsewhere")).expect("a directory");
    let outside = format!("{OUTSIDE}\n").repeat(LINES_OUTSIDE);
    for name in ["changed.txt", "file", "new", "only-elsewhere"] {
        fixture.write(&format!("elsewhere/{name}"), &outside);
    }
    fixture.write("elsewhere/.gitignore", "fresh.txt\n");
    fixture.write("elsewhere/.gitattributes", "* filter=elsewhere\n");
    fs::create_dir(fixture.path("aside")).expect("a directory");
    for (name, target) in [
        ("changed.txt", "changed.txt"),
        (".gitignore", ".gitignore"),
        (".gitattributes", ".gitattributes"),
        ("directory", ""),
    ] {
        let target = fixture.path("elsewhere").join(target);
        symlink(target, fixture.path("aside").join(name)).expect("a link");
    }
    fixture
}

const SWAPPED: [&str; 4] = ["changed.txt", ".gitignore", ".gitattributes", "directory"];

/// Everything that a read tells of the working files, as text.
async fn told(reads: &WorkspaceReads) -> String {
    let paths = [path("changed.txt"), path("directory/file")];
    let mut patches = Vec::new();
    for path in &paths {
        let patch = reads.patch(path, None).await.expect("a patch");
        patches.push(String::from_utf8_lossy(&patch).into_owned());
    }
    format!(
        "{:#?}\n{:#?}\n{:#?}\n{patches:#?}",
        reads.changes().await.expect("the changes"),
        reads.new_files().await.expect("the new files"),
        reads.attributes(&paths).await.expect("attributes"),
    )
}

/// The links are in place during every call of `git`, and away whenever the server itself looks. So
/// a `git` that opened anything by its path would tell something else.
#[tokio::test]
async fn git_opens_no_working_file_by_its_path() {
    let fixture = with_links_aside();
    let calm = told(&fixture.workspace().await).await;
    let swap = |from: &str, to: &str| {
        SWAPPED
            .map(|name| {
                let place = |directory: &str| fixture.path(directory).join(name);
                format!(
                    "mv -T '{0}' '{1}'; mv -T '{2}' '{0}'\n",
                    place("workspace").display(),
                    place(to).display(),
                    place(from).display(),
                )
            })
            .concat()
    };
    fs::create_dir(fixture.path("held")).expect("a directory");
    let program = fixture.script(
        "swapping-git",
        &format!(
            "{}cat '{}' '{}' >> '{}'\ngit \"$@\"\nstatus=$?\n{}exit \"$status\"",
            swap("aside", "held"),
            fixture.path("workspace/changed.txt").display(),
            fixture.path("workspace/directory/file").display(),
            fixture.path("seen").display(),
            swap("held", "aside"),
        ),
    );
    let reads = RepositoryReads::open(ReadSettings {
        program: program.into(),
        ..fixture.settings()
    });

    let read = reads
        .workspace(&fixture.path("repository"), &fixture.path("workspace"))
        .await
        .expect("the workspace");

    assert_eq!(told(&read).await, calm);
    assert!(calm.contains("+inside"));
    let seen = fs::read_to_string(fixture.path("seen")).expect("the links were in place");
    let calls = seen.lines().count() / (2 * LINES_OUTSIDE);
    assert!(
        calls > 5 && seen.lines().all(|line| line == OUTSIDE),
        "{calls}"
    );
}

/// Keeps exchanging the files with the links until told to stop, then puts the files back.
fn keep_swapping(fixture: &Fixture, stop: &AtomicBool, swaps: &AtomicUsize) {
    let exchange = |name: &str| {
        renameat_with(
            CWD,
            fixture.path("workspace").join(name),
            CWD,
            fixture.path("aside").join(name),
            RenameFlags::EXCHANGE,
        )
        .expect("exchanged");
    };
    while !stop.load(Ordering::Relaxed) {
        for name in SWAPPED.iter().chain(&SWAPPED) {
            exchange(name);
        }
        swaps.fetch_add(1, Ordering::Relaxed);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn links_that_come_and_go_during_a_read_are_never_followed() {
    const READS: usize = 25;
    let fixture = with_links_aside();
    let (stop, swaps) = (AtomicBool::new(false), AtomicUsize::new(0));
    let runtime = tokio::runtime::Handle::current();

    std::thread::scope(|scope| {
        scope.spawn(|| keep_swapping(&fixture, &stop, &swaps));
        let reading = scope.spawn(|| {
            runtime.block_on(async {
                for _ in 0..READS {
                    assert_nothing_from_elsewhere(&fixture).await;
                }
            });
        });
        let outcome = reading.join();
        stop.store(true, Ordering::Relaxed);
        if let Err(panic) = outcome {
            std::panic::resume_unwind(panic);
        }
    });

    assert!(swaps.load(Ordering::Relaxed) > READS, "too few swaps");
    let through_the_link = fs::read_to_string(fixture.path("aside/changed.txt"));
    assert!(through_the_link.expect("a link").contains(OUTSIDE));
}

async fn assert_nothing_from_elsewhere(fixture: &Fixture) {
    let reads = fixture.workspace().await;
    let told = told(&reads).await;
    assert!(!told.contains(OUTSIDE), "{told}");
    assert!(!told.contains("only-elsewhere"), "{told}");
    assert!(!told.contains("filter: Some"), "{told}");
    // Only the list outside ignores it.
    let new_files = reads.new_files().await.expect("the new files");
    assert!(new_files.contains(&path("fresh.txt")));
    for change in reads.changes().await.expect("the changes") {
        if let Some(Lines::Counted { added, .. }) = change.lines {
            assert!(added < LINES_OUTSIDE as u64, "{change:?}");
        }
    }
    for name in ["changed.txt", "directory/file", "directory/new"] {
        if let Ok(NewFile::File { content, .. }) = reads.new_file(&path(name)).await {
            assert_eq!(content.as_deref(), Some(&b"inside\n"[..]), "{name}");
        }
        if let Ok(size) = reads.size(&path(name)).await {
            assert!(size < LINES_OUTSIDE as u64, "{name}");
        }
    }
}

#[tokio::test]
async fn the_rules_behind_a_link_do_not_count() {
    let fixture = with_links_aside();
    let new_files_and_filter = async || {
        let reads = fixture.workspace().await;
        let attributes = reads
            .attributes(&[path("fresh.txt")])
            .await
            .expect("attributes");
        let new_files = reads.new_files().await.expect("the new files");
        (
            new_files.contains(&path("fresh.txt")),
            attributes[0].filter.is_some(),
        )
    };
    for name in [".gitignore", ".gitattributes"] {
        fs::rename(
            fixture.path("aside").join(name),
            fixture.path("workspace").join(name),
        )
        .expect("a link");
    }
    assert_eq!(new_files_and_filter().await, (true, false));

    for name in [".gitignore", ".gitattributes"] {
        fs::rename(
            fixture.path("elsewhere").join(name),
            fixture.path("workspace").join(name),
        )
        .expect("a file");
    }
    assert_eq!(new_files_and_filter().await, (false, true));
}
