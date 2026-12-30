use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;

use serde_json::json;

use super::*;
use crate::cleanup::test_support::{
    DAY, Fixture, OLD, assert_is_temporary, board, name, nothing_present, now, set_modified,
};

const WEEK: Duration = Duration::from_hours(24 * 7);

fn a_second_less_than(duration: Duration) -> Duration {
    duration.checked_sub(Duration::from_secs(1)).unwrap()
}

fn criteria(older_than: Duration) -> Criteria {
    Criteria {
        older_than,
        now: now(),
        extent: Extent::Everything,
    }
}

/// Selects, and asserts that this changed nothing.
fn select_in(fixture: &Fixture, criteria: &Criteria, present: &Present) -> Selection {
    select_from(fixture, &fixture.directories(), criteria, present)
}

fn select_from(
    fixture: &Fixture,
    directories: &Directories,
    criteria: &Criteria,
    present: &Present,
) -> Selection {
    assert_is_temporary(directories.state());
    if let Some(runtime) = directories
        .runtime()
        .filter(|runtime| runtime.path().exists())
    {
        assert_is_temporary(runtime.path());
    }
    let before = fixture.tree();
    let selection = select(directories, criteria, present).unwrap();
    assert_eq!(fixture.tree(), before);
    selection
}

fn ids(selection: &Selection) -> Vec<String> {
    selection.entries().iter().map(Entry::id).collect()
}

fn unclear(selection: &Selection) -> Vec<&str> {
    let unclear = selection.unclear().iter();
    unclear.map(|unclear| unclear.name.as_str()).collect()
}

/// What goes of everything a week old, with nothing present.
fn ids_after_a_week(fixture: &Fixture) -> Vec<String> {
    ids(&select_in(fixture, &criteria(WEEK), &nothing_present()))
}

#[test]
fn a_dead_session_goes_with_its_record_and_lifeline() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), ["session/s1", "session-host/s1-host"]);

    let entry = &selection.entries()[0];
    assert_eq!(entry.kind(), Kind::SESSION);
    assert_eq!(entry.name(), "s1");
    assert_eq!(entry.last_changed(), now() - OLD);
    let Target::Session {
        owned, lifeline, ..
    } = &entry.target
    else {
        panic!("not a session: {entry:?}");
    };
    assert_eq!(owned.len(), 1);
    assert!(owned[0].holds_something() && lifeline.holds_something());
    let board = fs::metadata(fixture.root().join("state/boards/s1.json")).unwrap();
    assert_eq!(entry.bytes(), board.len() + 2);
}

#[test]
fn a_dead_session_needs_neither_a_record_nor_a_lifeline_nor_a_link() {
    let fixture = Fixture::new();
    fixture.board("bare", None, OLD);
    fixture.board("with-lifeline", None, OLD);
    fixture.file("state/lifelines/with-lifeline", "", OLD);
    fixture.board("with-record", None, OLD);
    fixture.file("state/sessions/with-record.json", "{}", OLD);
    assert_eq!(
        ids_after_a_week(&fixture),
        [
            "session/bare",
            "session/with-lifeline",
            "session/with-record"
        ]
    );
}

#[test]
fn an_archived_dead_session_goes_like_any_other() {
    let fixture = Fixture::new();
    let mut archived = board();
    archived["session"]["archived"] = json!(true);
    fixture.board_of("s1", &archived, OLD);
    fixture.board("s2", None, WEEK);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), ["session/s1", "session/s2"]);
    let archived: Vec<_> = selection.entries().iter().map(Entry::is_archived).collect();
    assert_eq!(archived, [true, false]);
}

#[test]
fn a_dead_session_with_a_pause_stays_with_all_that_is_its_own_and_is_counted() {
    let fixture = Fixture::new();
    fixture.session("paused", OLD);
    let mut paused = board();
    paused["session"]["pause"] = json!({
        "askedAt": "2023-10-01T10:00:00.000Z",
        "forced": false,
        "everTyped": false,
        "workedAgain": false,
        "pausedAt": "2023-10-01T10:05:00.000Z",
    });
    paused["link"] =
        json!({"name": "paused-host", "programPid": 1, "location": "host", "cwd": "/made/up"});
    fixture.board_of("paused", &paused, OLD);
    let mut unreadable = board();
    unreadable["session"]["pause"] = json!({"state": "paused"});
    fixture.board_of("unreadable", &unreadable, OLD);
    let mut silenced = board();
    silenced["session"]["silenced"] = json!({"since": "2023-10-01T10:00:00.000Z"});
    fixture.board_of("silenced", &silenced, OLD);

    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());

    assert_eq!(ids(&selection), ["session/silenced", "session/unreadable"]);
    assert_eq!(selection.paused_kept(), 1);
}

