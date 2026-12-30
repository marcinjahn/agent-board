use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use super::super::test_support::{
    DAY, Fixture, OLD, assert_is_temporary, name, nothing_present, now,
};
use super::super::{Criteria, Extent, select};
use super::*;

const RECENT: Duration = Duration::from_mins(5);

/// Every kind of entry with everything that goes with it.
const ENTRIES: [(&str, &[&str]); 9] = [
    (
        "session/s1",
        &[
            "state/sessions/s1.json",
            "state/images/s1-host",
            "state/images/s1-host/image",
            "state/boards/s1.json",
            "state/lifelines/s1",
        ],
    ),
    (
        "registration-record/record",
        &["state/sessions/record.json"],
    ),
    (
        "images/left",
        &["state/images/left", "state/images/left/image"],
    ),
    ("lifeline/line", &["state/lifelines/line"]),
    (
        "watcher/w1",
        &["state/watchers/w1", "state/watchers/w1/mark"],
    ),
    ("layout/7", &["state/layouts/7.json"]),
    ("unfinished-write/boards/s1.tmp", &["state/boards/s1.tmp"]),
    (
        "session-host/idle",
        &["run/idle.lock", "run/idle.sock", "run/idle.error"],
    ),
    (
        "opening-mark/0123456789abcdef0123456789abcdef",
        &["run/.0123456789abcdef0123456789abcdef.opening"],
    ),
];

/// Everything of [`ENTRIES`] beside things that stay.
fn everything() -> Fixture {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    fixture.session("fresh", RECENT);
    fixture.file("state/sessions/record.json", "{}", OLD);
    for host in ["s1-host", "fresh-host", "left"] {
        fixture.file(format!("state/images/{host}/image"), "12345", OLD);
        fixture.set_age(&format!("state/images/{host}"), OLD);
    }
    fixture.file("state/lifelines/line", "", OLD);
    fixture.file("state/watchers/w1/mark", "", OLD);
    fixture.set_age("state/watchers/w1", OLD);
    fixture.file("state/layouts/7.json", "{}", OLD);
    fixture.file("state/boards/s1.tmp", "{", OLD);
    fixture.file("run/idle.lock", "", OLD);
    fixture.socket("run/idle.sock", OLD);
    fixture.file("run/idle.error", "failed", OLD);
    fixture.file("run/.0123456789abcdef0123456789abcdef.opening", "", OLD);
    for stays in [
        "state/events.jsonl",
        "state/events.jsonl.1",
        "state/recent-directories.json",
        "state/server.lock",
        "outside/file",
    ] {
        fixture.file(stays, "kept", OLD);
    }
    fixture
}

fn selected(fixture: &Fixture) -> Selection {
    let criteria = Criteria {
        older_than: DAY,
        now: now(),
        extent: Extent::Everything,
    };
    select(&fixture.directories(), &criteria, &nothing_present()).unwrap()
}

fn ids<const N: usize>(ids: [&str; N]) -> BTreeSet<String> {
    ids.map(str::to_owned).into()
}

fn remove_in(fixture: &Fixture, selection: &Selection, ids: &BTreeSet<String>) -> Outcome {
    remove_while_starting(fixture, selection, ids, None).0
}

/// Removes while a start under the name `starting` is remembered, and also returns the sessions
/// that were told to be removed.
fn remove_while_starting(
    fixture: &Fixture,
    selection: &Selection,
    ids: &BTreeSet<String>,
    starting: Option<&str>,
) -> (Outcome, Vec<String>) {
    let directories = fixture.directories();
    assert_is_temporary(directories.state());
    assert_is_temporary(directories.runtime().unwrap().path());
    let mut told = Vec::new();
    let outcome = remove(
        &directories,
        selection,
        ids,
        |name| starting == Some(name.as_str()),
        |sid| told.push(sid.to_owned()),
    );
    (outcome, told)
}

fn removed(outcome: &Outcome) -> Vec<String> {
    outcome.removed.iter().map(Entry::id).collect()
}

