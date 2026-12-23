//! `session-board cleanup` against everything it may look at: each test takes down the whole of
//! the state directory, the runtime directory, the home and a directory outside them, and compares
//! it with what has to be left.
//!
//! Every run goes through [`Board::command`] or the [`Sandbox`], which give it temporary
//! directories of its own, and [`World::new`] checks them before anything is made or run.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod cleanup_world;
mod common;
mod pty;

use std::fs::{self, File, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime};

use board_core::store::Store;
use board_session_host::Size;
use serde_json::{Value, json};
use tempfile::TempDir;

use cleanup_world::{
    DAY, OLD, POPULATED_GONE_HOST, POPULATED_REMOVED, Snapshot, World, board_content,
};
use common::{Board, Output, assert_temporary, assert_temporary_board, wait_until};
use pty::{Asking, FakeSessionHost, PATIENCE, Running, Sandbox, Starting, Terminal};

const QUESTION: &[u8] = b"Remove? [y/N] ";
const SERVER_CANNOT_START: &[u8] = b"The board server cannot start until this is answered.";
const YES: [&str; 2] = ["cleanup", "--yes"];
const BOTH: [Server; 2] = [Server::Running, Server::None];

/// Whether a board server is there to ask, or the command does everything itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Server {
    Running,
    None,
}

impl Server {
    fn board(self) -> Board {
        self.board_with(&[])
    }

    fn board_with(self, env: &[(&str, &str)]) -> Board {
        match self {
            Self::Running => Board::serving_with(env),
            Self::None => Board::without_service(),
        }
    }
}

fn world_of(board: &Board) -> World {
    World::new(
        board.state(),
        board.home(),
        &board.runtime(),
        SystemTime::now(),
    )
}

/// What [`World::populate`] leaves to be removed, the leftovers of both session hosts included.
fn all_populated() -> impl Iterator<Item = &'static str> {
    POPULATED_REMOVED.into_iter().chain([POPULATED_GONE_HOST])
}

fn populated_but<'a>(kept: &'a [&str]) -> impl Iterator<Item = &'static str> + 'a {
    all_populated().filter(|path| !kept.iter().any(|prefix| path.starts_with(prefix)))
}

/// Runs a cleanup that has nothing to fail on, and returns what it wrote.
fn cleaned(board: &Board, world: &World, args: &[&str]) -> Output {
    let output = board.sb(args);
    assert_eq!(output.code, Some(0), "{output:?}");
    world.assert_names_backups(&output.stdout);
    output
}

#[test]
fn the_same_fixture_gives_the_same_listing_and_result_with_and_without_a_server() {
    let now = SystemTime::now();
    let run = |server: Server| {
        let board = server.board();
        let world = World::new(board.state(), board.home(), &board.runtime(), now);
        world.populate();
        let before = world.snapshot();

        let output = cleaned(&board, &world, &YES);

        assert_eq!(output.stderr, "", "{server:?}");
        let after = world.snapshot();
        after.assert_left(&before.without(all_populated()));
        let home = board.home().display().to_string();
        (output.stdout.replace(&home, "[home]"), after)
    };

    let (served, left_by_the_server) = run(Server::Running);
    let (alone, left_alone) = run(Server::None);

    assert_eq!(served, alone);
    left_by_the_server.assert_left(&left_alone);
    for said in [
        "Made up dead",
        "Made up linked",
        "\nStaying, as it cannot be told whether they are in use:\n  unclear\n    ",
        "\nRemoved:\n",
    ] {
        assert!(served.contains(said), "{said:?} is not in: {served}");
    }
    assert!(!served.contains("\nKept:\n"), "{served}");
}

#[test]
fn a_dry_run_changes_nothing_with_a_server_and_without() {
    for server in BOTH {
        let board = server.board();
        let world = world_of(&board);
        world.populate();
        let unchanged = |before: &Snapshot| {
            for args in [
                &["cleanup", "--dry-run"][..],
                &["cleanup", "--dry-run", "--yes"],
            ] {
                let output = cleaned(&board, &world, args);

                assert_eq!(output.stderr, "", "{server:?} {args:?}");
                assert!(output.stdout.contains("Made up dead"), "{}", output.stdout);
                assert_eq!(&world.snapshot(), before, "{server:?} {args:?}");
            }
        };
        assert_eq!(
            world.state("server.lock").exists(),
            server == Server::Running
        );
        unchanged(&world.snapshot());

        if server == Server::None {
            world.state_entry("server.lock", OLD);
            unchanged(&world.snapshot());
        }
    }
}