#[test]
fn nothing_of_a_live_session_goes() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    let mut present = nothing_present();
    present.live.insert("s1".to_owned());
    assert_eq!(
        ids(&select_in(&fixture, &criteria(WEEK), &present)),
        [""; 0]
    );
}

#[test]
fn nothing_of_a_session_whose_host_is_there_goes() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    let mut present = nothing_present();
    present.session_hosts = SessionHosts::There([name("s1-host")].into());
    let selection = select_in(&fixture, &criteria(WEEK), &present);
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), [""; 0]);
}

#[test]
fn nothing_of_a_session_whose_start_is_remembered_goes_though_its_host_is_not_there() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    let mut present = nothing_present();
    present.starting.insert(name("s1-host"));
    assert_eq!(
        ids(&select_in(&fixture, &criteria(WEEK), &present)),
        [""; 0]
    );
}

#[test]
fn a_linked_session_stays_unclear_when_there_is_no_telling_which_hosts_are_there() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    fixture.board("unlinked", None, OLD);
    let mut present = nothing_present();
    present.session_hosts = SessionHosts::CannotTell("no answer".to_owned());
    let selection = select_in(&fixture, &criteria(WEEK), &present);
    assert_eq!(ids(&selection), ["session/unlinked"]);
    assert_eq!(unclear(&selection), ["s1"]);
    assert!(selection.unclear()[0].reason.contains("no answer"));
}

#[test]
fn a_linked_session_stays_unclear_without_a_runtime_directory() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    let directories = fixture.directories_at("state", None);
    let selection = select_from(&fixture, &directories, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["s1"]);
}

#[test]
fn a_session_whose_lifeline_cannot_be_probed_stays_unclear() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    let mut present = nothing_present();
    present
        .unprobed
        .insert("s1".to_owned(), "permission denied".to_owned());
    let selection = select_in(&fixture, &criteria(WEEK), &present);
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["s1"]);
}

#[test]
fn a_session_goes_from_exactly_the_age_on() {
    let fixture = Fixture::new();
    fixture.session("at-the-age", WEEK);
    fixture.session("a-second-less", a_second_less_than(WEEK));
    fixture.session("young", DAY);
    assert_eq!(
        ids_after_a_week(&fixture),
        ["session/at-the-age", "session-host/at-the-age-host"]
    );
}

#[test]
fn what_is_kept_for_a_board_that_stays_is_no_leftover_however_old() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    fixture.set_age("state/boards/s1.json", DAY);
    assert_eq!(ids_after_a_week(&fixture), [""; 0]);
}

#[test]
fn a_session_with_a_file_changed_within_the_last_minute_stays_whatever_the_age() {
    for file in ["boards/s1.json", "sessions/s1.json", "lifelines/s1"] {
        let fixture = Fixture::new();
        fixture.session("s1", OLD);
        let file = format!("state/{file}");
        fixture.set_age(&file, Duration::from_mins(1));
        let selection = select_in(&fixture, &criteria(Duration::ZERO), &nothing_present());
        assert_eq!(ids(&selection), [""; 0], "{file}");

        fixture.set_age(&file, Duration::from_secs(61));
        let selection = select_in(&fixture, &criteria(Duration::ZERO), &nothing_present());
        assert_eq!(
            ids(&selection),
            ["session/s1", "session-host/s1-host"],
            "{file}"
        );
    }
}

#[test]
fn a_time_in_the_future_is_no_age() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    fixture.file("state/layouts/7.json", "{}", OLD);
    for file in ["state/boards/s1.json", "state/layouts/7.json"] {
        set_modified(fixture.root().join(file).as_os_str(), now() + OLD);
    }
    let selection = select_in(&fixture, &criteria(Duration::ZERO), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
}

