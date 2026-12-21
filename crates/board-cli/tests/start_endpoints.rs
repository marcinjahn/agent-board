//! What the page asks the board before and after it starts a session, through the real binary: the
//! start signal, the directories to pick from, the session a name has become, the recent
//! directories and the event log. Starts run on the stand-in desktop.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use common::Board;
use pty::{PATIENCE, SECOND_OUTPUT, Starting, canonical, path_arg, wait_until};
use serde_json::{Value, json};
use tempfile::TempDir;

const CAGE_MODES: [&str; 6] = [
    "auto",
    "default",
    "accept-edits",
    "plan",
    "dont-ask",
    "bypass",
];
const SESSION_ID: &str = "00000001-5c3e-4f71-a8d2-6e4b0c9f1a35";

/// What `claude` does in a started session: it waits for the test to open the gate, then reports
/// itself to the board as Claude Code's hook does, and stays running. The hook finds `setsid`,
/// which starts the session's lifeline, on the system's directories, which the desktop's own
/// `PATH` does not hold.
fn reporting_claude(gate: &Path, binary: &Path) -> String {
    format!(
        "#!/bin/sh\n\
         while [ ! -e '{gate}' ]; do /bin/sleep 0.05; done\n\
         printf '{{\"session_id\": \"{SESSION_ID}\", \"cwd\": \"%s\"}}' \"$(pwd -P)\" |\n\
           PATH=\"$PATH:/usr/bin:/bin\" '{binary}' register >/dev/null 2>&1\n\
         exec /bin/sleep 600\n",
        gate = gate.display(),
        binary = binary.display(),
    )
}

fn get(board: &Board, path: &str) -> (u16, Value) {
    board
        .http("GET", path, None)
        .unwrap_or_else(|| panic!("the board dropped GET {path}"))
}

fn signal(board: &Board) -> Value {
    let (status, reply) = get(board, "/api/start");
    assert_eq!(status, 200, "{reply}");
    reply
}

fn lookup(board: &Board, name: &str) -> Value {
    let (status, reply) = get(board, &format!("/api/start/{name}"));
    assert_eq!(status, 200, "{reply}");
    reply
}

fn recent_directories(board: &Board) -> Vec<String> {
    signal(board)["recentDirectories"]
        .as_array()
        .expect("a list of directories")
        .iter()
        .map(|directory| directory.as_str().expect("a directory").to_owned())
        .collect()
}

fn host_request(directory: &Path) -> Value {
    json!({"directory": path_arg(directory), "location": "host"})
}

mod start_signal {
    use super::*;

    fn assert_unavailable(starting: &Starting, reason: &str) {
        let signal = signal(&starting.board);

        assert_eq!(signal["available"], false, "{signal}");
        assert_eq!(signal["reason"], reason, "{signal}");
        assert_eq!(signal["windowManager"], Value::Null, "{signal}");
    }

