//! Every way a start session can fail through the real board server on the stand-in desktop: the
//! status, the exact message and the explaining output of each, that the desktop was returned to
//! how it was, and that no session was left running. Also that two starts at once run one after
//! the other while the board keeps answering, also when the first start's client has left.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use pty::{
    Desktop, DesktopOutput, FIRST_OUTPUT, PATIENCE, SECOND_OUTPUT, Spawning, Starting, Switching,
    WindowOpening, assert_requests, focus, path_arg, post_start, post_start_unanswered,
    separate_spawn, switch, unlinked_run_of, wait_until, words,
};
use serde_json::{Value, json};

const BUS_FAILURE: &str = "Failed to connect to bus: No medium found";

/// How long a board that is answering may take to answer.
const BOARD_ANSWERS_WITHIN: Duration = Duration::from_secs(1);
/// Long enough for a second start to have reached the server and to be waiting there.
const SECOND_START_ARRIVES: Duration = Duration::from_millis(500);

/// What a start leaves the desktop's outputs and keyboard focus as, which a failed start returns.
#[derive(Debug, PartialEq, Eq)]
struct Shown {
    outputs: Vec<DesktopOutput>,
    focused_window: Option<String>,
}

impl Shown {
    fn of(desktop: &Desktop) -> Self {
        Self {
            outputs: desktop.outputs(),
            focused_window: desktop.focused_window(),
        }
    }
}

/// The status, the `error` and the `output` of the reply to a start that failed.
fn failure(reply: &(u16, Value)) -> (u16, &str, Option<&str>) {
    let (status, body) = reply;
    let fields = body.as_object().expect("an object");
    assert!(
        fields.keys().all(|key| key == "error" || key == "output"),
        "{body}"
    );
    (
        *status,
        body["error"].as_str().expect("an error message"),
        body["output"].as_str(),
    )
}

fn host_request(directory: &Path) -> Value {
    json!({"directory": path_arg(directory), "location": "host"})
}

/// The control sockets and error reports a start left in the control-socket directory.
fn left_by_sessions(desktop: &Desktop) -> Vec<OsString> {
    let Ok(entries) = fs::read_dir(desktop.sandbox.socket_dir()) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "sock" || extension == "error")
        })
        .map(|path| path.file_name().expect("a file name").to_owned())
        .collect()
}

/// Asserts that no terminal was run, by the window manager or by `systemd-run`, and that no
/// session is left.
fn assert_nothing_started(desktop: &Desktop) {
    assert_eq!(desktop.systemd_run_calls(), Vec::<Vec<String>>::new());
    assert_eq!(desktop.terminal_calls(), []);
    assert_eq!(desktop.spawned(), []);
    assert!(!desktop.sandbox.a_default_stand_in_ran());
    assert_eq!(left_by_sessions(desktop), Vec::<OsString>::new());
}

#[test]
fn a_directory_that_does_not_exist_is_refused_before_any_program_runs() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    let missing = starting.board.home().join("not-there");

    let reply = starting.start(&host_request(&missing));

    assert_eq!(
        failure(&reply),
        (
            400,
            format!("there is no directory at {}", missing.display()).as_str(),
            None
        )
    );
    assert_eq!(desktop.systemctl_calls(), Vec::<Vec<String>>::new());
    assert_eq!(desktop.umbriel_calls(), []);
    assert_nothing_started(desktop);
}

#[test]
fn no_desktop_session_is_reachable_without_systemctl_on_the_servers_path() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    fs::remove_file(desktop.stand_ins().join("systemctl")).expect("systemctl is removed");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "no desktop session is reachable: systemctl is not on the board server's PATH",
            None
        )
    );
    assert_eq!(desktop.umbriel_calls(), []);
    assert_nothing_started(desktop);
}