#[test]
fn nothing_of_a_session_whose_board_cannot_be_read_goes() {
    let fixture = Fixture::new();
    fixture.session("s1", OLD);
    fixture.file("state/boards/s1.json", "{\"session\": ", OLD);
    fixture.session("young", DAY);
    fixture.file("state/boards/young.json", "", DAY);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["s1"]);
}

#[test]
fn a_session_whose_link_cannot_be_read_stays_unclear() {
    let fixture = Fixture::new();
    fixture.board("path", Some("../../x"), OLD);
    let mut malformed = board();
    malformed["link"] = json!("s1-host");
    fixture.board_of("malformed", &malformed, OLD);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["malformed", "path"]);
}

#[test]
fn a_board_belongs_to_the_session_its_file_is_named_after() {
    let fixture = Fixture::new();
    let mut other = board();
    other["sid"] = json!("other");
    other["session"]["id"] = json!("other");
    fixture.board_of("s1", &other, OLD);
    fixture.board("other", None, DAY);
    fixture.file("state/sessions/other.json", "{}", OLD);
    assert_eq!(ids_after_a_week(&fixture), ["session/s1"]);
}

#[test]
fn dead_sessions_come_oldest_first_and_then_the_leftovers() {
    let fixture = Fixture::new();
    fixture.board("a", None, WEEK);
    fixture.board("c", None, OLD);
    fixture.board("b", None, OLD);
    fixture.file("state/sessions/z.json", "{}", OLD);
    fixture.file("state/sessions/y.json", "{}", OLD);
    let everything = criteria(WEEK);
    let selection = select_in(&fixture, &everything, &nothing_present());
    assert_eq!(
        ids(&selection),
        [
            "session/b",
            "session/c",
            "session/a",
            "registration-record/y",
            "registration-record/z",
        ]
    );
    let dead_sessions = Criteria {
        extent: Extent::DeadSessionsOnly,
        ..everything
    };
    let selection = select_in(&fixture, &dead_sessions, &nothing_present());
    assert_eq!(ids(&selection), ["session/b", "session/c", "session/a"]);
}

/// Every kind of leftover once.
fn leftovers(age: Duration) -> Fixture {
    let fixture = Fixture::new();
    fixture.file("state/sessions/record.json", "{}", age);
    fixture.file("state/images/host/image", "12345", age);
    fixture.set_age("state/images/host", age);
    fixture.file("state/lifelines/line", "", age);
    fixture.file("state/watchers/watcher/mark", "", age);
    fixture.set_age("state/watchers/watcher", age);
    fixture.file("state/layouts/7.json", "{}", age);
    fixture.file("state/boards/s1.tmp", "{", age);
    fixture.file("state/sessions/s1.json.tmp", "{", age);
    fixture.file("state/layouts/7.tmp", "{", age);
    fixture.file("state/recent-directories.tmp", "{", age);
    fixture.socket("run/host.sock", age);
    fixture.file("run/host.lock", "", age);
    fixture.file("run/host.error", "failed", age);
    fixture.file("run/.host.error.12", "fai", age);
    fixture.file("run/host.record", "{}", age);
    fixture.file("run/.host.record.12", "{", age);
    fixture.file("run/.0123456789abcdef0123456789abcdef.opening", "", age);
    fixture
}

const LEFTOVERS: [&str; 11] = [
    "registration-record/record",
    "images/host",
    "lifeline/line",
    "watcher/watcher",
    "layout/7",
    "unfinished-write/boards/s1.tmp",
    "unfinished-write/sessions/s1.json.tmp",
    "unfinished-write/layouts/7.tmp",
    "unfinished-write/recent-directories.tmp",
    "session-host/host",
    "opening-mark/0123456789abcdef0123456789abcdef",
];

#[test]
fn leftovers_go_from_exactly_the_age_on() {
    assert_eq!(ids_after_a_week(&leftovers(WEEK)), LEFTOVERS);
    assert_eq!(
        ids_after_a_week(&leftovers(a_second_less_than(WEEK))),
        [""; 0]
    );
}