#[test]
fn a_dry_run_makes_no_missing_directory() {
    let absent = TempDir::new().expect("a directory");
    let runtime = absent.path().join("runtime");
    let runtime_text = runtime.to_str().expect("a UTF-8 path");
    for server in BOTH {
        let board = server.board_with(&[("SESSION_BOARD_RUNTIME_DIR", runtime_text)]);
        let world = World::new(board.state(), board.home(), &runtime, SystemTime::now());
        world.session("dead", None, OLD);
        // Taken after the start, at which a server may make its directory of control sockets.
        let before = world.snapshot();

        for args in [
            &["cleanup", "--dry-run"][..],
            &["cleanup", "--dry-run", "--yes"],
        ] {
            let output = cleaned(&board, &world, args);

            assert!(output.stdout.contains("Made up dead"), "{}", output.stdout);
            if server == Server::None {
                assert!(!runtime.exists(), "{args:?}");
            }
            assert_eq!(world.snapshot(), before, "{server:?} {args:?}");
        }
    }

    // A server's state directory is there by the time it answers, so only a command without one
    // can meet a missing one.
    let board = Board::without_service();
    let world = world_of(&board);
    world.populate();
    let state = board.state().join("missing");
    let runtime = absent.path().join("missing-runtime");
    assert_temporary(&state);
    assert_temporary(&runtime);
    let overridden = [
        ("SESSION_BOARD_STATE", state.to_str().expect("UTF-8")),
        (
            "SESSION_BOARD_RUNTIME_DIR",
            runtime.to_str().expect("UTF-8"),
        ),
    ];
    let before = world.snapshot();

    for args in [
        &["cleanup", "--dry-run"][..],
        &["cleanup", "--dry-run", "--yes"],
    ] {
        let output = board.sb_with(args, "", &overridden);

        assert_eq!(output.code, Some(0), "{output:?}");
        assert!(
            output.stdout.starts_with("Nothing to remove.\n"),
            "{output:?}"
        );
        world.assert_names_backups(&output.stdout);
        assert!(!state.exists() && !runtime.exists(), "{args:?}");
        assert_eq!(world.snapshot(), before, "{args:?}");
    }
}

/// A process of the test, and the lifeline that follows it.
struct Followed {
    process: Child,
    lifeline: Child,
}