    #[test]
    fn the_stand_in_desktop_can_start_sessions_and_the_page_gets_what_it_offers() {
        let starting = Starting::new(&[("SESSION_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
        starting.desktop.add_output(SECOND_OUTPUT);

        assert_eq!(
            signal(&starting.board),
            json!({
                "available": true,
                "reason": null,
                "windowManager": "umbriel",
                "sessionOutput": SECOND_OUTPUT,
                "cageModes": CAGE_MODES,
                "defaultCageMode": "auto",
                "recentDirectories": [],
                "home": path_arg(starting.board.home()),
            })
        );
    }

    #[test]
    fn without_a_session_output_setting_the_signal_has_none() {
        let starting = Starting::new(&[]);

        assert_eq!(signal(&starting.board)["sessionOutput"], Value::Null);
    }

    #[test]
    fn the_integration_is_plain_when_the_user_manager_has_no_umbriel_socket() {
        let starting = Starting::new(&[]);
        starting.desktop.remove_variable("UMBRIEL_SOCKET");

        let signal = signal(&starting.board);

        assert_eq!(signal["available"], true, "{signal}");
        assert_eq!(signal["reason"], Value::Null, "{signal}");
        assert_eq!(signal["windowManager"], "plain", "{signal}");
    }

    #[test]
    fn nothing_is_available_without_systemctl_on_the_servers_path() {
        let starting = Starting::new(&[]);
        fs::remove_file(starting.desktop.stand_ins().join("systemctl"))
            .expect("systemctl is removed");

        assert_unavailable(
            &starting,
            "no desktop session is reachable: systemctl is not on the board server's PATH",
        );
    }

    #[test]
    fn nothing_is_available_without_a_display_in_the_user_environment() {
        let starting = Starting::new(&[]);
        starting.desktop.remove_variable("WAYLAND_DISPLAY");

        assert_unavailable(
            &starting,
            "no desktop session is reachable: the user manager's environment has neither \
             WAYLAND_DISPLAY nor DISPLAY",
        );
    }

    #[test]
    fn nothing_is_available_when_umbriel_is_forced_and_not_on_the_desktops_path() {
        let starting = Starting::new(&[("SESSION_BOARD_WINDOW_MANAGER", "umbriel")]);
        starting.desktop.remove_variable("UMBRIEL_SOCKET");
        assert_unavailable(
            &starting,
            "the window manager cannot be reached: UMBRIEL_SOCKET is not set in the user manager's \
             environment",
        );

        starting.desktop.set_variable("UMBRIEL_SOCKET", "/unused");
        fs::remove_file(starting.desktop.stand_ins().join("umbriel")).expect("umbriel is removed");

        assert_unavailable(
            &starting,
            "the window manager cannot be reached: umbriel is not on the desktop's PATH",
        );
    }

    #[test]
    fn nothing_is_available_when_the_terminals_program_is_not_on_the_desktops_path() {
        let starting = Starting::new(&[("SESSION_BOARD_TERMINAL", "wezterm start --")]);

        assert_unavailable(
            &starting,
            "the terminal's program wezterm is not on the desktop's PATH",
        );
    }
}

mod directories {
    use super::*;

    /// A board whose home directory holds `projects` with two visible directories and a hidden
    /// one, a file, a link to a directory (which holds `inner`) and a link to nothing.
    struct Tree {
        board: Board,
        link_target: TempDir,
    }

    impl Tree {
        fn new() -> Self {
            let board = Board::serving();
            let link_target = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a target");
            fs::create_dir(link_target.path().join("inner")).expect("a directory in the target");
            let projects = board.home().join("projects");
            for directory in ["beta", "alpha", ".hidden"] {
                fs::create_dir_all(projects.join(directory)).expect("a directory");
            }
            fs::write(projects.join("notes.txt"), "").expect("a file");
            symlink(link_target.path(), projects.join("linked")).expect("a link to a directory");
            symlink(projects.join("nowhere"), projects.join("dangling")).expect("a dangling link");
            Self { board, link_target }
        }

        fn home(&self) -> String {
            path_arg(&canonical(self.board.home())).to_owned()
        }

        fn list(&self, path: &str) -> (u16, Value) {
            get(&self.board, &format!("/api/directories?path={path}"))
        }
    }

    #[test]
    fn a_directory_lists_its_visible_directories_and_links_to_directories() {
        let tree = Tree::new();
        let projects = format!("{}/projects", tree.home());

        let (status, reply) = tree.list(&projects);

        assert_eq!(status, 200, "{reply}");
        assert_eq!(
            reply,
            json!({
                "path": projects,
                "parent": tree.home(),
                "directories": ["alpha", "beta", "linked"],
            })
        );
    }

    #[test]
    fn a_link_to_a_directory_is_listed_as_the_directory_it_leads_to() {
        let tree = Tree::new();
        let target = canonical(tree.link_target.path());

        let (status, reply) = tree.list("~/projects/linked");

        assert_eq!(status, 200, "{reply}");
        assert_eq!(
            reply,
            json!({
                "path": path_arg(&target),
                "parent": target.parent().and_then(Path::to_str),
                "directories": ["inner"],
            })
        );
    }

    #[test]
    fn a_tilde_stands_for_the_servers_home_directory() {
        let tree = Tree::new();
        let home = tree.home();

        let (status, reply) = tree.list("~/projects");

        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["path"], format!("{home}/projects"));
        let (status, reply) = tree.list("~");
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["path"], home);
        assert!(
            reply["directories"]
                .as_array()
                .is_some_and(|names| names.contains(&json!("projects"))),
            "{reply}"
        );
    }

    #[test]
    fn without_a_path_the_home_directory_is_listed() {
        let tree = Tree::new();

        let (status, reply) = get(&tree.board, "/api/directories");

        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["path"], tree.home());
        assert_eq!(
            reply["parent"],
            canonical(tree.board.home())
                .parent()
                .and_then(Path::to_str)
                .expect("a parent")
        );
        assert!(
            reply["directories"]
                .as_array()
                .is_some_and(|names| names.contains(&json!("projects"))),
            "{reply}"
        );
    }