#[test]
fn a_cleanup_of_dead_sessions_only_leaves_every_leftover() {
    let dead_sessions = Criteria {
        extent: Extent::DeadSessionsOnly,
        ..criteria(WEEK)
    };
    let selection = select_in(&leftovers(OLD), &dead_sessions, &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
}

#[test]
fn leftovers_changed_within_the_last_minute_stay_whatever_the_age() {
    let of_age = |age| {
        let fixture = leftovers(age);
        ids(&select_in(
            &fixture,
            &criteria(Duration::ZERO),
            &nothing_present(),
        ))
    };
    assert_eq!(of_age(Duration::from_mins(1)), [""; 0]);
    let without_the_watcher: Vec<_> = LEFTOVERS
        .into_iter()
        .filter(|id| *id != "watcher/watcher")
        .collect();
    assert_eq!(of_age(Duration::from_secs(61)), without_the_watcher);
}

#[test]
fn a_watcher_directory_stays_for_an_hour_whatever_the_age() {
    let fixture = Fixture::new();
    fixture.directory("state/watchers/stale", WATCHER_STALE_AFTER);
    fixture.directory(
        "state/watchers/marked",
        a_second_less_than(WATCHER_STALE_AFTER),
    );
    let selection = select_in(&fixture, &criteria(Duration::ZERO), &nothing_present());
    assert_eq!(ids(&selection), ["watcher/stale"]);
}

#[test]
fn a_record_or_lifeline_without_a_board_stays_while_its_key_is_in_use() {
    let fixture = Fixture::new();
    for key in ["live", "unprobed", "hosted", "starting", "linked", "free"] {
        fixture.file(format!("state/sessions/{key}.json"), "{}", OLD);
        fixture.file(format!("state/lifelines/{key}"), "", OLD);
    }
    fixture.board("young", Some("linked"), DAY);
    let mut present = nothing_present();
    present.live.insert("live".to_owned());
    present
        .unprobed
        .insert("unprobed".to_owned(), "no".to_owned());
    present.session_hosts = SessionHosts::There([name("hosted")].into());
    present.starting.insert(name("starting"));
    assert_eq!(
        ids(&select_in(&fixture, &criteria(WEEK), &present)),
        ["registration-record/free", "lifeline/free"]
    );
}

#[test]
fn runtime_files_stay_while_their_name_is_in_use() {
    let fixture = Fixture::new();
    for name in ["hosted", "starting", "linked", "free"] {
        fixture.file(format!("run/{name}.lock"), "", OLD);
    }
    fixture.board("young", Some("linked"), DAY);
    let mut present = nothing_present();
    present.session_hosts = SessionHosts::There([name("hosted")].into());
    present.starting.insert(name("starting"));
    let selection = select_in(&fixture, &criteria(WEEK), &present);
    assert_eq!(ids(&selection), ["session-host/free"]);
    assert_eq!(selection.held_back(), None);

    present.session_hosts = SessionHosts::CannotTell("no answer".to_owned());
    let selection = select_in(&fixture, &criteria(WEEK), &present);
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(
        selection.held_back(),
        Some(&HeldBack {
            names: ["free", "hosted"].map(str::to_owned).into(),
            session_hosts: Some("no answer".to_owned()),
            ..HeldBack::default()
        })
    );
}

#[test]
fn the_record_of_an_ended_shell_goes_by_its_age_and_never_while_its_host_runs() {
    let fixture = Fixture::new();
    fixture.file("run/hosted.record", "{}", OLD);
    fixture.file("run/ended.record", "{}", OLD);
    fixture.file("run/recent.record", "{}", DAY);
    let mut present = nothing_present();
    present.session_hosts = SessionHosts::There([name("hosted")].into());
    let selection = select_in(&fixture, &criteria(WEEK), &present);
    assert_eq!(ids(&selection), ["session-host/ended"]);
}

#[test]
fn the_files_of_a_host_that_only_an_unclear_session_links_are_held_back() {
    let fixture = Fixture::new();
    fixture.file("run/host.lock", "", OLD);
    fixture.board("s1", Some("host"), OLD);
    let mut present = nothing_present();
    present.session_hosts = SessionHosts::CannotTell("no answer".to_owned());
    let selection = select_in(&fixture, &criteria(WEEK), &present);
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["s1"]);
    let held_back = selection.held_back().expect("the files are due");
    assert_eq!(held_back.names, ["host".to_owned()].into());
}