#[test]
fn no_desktop_session_is_reachable_when_systemctl_fails() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    desktop.fail_user_environment(1, BUS_FAILURE);
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            format!(
                "no desktop session is reachable: systemctl --user show-environment failed: \
                 {BUS_FAILURE}"
            )
            .as_str(),
            None
        )
    );
    assert_eq!(
        desktop.systemctl_calls(),
        [words(&["--user", "show-environment"])]
    );
    assert_eq!(desktop.umbriel_calls(), []);
    assert_nothing_started(desktop);
}

#[test]
fn no_desktop_session_is_reachable_without_a_display_in_the_user_environment() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    desktop.remove_variable("WAYLAND_DISPLAY");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "no desktop session is reachable: the user manager's environment has neither \
             WAYLAND_DISPLAY nor DISPLAY",
            None
        )
    );
    assert_eq!(desktop.umbriel_calls(), []);
    assert_nothing_started(desktop);
}

#[test]
fn the_window_manager_cannot_be_reached_when_umbriel_is_not_on_the_desktops_path() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    fs::remove_file(desktop.stand_ins().join("umbriel")).expect("umbriel is removed");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "the window manager cannot be reached: umbriel is not on the desktop's PATH",
            None
        )
    );
    assert_nothing_started(desktop);
}

#[test]
fn a_request_the_window_manager_refuses_is_reported_with_umbriels_words() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    desktop.fail_umbriel("outputs", 3, "the compositor is gone");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    let umbriel = path_arg(&desktop.stand_ins().join("umbriel")).to_owned();
    assert_eq!(
        failure(&reply),
        (
            503,
            format!(
                "the window manager refused `{umbriel} outputs --json`: the compositor is gone"
            )
            .as_str(),
            None
        )
    );
    assert_eq!(desktop.umbriel_requests(), Vec::<Vec<String>>::new());
    assert_nothing_started(desktop);
}

#[test]
fn the_terminal_cannot_be_started_when_umbriel_refuses_the_spawn_and_the_desktop_is_returned() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let shown = Shown::of(desktop);
    desktop.fail_umbriel("msg spawn", 3, "no room for a window");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    let (status, error, output) = failure(&reply);
    assert_eq!((status, output), (503, None));
    assert!(
        error.starts_with("the terminal could not be started: the window manager refused `")
            && error.ends_with("`: no room for a window"),
        "{error}"
    );
    let (others, _) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(
        others,
        [
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ]
    );
    assert_eq!(Shown::of(desktop), shown);
    assert_nothing_started(desktop);
}

#[test]
fn the_terminals_program_must_be_on_the_desktops_path() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    fs::remove_file(desktop.stand_ins().join("alacritty")).expect("alacritty is removed");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "the terminal's program alacritty is not on the desktop's PATH",
            None
        )
    );
    assert_eq!(desktop.umbriel_calls(), []);
    assert_nothing_started(desktop);
}

#[test]
fn a_switch_that_does_not_move_the_focus_fails_and_the_desktop_is_returned() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let shown = Shown::of(desktop);
    desktop.set_switching(Switching::Ignored);
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "the window manager did not move the focus to the new workspace on DP-1",
            None
        )
    );
    assert_eq!(
        desktop.umbriel_requests(),
        [switch(2, FIRST_OUTPUT), focus(&earlier_window)]
    );
    assert_eq!(Shown::of(desktop), shown);
    assert_nothing_started(&starting.desktop);
}

#[test]
fn a_switch_that_leaves_the_focus_on_another_output_is_undone_on_both_outputs() {
    let starting = Starting::new(&[("SESSION_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
    let desktop = &starting.desktop;
    desktop.add_output(SECOND_OUTPUT);
    desktop.add_window(SECOND_OUTPUT);
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let shown = Shown::of(desktop);
    desktop.set_switching(Switching::KeepsFocus);
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "the window manager did not move the focus to the new workspace on DP-3",
            None
        )
    );
    assert_eq!(
        desktop.umbriel_requests(),
        [
            switch(2, SECOND_OUTPUT),
            switch(1, SECOND_OUTPUT),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ]
    );
    assert_eq!(Shown::of(desktop), shown);
    assert_nothing_started(desktop);
}

#[test]
fn a_window_that_never_appears_fails_after_the_wait_and_the_desktop_is_returned() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let shown = Shown::of(desktop);
    let windows = desktop.windows();
    desktop.hold_spawns();
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start_slowly(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "the session's window did not appear within 15 seconds",
            None
        )
    );
    let (others, _) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(
        others,
        [
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ]
    );
    assert_eq!(Shown::of(desktop), shown);
    assert_eq!(desktop.windows(), windows);
    assert_nothing_started(&starting.desktop);
}