fn kept(id: &str, reason: &str) -> Kept {
    Kept {
        id: id.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Selects in `fixture`, lets `meanwhile` happen, and tells what became of the entry `id`, of
/// which nothing may be touched.
fn stays<Held>(fixture: &Fixture, id: &str, meanwhile: impl FnOnce(&Fixture) -> Held) -> Outcome {
    let selection = selected(fixture);
    let _held = meanwhile(fixture);
    let before = fixture.tree_of_files();

    let (outcome, told) = remove_while_starting(fixture, &selection, &ids([id]), None);

    assert_eq!(removed(&outcome), [""; 0]);
    assert_eq!(told, [""; 0]);
    assert_eq!(fixture.tree_of_files(), before);
    outcome
}

fn without(
    fixture: &Fixture,
    mut tree: BTreeMap<PathBuf, String>,
    paths: &[&str],
) -> BTreeMap<PathBuf, String> {
    for path in paths {
        assert!(tree.remove(&fixture.root().join(path)).is_some(), "{path}");
    }
    tree
}

/// Takes away the permission to write in `directory`. False for root, whom that does not stop.
fn make_read_only(fixture: &Fixture, directory: &str) -> bool {
    set_mode(fixture, directory, 0o500);
    let probe = fixture.root().join(directory).join("probe");
    let is_stopped = fs::write(&probe, "").is_err();
    if !is_stopped {
        fs::remove_file(probe).unwrap();
    }
    is_stopped
}

fn set_mode(fixture: &Fixture, directory: &str, mode: u32) {
    fs::set_permissions(fixture.root().join(directory), Permissions::from_mode(mode)).unwrap();
}

#[test]
fn an_entry_goes_with_all_that_is_its_own_and_nothing_else() {
    for (id, paths) in ENTRIES {
        let fixture = everything();
        let selection = selected(&fixture);
        let before = fixture.tree_of_files();

        let outcome = remove_in(&fixture, &selection, &ids([id]));

        assert_eq!(removed(&outcome), [id]);
        assert_eq!((outcome.kept, outcome.failed), (vec![], vec![]), "{id}");
        assert_eq!(
            fixture.tree_of_files(),
            without(&fixture, before, paths),
            "{id}"
        );
    }
}

#[test]
fn everything_selected_goes_at_once_and_each_session_is_told() {
    let fixture = everything();
    let selection = selected(&fixture);
    let all: BTreeSet<_> = selection.entries().iter().map(Entry::id).collect();

    let (outcome, told) = remove_while_starting(&fixture, &selection, &all, None);

    assert_eq!(removed(&outcome).into_iter().collect::<BTreeSet<_>>(), all);
    assert_eq!(outcome.bytes(), selection.bytes());
    assert_eq!(told, ["s1"]);
    assert!(selected(&fixture).entries().is_empty());
    assert!(fixture.root().join("state/boards/fresh.json").exists());
}

#[test]
fn ids_that_are_not_selected_remove_nothing() {
    let fixture = everything();
    let selection = selected(&fixture);
    let before = fixture.tree();

    for ids in [
        ids([]),
        ids(["session/fresh", "session/unknown"]),
        ids(["session/../../outside/file", "layout/../layouts/7"]),
    ] {
        let outcome = remove_in(&fixture, &selection, &ids);
        assert_eq!(removed(&outcome), [""; 0]);
        assert_eq!((outcome.kept, outcome.failed), (vec![], vec![]));
    }
    assert_eq!(fixture.tree(), before);
}

#[test]
fn a_session_whose_lifeline_is_held_by_now_stays() {
    let outcome = stays(&everything(), "session/s1", |fixture| {
        fixture.hold_lifeline("s1")
    });
    assert_eq!(outcome.kept, [kept("session/s1", "its lifeline is held")]);
}

#[test]
fn a_leftover_lifeline_that_is_held_by_now_stays() {
    let outcome = stays(&everything(), "lifeline/line", |fixture| {
        fixture.hold_lifeline("line")
    });
    assert_eq!(
        outcome.kept,
        [kept("lifeline/line", "its lifeline is held")]
    );
}

#[test]
fn a_session_whose_session_host_is_there_by_now_stays() {
    let outcome = stays(&everything(), "session/s1", |fixture| {
        let directories = fixture.directories();
        directories.runtime().unwrap().claim(&name("s1-host"))
    });
    assert_eq!(
        outcome.kept,
        [kept("session/s1", "session host s1-host is there")]
    );
}

#[test]
fn runtime_files_whose_name_is_claimed_by_now_stay() {
    let outcome = stays(&everything(), "session-host/idle", |fixture| {
        let directories = fixture.directories();
        directories.runtime().unwrap().claim(&name("idle"))
    });
    assert_eq!(
        outcome.kept,
        [kept("session-host/idle", "its name is claimed")]
    );
}

#[test]
fn images_whose_session_host_is_there_by_now_stay() {
    let outcome = stays(&everything(), "images/left", |fixture| {
        let directories = fixture.directories();
        directories.runtime().unwrap().claim(&name("left"))
    });
    assert_eq!(
        outcome.kept,
        [kept("images/left", "session host left is there")]
    );
}

#[test]
fn what_is_kept_under_a_name_that_is_being_started_stays() {
    let fixture = everything();
    let selection = selected(&fixture);
    let before = fixture.tree();

    for (starting, id, reason) in [
        ("s1-host", "session/s1", "session host s1-host is starting"),
        ("left", "images/left", "session host left is starting"),
        ("idle", "session-host/idle", "it is starting"),
    ] {
        let (outcome, told) =
            remove_while_starting(&fixture, &selection, &ids([id]), Some(starting));
        assert_eq!(removed(&outcome), [""; 0]);
        assert_eq!(outcome.kept, [kept(id, reason)]);
        assert_eq!(told, [""; 0]);
    }
    assert_eq!(fixture.tree(), before);
}

#[test]
fn the_runtime_files_of_a_session_that_stays_stay_with_it() {
    let fixture = everything();
    let selection = selected(&fixture);
    let _held = fixture.hold_lifeline("s1");
    let before = fixture.tree();

    let both = ids(["session/s1", "session-host/s1-host"]);
    let outcome = remove_in(&fixture, &selection, &both);

    assert_eq!(removed(&outcome), [""; 0]);
    assert_eq!(outcome.kept.len(), 2);
    assert_eq!(fixture.tree(), before);
}

#[test]
fn an_entry_written_to_meanwhile_stays() {
    for (id, path) in [
        ("session/s1", "state/boards/s1.json"),
        ("session/s1", "state/sessions/s1.json"),
        ("session/s1", "state/images/s1-host"),
        ("session/s1", "state/lifelines/s1"),
        ("registration-record/record", "state/sessions/record.json"),
        ("images/left", "state/images/left"),
        ("watcher/w1", "state/watchers/w1"),
        ("layout/7", "state/layouts/7.json"),
        (
            "opening-mark/0123456789abcdef0123456789abcdef",
            "run/.0123456789abcdef0123456789abcdef.opening",
        ),
    ] {
        let outcome = stays(&everything(), id, |fixture| {
            fixture.set_age(path, Duration::ZERO);
        });
        assert_eq!(
            outcome.kept,
            [kept(id, "it has changed meanwhile")],
            "{path}"
        );
    }
}

#[test]
fn a_session_that_got_a_registration_record_meanwhile_stays() {
    let fixture = Fixture::new();
    fixture.board("s1", None, OLD);
    let outcome = stays(&fixture, "session/s1", |fixture| {
        fixture.file("state/sessions/s1.json", "{}", Duration::ZERO);
    });
    assert_eq!(
        outcome.kept,
        [kept("session/s1", "it has changed meanwhile")]
    );
}

#[test]
fn a_board_replaced_by_a_symlink_stays_with_what_it_leads_to() {
    let outcome = stays(&everything(), "session/s1", |fixture| {
        fs::remove_file(fixture.root().join("state/boards/s1.json")).unwrap();
        fixture.symlink("state/boards/s1.json", "outside/file", OLD);
    });
    assert_eq!(
        outcome.kept,
        [kept("session/s1", "it has changed meanwhile")]
    );
}

#[test]
fn nothing_goes_through_a_directory_replaced_by_a_symlink() {
    let fixture = everything();
    let outcome = stays(&fixture, "session/s1", |fixture| {
        let root = fixture.root();
        fs::rename(root.join("state/boards"), root.join("outside/boards")).unwrap();
        fixture.symlink("state/boards", "outside/boards", OLD);
    });
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(outcome.failed[0].id, "session/s1");
}

#[test]
fn a_symlink_in_a_watcher_directory_goes_and_what_it_leads_to_stays() {
    let fixture = everything();
    fixture.file("outside/tree/file", "kept", OLD);
    fixture.symlink("state/watchers/w1/link", "outside/tree", OLD);
    fixture.set_age("state/watchers/w1", OLD);
    let selection = selected(&fixture);
    let before = fixture.tree_of_files();

    let outcome = remove_in(&fixture, &selection, &ids(["watcher/w1"]));

    assert_eq!(removed(&outcome), ["watcher/w1"]);
    let gone = [
        "state/watchers/w1",
        "state/watchers/w1/mark",
        "state/watchers/w1/link",
    ];
    assert_eq!(fixture.tree_of_files(), without(&fixture, before, &gone));
}

#[test]
fn a_part_that_is_gone_already_does_not_keep_the_rest() {
    let fixture = everything();
    let selection = selected(&fixture);
    fs::remove_file(fixture.root().join("state/sessions/s1.json")).unwrap();
    fs::remove_file(fixture.root().join("run/idle.sock")).unwrap();

    let both = ids(["session/s1", "session-host/idle"]);
    let outcome = remove_in(&fixture, &selection, &both);

    assert_eq!(removed(&outcome), ["session/s1", "session-host/idle"]);
    assert!(!fixture.root().join("state/boards/s1.json").exists());
    assert!(!fixture.root().join("run/idle.lock").exists());
}

#[test]
fn an_entry_that_is_gone_altogether_is_kept_as_already_gone() {
    for (id, paths) in ENTRIES {
        let outcome = stays(&everything(), id, |fixture| {
            for path in paths {
                let path = fixture.root().join(path);
                if path.is_dir() {
                    fs::remove_dir_all(path).unwrap();
                } else if path.exists() {
                    fs::remove_file(path).unwrap();
                }
            }
        });
        assert_eq!(outcome.kept, [kept(id, "already gone")]);
    }
}

#[test]
fn an_entry_that_cannot_be_removed_is_named_and_the_others_go() {
    let fixture = everything();
    let selection = selected(&fixture);
    if !make_read_only(&fixture, "state/layouts") {
        return;
    }

    let all: BTreeSet<_> = ENTRIES.map(|(id, _)| id.to_owned()).into();
    let outcome = remove_in(&fixture, &selection, &all);
    set_mode(&fixture, "state/layouts", 0o700);

    let failed: Vec<_> = outcome.failed.iter().map(|failed| &failed.id).collect();
    assert_eq!(failed, ["layout/7"]);
    assert_eq!(outcome.removed.len(), ENTRIES.len() - 1);
    assert!(fixture.root().join("state/layouts/7.json").exists());
}

#[test]
fn a_session_whose_removal_stopped_after_its_record_is_selected_again() {
    let fixture = everything();
    let selection = selected(&fixture);
    if !make_read_only(&fixture, "state/boards") {
        return;
    }

    let session = ids(["session/s1"]);
    let (outcome, told) = remove_while_starting(&fixture, &selection, &session, None);
    set_mode(&fixture, "state/boards", 0o700);

    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(told, [""; 0]);
    assert!(!fixture.root().join("state/sessions/s1.json").exists());
    assert!(fixture.root().join("state/lifelines/s1").exists());
    let outcome = remove_in(&fixture, &selected(&fixture), &session);
    assert_eq!(removed(&outcome), ["session/s1"]);
}