#[test]
fn only_the_runtime_files_of_that_age_go() {
    let fixture = Fixture::new();
    fixture.file("run/host.error", "failed", OLD);
    fixture.file("run/host.lock", "young", DAY);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), ["session-host/host"]);
    assert_eq!(selection.bytes(), 6);
    assert_eq!(selection.entries()[0].last_changed(), now() - OLD);
}

#[test]
fn a_board_whose_link_is_unknown_holds_back_the_files_of_every_session_host() {
    let fixture = Fixture::new();
    fixture.file("run/host.lock", "", OLD);
    fixture.file("state/boards/s1.json", "", DAY);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), [""; 0]);
    let held_back = selection.held_back().expect("the files are due");
    assert_eq!(held_back.names, ["host".to_owned()].into());
    let [cause] = held_back.boards.as_slice() else {
        panic!("not one board: {held_back:?}");
    };
    assert_eq!(cause.name, "s1");
    assert_ne!(cause.reason, "");
}

#[test]
fn a_board_whose_link_is_unknown_holds_nothing_back_when_nothing_else_would_go() {
    let fixture = Fixture::new();
    fixture.file("state/boards/s1.json", "", OLD);
    fixture.file("run/young.lock", "", DAY);
    fixture.file("run/linked.lock", "", OLD);
    fixture.board("s2", Some("linked"), DAY);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["s1"]);
    assert_eq!(selection.held_back(), None);
}

#[test]
fn what_the_rule_does_not_name_is_never_listed() {
    let fixture = Fixture::new();
    for file in [
        "state/events.jsonl",
        "state/events.jsonl.1",
        "state/recent-directories.json",
        "state/server.lock",
        "state/unknown",
        "state/unknown.tmp",
        "state/unknown.d/file.json",
        "state/boards/notes.txt",
        "state/sessions/notes",
        "state/lifelines/notes and more",
        "state/watchers/file",
        "state/watchers/file.tmp",
        "state/layouts/7.txt",
        "run/unknown",
        "run/.unknown.opening",
        "run/0123456789abcdef0123456789abcdef.opening",
        "beside-the-state/notes.txt",
    ] {
        fixture.file(file, "x", OLD);
    }
    assert_eq!(ids_after_a_week(&fixture), [""; 0]);
}

#[test]
fn a_subdirectory_that_is_a_symlink_is_not_looked_into() {
    let fixture = Fixture::new();
    fixture.file("outside/s1.json", &board().to_string(), OLD);
    fixture.file("outside/s1.tmp", "{", OLD);
    fixture.directory("outside/watcher", OLD);
    for directory in ["boards", "sessions", "watchers", "layouts", "lifelines"] {
        fixture.symlink(format!("state/{directory}"), "outside", OLD);
    }
    assert_eq!(ids_after_a_week(&fixture), [""; 0]);
}

#[test]
fn nothing_of_any_session_goes_when_the_boards_are_not_in_a_real_directory() {
    let fixture = Fixture::new();
    fixture.symlink("state/boards", "outside", OLD);
    fixture.file("state/sessions/s1.json", "{}", OLD);
    fixture.file("state/lifelines/s1", "", OLD);
    fixture.file("run/host.lock", "", OLD);
    fixture.file("state/layouts/7.json", "{}", OLD);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), ["layout/7"]);
    let held_back = selection.held_back().expect("the files are due");
    assert_eq!(held_back.names, ["host".to_owned()].into());
    assert!(held_back.boards_directory.is_some());
}

#[test]
fn a_session_stays_unclear_while_a_directory_it_has_files_in_is_a_symlink() {
    for directory in ["sessions", "images", "lifelines"] {
        let fixture = Fixture::new();
        fixture.board("s1", Some("host"), OLD);
        fixture.symlink(format!("state/{directory}"), "outside", OLD);
        let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
        assert_eq!(ids(&selection), [""; 0], "{directory}");
        assert_eq!(unclear(&selection), ["s1"], "{directory}");
    }
}