    #[test]
    fn the_root_has_no_parent() {
        let tree = Tree::new();

        let (status, reply) = tree.list("/");

        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["path"], "/");
        assert_eq!(reply["parent"], Value::Null);
    }

    #[test]
    fn a_path_that_is_no_directory_is_not_found() {
        let tree = Tree::new();
        let home = path_arg(tree.board.home()).to_owned();

        for missing in ["missing", "notes.txt", "dangling"] {
            let (status, reply) = tree.list(&format!("~/projects/{missing}"));

            assert_eq!(
                (status, reply),
                (
                    404,
                    json!({"error": format!("there is no directory at {home}/projects/{missing}")})
                )
            );
        }
    }

    #[test]
    fn a_relative_path_is_refused() {
        let tree = Tree::new();

        let (status, reply) = tree.list("projects");

        assert_eq!(
            (status, reply),
            (
                400,
                json!({"error": "give the directory as an absolute path"})
            )
        );
    }
}

mod lookup {
    use super::*;

    #[test]
    fn a_started_session_has_no_sid_until_it_registers_and_stops_running_when_it_ends() {
        let starting = Starting::new(&[]);
        let gate = starting.reports.path().join("gate");
        starting
            .desktop
            .sandbox
            .stand_in("claude", &reporting_claude(&gate, &starting.board.entry()));
        let directory = starting.directory_outside_work_roots("harbor-app");

        let name = starting.start_cleanly(&host_request(&directory));

        assert_eq!(
            lookup(&starting.board, &name),
            json!({"sid": null, "directory": null, "running": true})
        );

        fs::write(&gate, "").expect("the gate opens");
        wait_until(
            || lookup(&starting.board, &name)["sid"] == SESSION_ID,
            PATIENCE,
            "the session to register",
        );
        assert_eq!(
            lookup(&starting.board, &name),
            json!({"sid": SESSION_ID, "directory": path_arg(&directory), "running": true})
        );

        let ended = starting
            .desktop
            .sandbox
            .command(["kill", &name])
            .output()
            .expect("kill runs");
        assert!(ended.status.success(), "{ended:?}");
        wait_until(
            || lookup(&starting.board, &name)["running"] == false,
            PATIENCE,
            "the session to end",
        );
        wait_until(
            || lookup(&starting.board, &name)["sid"] == Value::Null,
            PATIENCE,
            "the board to see the session gone",
        );
    }

    #[test]
    fn a_name_nothing_was_started_under_is_not_running() {
        let starting = Starting::new(&[]);

        assert_eq!(
            lookup(&starting.board, "never-started"),
            json!({"sid": null, "directory": null, "running": false})
        );
    }
}

mod recent_directories {
    use super::*;

    #[test]
    fn the_directories_of_the_starts_come_most_recent_first_and_once() {
        let starting = Starting::new(&[]);
        starting.record("claude");
        let harbor = starting.directory_outside_work_roots("harbor-app");
        let dock = starting.directory_outside_work_roots("dock-app");
        assert_eq!(recent_directories(&starting.board), Vec::<String>::new());

        starting.start_cleanly(&host_request(&harbor));
        assert_eq!(recent_directories(&starting.board), [path_arg(&harbor)]);
        starting.start_cleanly(&host_request(&dock));
        assert_eq!(
            recent_directories(&starting.board),
            [path_arg(&dock), path_arg(&harbor)]
        );
        starting.start_cleanly(&host_request(&harbor));

        assert_eq!(
            recent_directories(&starting.board),
            [path_arg(&harbor), path_arg(&dock)]
        );
    }