#[test]
fn a_terminal_that_never_runs_the_launcher_fails_after_the_wait_and_the_desktop_is_returned() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    desktop
        .sandbox
        .stand_in("alacritty", "#!/bin/sh\nexec /bin/sleep 600\n");
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let shown = Shown::of(desktop);
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start_slowly(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "the session's control socket did not appear within 15 seconds",
            None
        )
    );
    let (others, _) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(
        others,
        [
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ]
    );
    assert_eq!(Shown::of(desktop), shown);
    assert_eq!(desktop.windows().len(), 2, "the terminal's window appeared");
    assert_eq!(left_by_sessions(desktop), Vec::<OsString>::new());
    assert!(!desktop.sandbox.a_default_stand_in_ran());
}

#[test]
fn a_launcher_that_cannot_run_without_a_terminal_reports_why_and_leaves_no_report_behind() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let shown = Shown::of(desktop);
    desktop.next_spawn(Spawning {
        without_terminal: true,
        ..Spawning::default()
    });
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    assert_eq!(
        failure(&reply),
        (
            503,
            "the launcher failed: needs a terminal on its standard input and output",
            None
        )
    );
    let (others, _) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(
        others,
        [
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ]
    );
    assert_eq!(Shown::of(desktop), shown);
    assert_eq!(left_by_sessions(desktop), Vec::<OsString>::new());
    assert!(!desktop.sandbox.a_default_stand_in_ran());
}

/// Puts a script in the place of the board's binary, which the terminal of a start runs. `script`
/// is given the path the binary is moved to.
fn run_in_place_of_the_binary(starting: &Starting, script: impl FnOnce(&Path) -> String) {
    let binary = starting.board.checkout().join(".bin/session-board");
    let moved = binary.with_file_name("the-binary");
    fs::rename(&binary, &moved).expect("the binary is moved");
    fs::write(&binary, script(&moved)).expect("a script in its place");
    fs::set_permissions(&binary, Permissions::from_mode(0o755)).expect("it is runnable");
}

/// Asserts that a start in `location`, whose launcher `script` runs, fails with `reason` of the
/// binary's path, with no program run and nothing left.
fn assert_start_without_the_hook_set_fails(
    location: &str,
    script: impl FnOnce(&Path) -> String,
    reason: impl FnOnce(&Path) -> String,
) {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    desktop.add_window(FIRST_OUTPUT);
    let shown = Shown::of(desktop);
    run_in_place_of_the_binary(&starting, script);
    let directory = starting.directory_in_work_root("harbor-app");

    let reply = starting.start(&json!({"directory": path_arg(&directory), "location": location}));

    let binary = starting.board.checkout().join(".bin/the-binary");
    assert_eq!(
        failure(&reply),
        (
            503,
            format!("the launcher failed: {}", reason(&binary)).as_str(),
            None
        )
    );
    assert_eq!(Shown::of(desktop), shown);
    assert_eq!(left_by_sessions(desktop), Vec::<OsString>::new());
    assert!(!desktop.sandbox.a_default_stand_in_ran());
}

#[test]
fn a_launcher_whose_settings_cannot_take_the_hook_set_fails_the_start() {
    assert_start_without_the_hook_set_fails(
        "host",
        |binary| {
            format!(
                "#!/bin/sh\nexec '{}' \"$@\" --settings '{{'\n",
                binary.display()
            )
        },
        |_| {
            "the --settings value is not a JSON object; correct what --settings is given, or leave \
             it out"
                .to_owned()
        },
    );
}