#[test]
fn an_entry_that_is_a_symlink_stays() {
    let fixture = Fixture::new();
    fixture.file("outside/file", &board().to_string(), OLD);
    fixture.file("outside/directory/file", "x", OLD);
    fixture.set_age("outside/directory", OLD);
    for to in ["file", "directory"] {
        let target = format!("outside/{to}");
        for path in [
            format!("state/boards/{to}.json"),
            format!("state/boards/{to}.tmp"),
            format!("state/sessions/{to}-record.json"),
            format!("state/lifelines/{to}-lifeline"),
            format!("state/images/{to}"),
            format!("state/watchers/{to}"),
            format!("state/layouts/{to}.json"),
            format!("run/{to}.lock"),
        ] {
            fixture.symlink(path, &target, OLD);
        }
    }
    fixture.symlink("state/recent-directories.tmp", "outside/file", OLD);
    fixture.symlink(
        "run/.0123456789abcdef0123456789abcdef.opening",
        "outside/file",
        OLD,
    );
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["directory", "file"]);
}

#[test]
fn a_session_stays_unclear_while_its_record_or_lifeline_is_a_symlink() {
    for file in ["sessions/s1.json", "lifelines/s1"] {
        let fixture = Fixture::new();
        fixture.board("s1", None, OLD);
        fixture.file("outside/file", "x", OLD);
        fixture.symlink(format!("state/{file}"), "outside/file", OLD);
        let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
        assert_eq!(ids(&selection), [""; 0], "{file}");
        assert_eq!(unclear(&selection), ["s1"], "{file}");
    }
}

#[test]
fn both_directories_may_be_reached_through_a_symlink() {
    let fixture = leftovers(OLD);
    fixture.symlink("state-link", "state", OLD);
    fixture.symlink("run-link", "run", OLD);
    let directories = fixture.directories_at("state-link", Some("run-link"));
    let real = fs::canonicalize(fixture.root()).unwrap();
    assert_eq!(directories.state(), real.join("state"));
    assert_eq!(directories.runtime().unwrap().path(), real.join("run"));
    let selection = select_from(&fixture, &directories, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), LEFTOVERS);
}

#[test]
fn directories_that_do_not_exist_hold_nothing_and_are_not_created() {
    let fixture = Fixture::new();
    let directories = fixture.directories_at("state/missing", Some("run/missing"));
    let before = fixture.tree();
    let selection = select(&directories, &criteria(WEEK), &nothing_present()).unwrap();
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(fixture.tree(), before);
}

#[test]
fn names_the_board_never_gives_are_left_alone() {
    let fixture = Fixture::new();
    let names: [&[u8]; 5] = [b"..x", b".hidden", b"two words", b"two\nlines", b"\xff\xfe"];
    for name in names {
        let with = |suffix: &str| [name, suffix.as_bytes()].concat();
        for (directory, file) in [
            ("boards", with(".json")),
            ("boards", with(".tmp")),
            ("sessions", with(".json")),
            ("lifelines", with("")),
            ("layouts", with(".json")),
        ] {
            let path = Path::new("state")
                .join(directory)
                .join(OsStr::from_bytes(&file));
            fixture.file(path, &board().to_string(), OLD);
        }
        for directory in ["state/watchers", "state/images"] {
            fixture.directory(Path::new(directory).join(OsStr::from_bytes(name)), OLD);
        }
        let lock = with(".lock");
        fixture.file(Path::new("run").join(OsStr::from_bytes(&lock)), "", OLD);
    }
    assert_eq!(ids_after_a_week(&fixture), [""; 0]);
}

#[test]
fn an_entry_of_another_type_than_the_board_makes_stays() {
    let fixture = Fixture::new();
    fixture.directory("state/boards/directory.json", OLD);
    fixture.fifo("state/boards/fifo.json", OLD);
    for (directory, suffix) in [
        ("sessions", ".json"),
        ("lifelines", ""),
        ("layouts", ".json"),
    ] {
        fixture.directory(format!("state/{directory}/d{suffix}"), OLD);
        fixture.fifo(format!("state/{directory}/f{suffix}"), OLD);
    }
    fixture.directory("state/boards/d.tmp", OLD);
    fixture.fifo("state/watchers/f", OLD);
    fixture.fifo("state/images/f", OLD);
    fixture.file("state/images/file", "", OLD);
    fixture.fifo("state/recent-directories.tmp", OLD);
    fixture.file("run/file.sock", "", OLD);
    fixture.fifo("run/fifo.lock", OLD);
    fixture.directory("run/.0123456789abcdef0123456789abcdef.opening", OLD);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["directory", "fifo"]);
}