impl Followed {
    fn start(board: &Board, sid: &str) -> Self {
        let process = Command::new("sleep")
            .arg("300")
            .stdin(Stdio::null())
            .spawn()
            .expect("a process to follow");
        let lifeline = board
            .command(&["lifeline", sid, &process.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the lifeline starts");
        let followed = Self { process, lifeline };
        let store = Store::new(board.state());
        assert!(
            wait_until(PATIENCE, || store.is_live(sid).unwrap_or(false)),
            "the lifeline of {sid} is not held"
        );
        followed
    }
}

impl Drop for Followed {
    fn drop(&mut self) {
        for child in [&mut self.process, &mut self.lifeline] {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn what_a_server_knows_to_be_in_use_is_kept() {
    let asking = Asking::on(Starting::new(&[]));
    let board = asking.board();
    let sandbox = &asking.starting.desktop.sandbox;
    let world = world_of(board);
    world.session("live", None, OLD);
    world.session("hosted", Some("harbor-app-2"), OLD);
    world.session("starting", Some(&asking.name), OLD);
    world.session("gone", Some("harbor-app-3"), OLD);
    let followed = Followed::start(board, "live");
    world.age(&world.state("lifelines/live"), OLD);
    let host = FakeSessionHost::start(sandbox, "harbor-app-2", &[1]);
    for name in ["harbor-app-2", asking.name.as_str()] {
        for suffix in ["lock", "sock"] {
            world.age(&world.socket_file(&format!("{name}.{suffix}")), OLD);
        }
    }
    let before = world.snapshot();

    let output = cleaned(board, &world, &YES);

    assert_eq!(output.stderr, "");
    for kept in ["live", "hosted", "starting"] {
        let title = format!("Made up {kept}");
        assert!(!output.stdout.contains(&title), "{}", output.stdout);
    }
    let gone = [
        "state/boards/gone.json",
        "state/sessions/gone.json",
        "state/lifelines/gone",
    ];
    let left = before.without(gone);
    world.snapshot().assert_left(&left);

    // Out of sight of a look at the runtime directory, only the server's memory of the start is
    // left to keep its session.
    let in_sight = ["lock", "sock"].map(|suffix| {
        let path = world.socket_file(&format!("{}.{suffix}", asking.name));
        let aside = world.socket_file(&format!("{suffix}.aside"));
        fs::rename(&path, &aside).expect("moved aside");
        (aside, path)
    });
    let output = cleaned(board, &world, &YES);
    for (aside, path) in in_sight {
        fs::rename(aside, path).expect("put back");
    }
    assert!(
        output.stdout.starts_with("Nothing to remove.\n"),
        "{output:?}"
    );
    world.snapshot().assert_left(&left);

    drop(followed);
    host.stop();
    let ended = world.snapshot();
    let output = cleaned(board, &world, &YES);

    for removed in ["Made up live", "Made up hosted"] {
        assert!(output.stdout.contains(removed), "{}", output.stdout);
    }
    world.snapshot().assert_left(&ended.without([
        "state/boards/live.json",
        "state/sessions/live.json",
        "state/lifelines/live",
        "state/boards/hosted.json",
        "state/sessions/hosted.json",
        "state/lifelines/hosted",
    ]));
}

/// Starts a cleanup on `terminal` that runs in the sandbox against the board.
fn ask(sandbox: &Sandbox, board: &Board, terminal: &Terminal) -> Running {
    assert_temporary(board.state());
    let mut command = sandbox.session_command(terminal, ["cleanup"]);
    command
        .env("SESSION_BOARD_STATE", board.state())
        .env("SESSION_BOARD_PORT", board.port.to_string());
    assert_temporary_board(&command);
    let cleanup = Running::spawn(command);
    terminal.wait_for(QUESTION);
    cleanup
}

fn terminal() -> Terminal {
    Terminal::new(Size {
        cols: 200,
        rows: 50,
    })
}

fn sandbox_runtime(sandbox: &Sandbox) -> PathBuf {
    sandbox
        .socket_dir()
        .parent()
        .expect("the runtime directory")
        .to_owned()
}

#[test]
fn what_comes_into_use_while_the_command_waits_is_kept() {
    for server in BOTH {
        let sandbox = Sandbox::new();
        let runtime = sandbox_runtime(&sandbox);
        let board = server.board_with(&[(
            "SESSION_BOARD_RUNTIME_DIR",
            runtime.to_str().expect("a UTF-8 path"),
        )]);
        let world = World::new(board.state(), sandbox.home(), &runtime, SystemTime::now());
        world.session("comes-alive", None, OLD);
        world.session("claimed", Some("harbor-app-1"), OLD);
        world.session("written", None, OLD);
        world.session("dead", None, OLD);
        world.file(&world.socket_file("harbor-app-4.error"), "made up", OLD);
        let terminal = terminal();
        let mut cleanup = ask(&sandbox, &board, &terminal);

        world.hold_lifeline("comes-alive");
        let hosts = ["harbor-app-1", "harbor-app-4"]
            .map(|name| FakeSessionHost::start(&sandbox, name, &[1]));
        match server {
            Server::Running => {
                board.item(
                    "written",
                    "answer",
                    &json!({"kind": "action", "title": "Look"}),
                );
            }
            Server::None => world.board("written", None, Duration::ZERO),
        }
        let changed = world.snapshot();
        terminal.write(b"y\r");

        assert_eq!(cleanup.wait().code(), Some(0), "{server:?}");
        let shown = String::from_utf8_lossy(&terminal.wait_for(b"Kept:")).into_owned();
        for id in [
            "session/comes-alive",
            "session/claimed",
            "session/written",
            "session-host/harbor-app-4",
        ] {
            let kept = format!("  {id}\r\n    in use now, or no longer there");
            terminal.wait_for(kept.as_bytes());
        }
        world.assert_names_backups(&shown.replace("\r\n", "\n"));
        world.snapshot().assert_left(&changed.without([
            "state/boards/dead.json",
            "state/sessions/dead.json",
            "state/lifelines/dead",
        ]));
        drop(hosts);
    }
}

#[test]
fn no_server_starts_while_a_command_without_one_waits_at_its_question() {
    let sandbox = Sandbox::new();
    let board = Board::serving();
    board.stop_serving();
    let world = World::new(
        board.state(),
        sandbox.home(),
        &sandbox_runtime(&sandbox),
        SystemTime::now(),
    );
    world.populate();
    let terminal = terminal();
    let mut cleanup = ask(&sandbox, &board, &terminal);
    terminal.wait_for(SERVER_CANNOT_START);
    let before = world.snapshot();

    let refused = board.sb(&["serve"]);

    assert_eq!(refused.code, Some(1), "{refused:?}");
    assert!(
        refused
            .stderr
            .contains("another board server uses the state directory"),
        "{refused:?}"
    );
    assert!(!board.answers());
    world.snapshot().assert_left(&before);

    terminal.write(b"y\r");

    assert_eq!(cleanup.wait().code(), Some(0));
    let shown = String::from_utf8_lossy(&terminal.wait_for(b"Removed:")).into_owned();
    world.assert_names_backups(&shown.replace("\r\n", "\n"));
    let left = before.without(all_populated());
    world.snapshot().assert_left(&left);
    board.start_serving();
    board.stop_serving();
    world.snapshot().assert_left(&left);
}

#[test]
fn the_lock_of_a_running_server_is_not_touched() {
    let board = Board::serving();
    let world = world_of(&board);
    world.populate();
    let lock = world.state("server.lock");
    world.age(&lock, OLD);
    let marked = || {
        (
            fs::read(&lock).expect("the lock file"),
            fs::metadata(&lock)
                .and_then(|metadata| metadata.modified())
                .expect("its time"),
        )
    };
    let lock_before = marked();
    let before = world.snapshot();

    cleaned(&board, &world, &YES);

    assert_eq!(marked(), lock_before);
    world
        .snapshot()
        .assert_left(&before.without(all_populated()));
}

#[test]
fn a_linked_subdirectory_is_not_followed() {
    let kept_without_boards: &[&str] = &[
        "state/boards/",
        "state/sessions/dead",
        "state/sessions/linked",
        "state/sessions/orphan",
        "state/lifelines/",
        "state/images/",
        "runtime/",
    ];
    let cases: [(&str, &[&str]); 5] = [
        ("boards", kept_without_boards),
        (
            "sessions",
            &[
                "state/boards/dead",
                "state/boards/linked",
                "state/sessions/",
                "state/lifelines/dead",
                "state/lifelines/linked",
                "state/images/harbor-app-1",
                "runtime/session-board/harbor-app-1",
                "runtime/session-board/.harbor-app-1",
            ],
        ),
        (
            "lifelines",
            &[
                "state/boards/dead",
                "state/boards/linked",
                "state/sessions/dead",
                "state/sessions/linked",
                "state/sessions/orphan",
                "state/lifelines/",
                "state/images/harbor-app-1",
                "runtime/session-board/harbor-app-1",
                "runtime/session-board/.harbor-app-1",
            ],
        ),
        (
            "images",
            &[
                "state/boards/linked",
                "state/sessions/linked",
                "state/lifelines/linked",
                "state/images/",
                "runtime/session-board/harbor-app-1",
                "runtime/session-board/.harbor-app-1",
            ],
        ),
        ("watchers", &["state/watchers/"]),
    ];
    for server in BOTH {
        for (directory, kept) in cases {
            let board = server.board();
            let world = world_of(&board);
            world.populate();
            // A server makes some of these itself, the fixture the rest.
            let aside = world.move_outside(directory, directory);
            world.link(&world.state(directory), &aside, OLD);
            let before = world.snapshot();

            let output = cleaned(&board, &world, &YES);

            let warning = if directory == "boards" {
                "nothing of any session is cleaned up without the boards: it is no real directory"
                    .to_owned()
            } else {
                format!(
                    "nothing in the state directory's {directory} is cleaned up: it is no real directory"
                )
            };
            match server {
                Server::None => {
                    let line = format!("session-board: cleanup: {warning}");
                    assert!(
                        !output.stderr.is_empty() && output.stderr.lines().all(|said| said == line),
                        "{directory}: {output:?}"
                    );
                }
                Server::Running => {
                    assert_eq!(output.stderr, "", "{directory}");
                    let log = board.server_log();
                    assert!(log.contains(&warning), "{directory}: {log}");
                }
            }
            world
                .snapshot()
                .assert_left(&before.without(populated_but(kept).filter(|path| {
                    // What lies in the moved directory is outside now.
                    !path.starts_with(&format!("state/{directory}/"))
                })));
        }
    }
}

#[test]
fn a_linked_entry_is_not_followed() {
    for server in BOTH {
        let board = server.board();
        let world = world_of(&board);
        world.populate();
        world.file(
            &world.outside("board.json"),
            &board_content("sym", None),
            OLD,
        );
        world.watcher("unused", OLD);
        world.move_outside("watchers/unused", "watcher");
        fs::remove_file(world.state("sessions/dead.json")).expect("the record");
        for (entry, target) in [
            ("boards/sym.json", "board.json"),
            ("boards/sym.json.tmp", "kept.json"),
            ("sessions/dead.json", "kept.json"),
            ("sessions/sym-orphan.json", "kept.json"),
            ("lifelines/sym-line", "kept.json"),
            ("images/sym-host", "nested"),
            ("watchers/sym-watcher", "watcher"),
            ("layouts/sym.json", "kept.json"),
            // Inside a directory that is removed as a whole.
            ("watchers/old-watcher/inside", "nested"),
        ] {
            world.link(&world.state(entry), &world.outside(target), OLD);
        }
        world.age(&world.state("watchers/old-watcher"), OLD);
        let before = world.snapshot();

        let output = cleaned(&board, &world, &YES);

        for unclear in [
            "  sym\n    its board is no regular file\n",
            "  dead\n    sessions/dead.json is not what the board makes\n",
            "\nStaying, as they may be in use: the files of 2 session hosts old enough to go\n  sym\n    \
             its board may link any of them: its board is no regular file\n",
        ] {
            assert!(output.stdout.contains(unclear), "{}", output.stdout);
        }
        // A board that cannot be read may link any session host, so all of their files stay.
        let kept = [
            "state/boards/dead",
            "state/sessions/dead",
            "state/lifelines/dead",
            "state/images/",
            "runtime/",
        ];
        world
            .snapshot()
            .assert_left(&before.without(populated_but(&kept)));
    }
}

#[test]
fn a_name_with_the_characters_of_a_path_is_left_alone() {
    for server in BOTH {
        let board = server.board();
        let world = world_of(&board);
        world.populate();
        for name in [
            "boards/..%2F..%2Foutside.json",
            "boards/a\\b.json",
            "boards/a b.json",
            "boards/a\nb.json",
            "boards/...json",
            "boards/.json",
            "boards/a b.tmp",
            "sessions/..%2Foutside.json",
            "sessions/a:b.json",
            "lifelines/..%2Foutside",
            "lifelines/a b",
            "images/a b/shot",
            "images/..%2Foutside/shot",
            "watchers/a b/pid",
            "watchers/..%2Foutside/pid",
            "layouts/a\\b.json",
        ] {
            world.file(&world.state(name), &board_content("odd", None), OLD);
        }
        for name in [
            "images/a b",
            "images/..%2Foutside",
            "watchers/a b",
            "watchers/..%2Foutside",
        ] {
            world.age(&world.state(name), OLD);
        }
        for name in ["a b.error", "..%2Foutside.lock", "a\\b.sock"] {
            world.file(&world.socket_file(name), "", OLD);
        }
        let before = world.snapshot();

        cleaned(&board, &world, &YES);

        world
            .snapshot()
            .assert_left(&before.without(all_populated()));
    }
}

#[test]
fn a_link_that_names_a_place_outside_removes_nothing_there() {
    for server in BOTH {
        let board = server.board();
        let world = world_of(&board);
        world.populate();
        for suffix in ["lock", "sock", "error"] {
            world.file(&world.outside(&format!("victim.{suffix}")), "", OLD);
        }
        let outside = world.outside("victim");
        let above = outside
            .strip_prefix(std::env::temp_dir())
            .expect("directly under the temporary directory");
        // The sockets are two levels below the temporary directory.
        let relative = format!("../../{}", above.display());
        assert_eq!(
            fs::canonicalize(world.sockets().join(format!("{relative}.error"))).expect("there"),
            fs::canonicalize(world.outside("victim.error")).expect("there")
        );
        world.session("relative", Some(&relative), OLD);
        world.session("absolute", Some(outside.to_str().expect("UTF-8")), OLD);
        let before = world.snapshot();

        let output = cleaned(&board, &world, &YES);

        for unclear in ["  relative\n    its link", "  absolute\n    its link"] {
            assert!(output.stdout.contains(unclear), "{}", output.stdout);
        }
        world
            .snapshot()
            .assert_left(&before.without(all_populated()));
    }
}

#[test]
fn a_request_with_ids_that_lead_outside_removes_nothing() {
    let board = Board::serving();
    let world = world_of(&board);
    world.populate();
    let outside = world.outside("kept.json");
    let outside = outside.to_str().expect("a UTF-8 path");
    let before = world.snapshot();

    let reply = board.api(
        "POST",
        "cleanup",
        Some(&json!({
            "stateDir": board.state(),
            "olderThanSeconds": 0,
            "remove": [
                "session/../../outside",
                "session/..",
                outside,
                format!("session/{outside}"),
                format!("layout/{outside}"),
                "watcher/../..",
                "lifeline/../../outside",
                "session-host/../../victim",
                "unfinished-write/../../kept.json",
                "unfinished-write/boards/../../kept.json",
            ],
        })),
    );

    for list in ["removed", "kept", "failed"] {
        assert_eq!(reply[list], Value::Array(Vec::new()), "{reply}");
    }
    world.snapshot().assert_left(&before);
}

/// A directory nothing can be removed from, for as long as this lives.
struct ReadOnly(PathBuf);

impl ReadOnly {
    /// `None` where permissions do not stop the test from writing, as when it runs as root.
    fn make(directory: &Path) -> Option<Self> {
        fs::set_permissions(directory, Permissions::from_mode(0o555)).expect("read-only");
        let read_only = Self(directory.to_owned());
        let probe = directory.join("probe");
        if File::create(&probe).is_ok() {
            fs::remove_file(probe).expect("the probe");
            return None;
        }
        Some(read_only)
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, Permissions::from_mode(0o755));
    }
}

#[test]
fn what_cannot_be_removed_is_named_and_the_rest_goes() {
    for server in BOTH {
        let board = server.board();
        let world = world_of(&board);
        world.populate();
        let before = world.snapshot();
        let Some(_read_only) = ReadOnly::make(&world.state("layouts")) else {
            return;
        };

        let output = board.sb(&YES);

        assert_eq!(output.code, Some(1), "{server:?}: {output:?}");
        world.assert_names_backups(&output.stdout);
        let failed = ["layout/window-1", "unfinished-write/layouts/z.json.tmp"].map(|id| {
            format!("session-board: cleanup: cannot remove {id}: Permission denied (os error 13)\n")
        });
        assert_eq!(output.stderr, failed.concat(), "{server:?}");
        world
            .snapshot()
            .assert_left(&before.without(populated_but(&["state/layouts/"])));
    }
}

#[test]
fn an_age_of_no_days_still_keeps_what_has_just_changed() {
    for server in BOTH {
        let board = server.board();
        let world = world_of(&board);
        world.session("minutes-old", None, Duration::from_mins(2));
        world.session("just-changed", None, Duration::ZERO);
        world.session("a-day-old", None, DAY);
        let before = world.snapshot();

        let output = cleaned(&board, &world, &["cleanup", "--older-than", "0d", "--yes"]);

        assert!(!output.stdout.contains("just-changed"), "{}", output.stdout);
        world.snapshot().assert_left(&before.without([
            "state/boards/minutes-old.json",
            "state/sessions/minutes-old.json",
            "state/lifelines/minutes-old",
            "state/boards/a-day-old.json",
            "state/sessions/a-day-old.json",
            "state/lifelines/a-day-old",
        ]));
    }
}

/// The commands name a program that is not there, so nothing can be started whatever the guard
/// says.
#[test]
fn the_guard_refuses_a_directory_outside_the_temporary_roots() {
    let temporary = TempDir::new().expect("a directory");
    let way_out = temporary.path().join("way-out");
    symlink("/usr", &way_out).expect("a symlink");
    let outside = [
        PathBuf::from("/nonexistent/state"),
        PathBuf::from("/usr"),
        temporary.path().join("../state"),
        way_out.join("state"),
    ];
    let guarded = |state: &Path, runtime: &Path| {
        let mut command = Command::new("/nonexistent/session-board");
        command
            .env("SESSION_BOARD_STATE", state)
            .env("SESSION_BOARD_RUNTIME_DIR", runtime);
        panic::catch_unwind(AssertUnwindSafe(move || assert_temporary_board(&command)))
    };

    assert!(guarded(temporary.path(), temporary.path()).is_ok());
    for directory in &outside {
        for refused in [
            guarded(directory, temporary.path()),
            guarded(temporary.path(), directory),
        ] {
            let panic = refused.expect_err("refused");
            let message = panic.downcast_ref::<String>().expect("a message");
            assert!(
                message.starts_with("not a temporary directory: "),
                "{message}"
            );
        }
    }
}