#[test]
fn a_launcher_that_cannot_tell_a_cage_where_the_board_is_fails_the_start() {
    assert_start_without_the_hook_set_fails(
        "cage",
        |binary| {
            format!(
                "#!/bin/sh\nSESSION_BOARD_PORT=x exec '{}' \"$@\"\n",
                binary.display()
            )
        },
        |_| {
            "a cage's hooks cannot be told where the board is: SESSION_BOARD_PORT must be a port \
             number, got \"x\"; correct SESSION_BOARD_PORT, SESSION_BOARD_STATE or HOME"
                .to_owned()
        },
    );
}

#[test]
fn a_launcher_whose_executable_is_gone_fails_the_start() {
    assert_start_without_the_hook_set_fails("host", unlinked_run_of, |binary| {
        format!(
            "the session-board executable {}.run (deleted) is gone; build it again with \
             scripts/build",
            binary.display()
        )
    });
}

#[test]
fn a_program_that_ends_at_once_fails_the_start_with_its_output() {
    let starting = Starting::new(&[]);
    let desktop = &starting.desktop;
    desktop
        .sandbox
        .stand_in("claude", "#!/bin/sh\necho boom\nexit 3\n");
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let shown = Shown::of(desktop);
    let directory = starting.directory_outside_work_roots("harbor-app");

    let reply = starting.start(&host_request(&directory));

    let (status, error, output) = failure(&reply);
    assert_eq!(
        (status, error),
        (503, "the session ended at once with exit status 3")
    );
    assert_eq!(output.map(str::trim), Some("boom"));
    let (others, _) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(
        others,
        [
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ]
    );
    assert_eq!(Shown::of(desktop), shown);
    wait_until(
        || left_by_sessions(desktop).is_empty(),
        PATIENCE,
        "the session host to be gone",
    );
}

#[test]
fn a_window_that_opens_on_another_workspace_is_reported_and_left_there() {
    let starting = Starting::new(&[]);
    starting.record("claude");
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let shown_workspace = desktop.workspace_id(FIRST_OUTPUT, 1);
    desktop.next_spawn(Spawning {
        window: WindowOpening::On(shown_workspace.clone()),
        ..Spawning::default()
    });
    let directory = starting.directory_outside_work_roots("harbor-app");

    let (status, reply) = starting.start(&host_request(&directory));

    assert_eq!(status, 200, "{reply}");
    let name = reply["name"].as_str().expect("a name");
    assert_eq!(
        reply["warning"],
        format!(
            "the session {name} runs, but its window opened on workspace 1 of DP-1, not on a new \
             workspace; it was left there"
        )
    );
    assert_eq!(
        reply.as_object().map(serde_json::Map::len),
        Some(3),
        "{reply}"
    );
    assert_eq!(reply["startingTerminal"], true, "{reply}");
    assert_requests(
        desktop,
        &starting.terminal_words(),
        &[
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ],
    );
    starting.recorded("claude");
    assert!(desktop.sandbox.socket_path(name).exists());
    let windows = desktop.windows();
    assert_eq!(windows.len(), 2, "{windows:?}");
    assert_eq!(windows[1].workspace, shown_workspace);
}