#[test]
fn a_size_is_that_of_the_regular_files_without_following_symlinks() {
    let fixture = Fixture::new();
    fixture.file("outside/large", &"x".repeat(5000), OLD);
    fixture.file("state/watchers/w/one", "1", OLD);
    fixture.file("state/watchers/w/nested/two", "22", OLD);
    fixture.file("state/watchers/w/nested/deeper/three", "333", OLD);
    fixture.symlink("state/watchers/w/file", "outside/large", OLD);
    fixture.symlink("state/watchers/w/nested/directory", "outside", OLD);
    fixture.set_age("state/watchers/w", OLD);
    fixture.file("state/layouts/7.json", "4444", OLD);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    let sizes: Vec<_> = selection.entries().iter().map(Entry::bytes).collect();
    assert_eq!(ids(&selection), ["watcher/w", "layout/7"]);
    assert_eq!(sizes, [6, 4]);
    assert_eq!(selection.bytes(), 10);
}

#[test]
fn the_images_of_a_dead_session_go_with_it_and_count_in_its_size() {
    let fixture = Fixture::new();
    fixture.board("s1", Some("host"), OLD);
    fixture.board("s2", Some("host"), WEEK);
    fixture.file("state/images/host/image", "12345", OLD);
    fixture.set_age("state/images/host", OLD);
    fixture.directory("state/images/left", OLD);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), ["session/s1", "session/s2", "images/left"]);
    let [first, second, _] = selection.entries() else {
        panic!("not three entries");
    };
    assert_eq!(first.bytes(), second.bytes() + 5);
}

#[test]
fn images_are_held_back_while_a_link_is_unknown() {
    let fixture = Fixture::new();
    fixture.board("s1", Some("host"), OLD);
    fixture.directory("state/images/host", OLD);
    fixture.directory("state/images/left", OLD);
    fixture.file("state/boards/broken.json", "", DAY);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), ["session/s1"]);
    let held_back = selection.held_back().expect("the directories are due");
    assert_eq!(held_back.names, ["host", "left"].map(str::to_owned).into());
}

#[test]
fn images_are_held_back_without_a_runtime_directory() {
    let fixture = Fixture::new();
    fixture.directory("state/images/left", OLD);
    let directories = fixture.directories_at("state", None);
    let selection = select_from(&fixture, &directories, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    let held_back = selection.held_back().expect("the directory is due");
    assert_eq!(held_back.names, ["left".to_owned()].into());
    assert!(held_back.session_hosts.is_some());
}

#[test]
fn images_stay_while_their_session_host_is_in_use() {
    let fixture = Fixture::new();
    for name in ["shared", "hosted", "starting", "live-host"] {
        fixture.directory(format!("state/images/{name}"), OLD);
    }
    fixture.board("dead", Some("shared"), OLD);
    fixture.board("young", Some("shared"), DAY);
    fixture.session("live", OLD);
    let mut present = nothing_present();
    present.live.insert("live".to_owned());
    present.session_hosts = SessionHosts::There([name("hosted")].into());
    present.starting.insert(name("starting"));
    let selection = select_in(&fixture, &criteria(WEEK), &present);
    assert_eq!(ids(&selection), ["session/dead"]);
    let Target::Session { owned, .. } = &selection.entries()[0].target else {
        panic!("not a session");
    };
    assert!(!owned.iter().any(Place::holds_something));
}

#[test]
fn a_session_stays_unclear_while_its_images_are_a_symlink() {
    let fixture = Fixture::new();
    fixture.board("s1", Some("host"), OLD);
    fixture.file("outside/images/image", "12345", OLD);
    fixture.symlink("state/images/host", "outside/images", OLD);
    let selection = select_in(&fixture, &criteria(WEEK), &nothing_present());
    assert_eq!(ids(&selection), [""; 0]);
    assert_eq!(unclear(&selection), ["s1"]);
}