    #[test]
    fn a_start_that_fails_adds_no_directory() {
        let starting = Starting::new(&[]);
        starting.record("claude");
        let harbor = starting.directory_outside_work_roots("harbor-app");
        let dock = starting.directory_outside_work_roots("dock-app");
        starting.start_cleanly(&host_request(&harbor));

        starting
            .desktop
            .fail_umbriel("outputs", 1, "error: no connection");
        let (status, reply) = starting.start(&host_request(&dock));
        assert_eq!(status, 503, "{reply}");
        let (status, reply) = starting.start(&host_request(&starting.board.home().join("gone")));
        assert_eq!(status, 400, "{reply}");

        assert_eq!(recent_directories(&starting.board), [path_arg(&harbor)]);
    }

    #[test]
    fn only_the_ten_most_recent_directories_are_kept() {
        let starting = Starting::new(&[]);
        starting.record("claude");
        let directory = starting.directory_outside_work_roots("harbor-app");
        let seeded: Vec<String> = (0..10).map(|number| format!("/seeded/{number}")).collect();
        fs::write(
            starting.board.state_file("recent-directories.json"),
            json!({"directories": seeded}).to_string(),
        )
        .expect("the seeded directories");
        assert_eq!(recent_directories(&starting.board), seeded);

        starting.start_cleanly(&host_request(&directory));

        let mut expected = vec![path_arg(&directory).to_owned()];
        expected.extend_from_slice(&seeded[..9]);
        assert_eq!(recent_directories(&starting.board), expected);
    }
}

mod event_log {
    use super::*;

    /// The one `session_started` event, without its time.
    fn started_event(board: &Board) -> Value {
        let events = board.wait_for_events("session_started", 1, PATIENCE);
        assert_eq!(events.len(), 1, "{events:?}");
        let mut event = events[0].clone();
        assert!(event["at"].is_string(), "{event}");
        event.as_object_mut().expect("an object").remove("at");
        event
    }

    #[test]
    fn a_cage_start_records_its_mode_prompt_and_the_callers_address() {
        let starting = Starting::new(&[]);
        starting.record("claude-cage");
        let directory = starting.directory_in_work_root("harbor-app");

        let name = starting.start_cleanly(&json!({
            "directory": path_arg(&directory),
            "location": "cage",
            "mode": "plan",
            "prompt": "write the tests",
        }));

        assert_eq!(
            started_event(&starting.board),
            json!({
                "event": "session_started",
                "name": name,
                "location": "cage",
                "directory": path_arg(&directory),
                "mode": "plan",
                "prompt": "write the tests",
                "remote": "127.0.0.1",
            })
        );
    }

    #[test]
    fn a_host_start_without_a_prompt_records_neither_mode_nor_prompt() {
        let starting = Starting::new(&[]);
        starting.record("claude");
        let directory = starting.directory_outside_work_roots("harbor-app");

        let name = starting.start_cleanly(&host_request(&directory));

        assert_eq!(
            started_event(&starting.board),
            json!({
                "event": "session_started",
                "name": name,
                "location": "host",
                "directory": path_arg(&directory),
                "remote": "127.0.0.1",
            })
        );
    }

    #[test]
    fn a_start_that_fails_records_nothing() {
        let starting = Starting::new(&[]);
        starting.record("claude");
        let directory = starting.directory_outside_work_roots("harbor-app");
        starting
            .desktop
            .fail_umbriel("outputs", 1, "error: no connection");

        let (status, reply) = starting.start(&host_request(&directory));

        assert_eq!(status, 503, "{reply}");
        assert_eq!(
            starting.board.events(Some("session_started")),
            Vec::<Value>::new()
        );
    }
}