#[test]
fn two_starts_at_once_run_one_after_the_other_while_the_board_answers() {
    let starting = Starting::new(&[]);
    starting.record("claude");
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    desktop.hold_spawns();
    let first = host_request(&starting.directory_outside_work_roots("first-app"));
    let second = host_request(&starting.directory_outside_work_roots("second-app"));
    let port = starting.board.port;

    let (first_reply, second_reply) = thread::scope(|scope| {
        let first = scope.spawn(|| post_start(port, &first));
        wait_until(
            || {
                desktop
                    .umbriel_requests()
                    .iter()
                    .any(|request| request[0] == "spawn")
            },
            PATIENCE,
            "the first start to spawn its terminal",
        );
        let second = scope.spawn(|| post_start(port, &second));
        thread::sleep(SECOND_START_ARRIVES);

        let asked = Instant::now();
        let board = starting.board.api("GET", "board", None);
        assert!(
            asked.elapsed() < BOARD_ANSWERS_WITHIN,
            "the board took {:?} to answer",
            asked.elapsed()
        );
        assert!(board["sessions"].is_array(), "{board}");
        let waiting = desktop.umbriel_calls();
        let spawned_at = waiting
            .iter()
            .position(|call| call.words[..2] == words(&["msg", "spawn"]))
            .expect("the first start spawned");
        assert!(
            waiting[spawned_at + 1..]
                .iter()
                .all(|call| call.words == words(&["windows", "--json"])),
            "the second start reached the window manager while the first waited: {waiting:?}"
        );

        desktop.release_spawns();
        (
            first.join().expect("the first start ends"),
            second.join().expect("the second start ends"),
        )
    });

    for (status, reply) in [&first_reply, &second_reply] {
        assert_eq!(*status, 200, "{reply}");
        assert_eq!(
            reply.as_object().map(serde_json::Map::len),
            Some(2),
            "{reply}"
        );
        assert_eq!(reply["startingTerminal"], true, "{reply}");
    }
    assert_eq!(first_reply.1["name"], "first-app");
    assert_eq!(second_reply.1["name"], "second-app");
    let calls = desktop.umbriel_calls();
    let first_return = calls
        .iter()
        .position(|call| call.words[..2] == words(&["msg", "window-focus"]))
        .expect("the first start returned the focus");
    assert_eq!(calls[first_return + 1].words, words(&["outputs", "--json"]));
    let requests: Vec<Vec<String>> = desktop
        .umbriel_requests()
        .into_iter()
        .map(|request| {
            if request[0] == "spawn" {
                words(&["spawn"])
            } else {
                request
            }
        })
        .collect();
    assert_eq!(
        requests,
        [
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
            switch(3, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ]
    );
    assert_eq!(desktop.spawned().len(), 2);
}

#[test]
fn a_start_whose_client_left_still_holds_the_lock_and_is_recorded() {
    let starting = Starting::new(&[]);
    starting.record("claude");
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    desktop.hold_spawns();
    let first = host_request(&starting.directory_outside_work_roots("first-app"));
    let second = host_request(&starting.directory_outside_work_roots("second-app"));
    let port = starting.board.port;

    let first_client = post_start_unanswered(port, &first);
    wait_until(
        || {
            desktop
                .umbriel_requests()
                .iter()
                .any(|request| request[0] == "spawn")
        },
        PATIENCE,
        "the first start to spawn its terminal",
    );
    drop(first_client);
    // Long enough for the server to have noticed the client's departure.
    thread::sleep(SECOND_START_ARRIVES);

    let second_reply = thread::scope(|scope| {
        let second = scope.spawn(|| post_start(port, &second));
        thread::sleep(SECOND_START_ARRIVES);
        let waiting = desktop.umbriel_calls();
        let spawned_at = waiting
            .iter()
            .position(|call| call.words[..2] == words(&["msg", "spawn"]))
            .expect("the first start spawned");
        assert!(
            waiting[spawned_at + 1..]
                .iter()
                .all(|call| call.words == words(&["windows", "--json"])),
            "the second start reached the window manager while the first waited: {waiting:?}"
        );

        desktop.release_spawns();
        second.join().expect("the second start ends")
    });

    assert_eq!(second_reply.0, 200, "{}", second_reply.1);
    assert_eq!(second_reply.1["name"], "second-app");
    let requests: Vec<Vec<String>> = desktop
        .umbriel_requests()
        .into_iter()
        .map(|request| {
            if request[0] == "spawn" {
                words(&["spawn"])
            } else {
                request
            }
        })
        .collect();
    assert_eq!(
        requests,
        [
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
            switch(3, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&earlier_window),
        ]
    );
    let events = starting
        .board
        .wait_for_events("session_started", 2, PATIENCE);
    let names: Vec<&Value> = events.iter().map(|event| &event["name"]).collect();
    assert_eq!(names, ["first-app", "second-app"], "{events:?}");
}
