//! A start while the monitors are powered off, through the real board server on the stand-in
//! desktop as umbriel 1.1.0 was recorded with both monitors off: the terminal's window has no
//! workspace, so the start asks for no workspace, only for the spawn. When a window had the focus
//! as the monitors went off, the start then asks to focus it again, because umbriel moves that
//! focus to the waiting window. Also the starts that depart from that record: a monitor that is
//! lit, outputs that do not say whether they are powered, a window manager that fails, and a
//! window that opens somewhere after all.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::path::Path;

use pty::{
    Desktop, DesktopOutput, DesktopWindow, DesktopWorkspace, FIRST_OUTPUT, PATIENCE, SECOND_OUTPUT,
    Spawning, Starting, WindowOpening, assert_requests, focus, path_arg, separate_spawn, switch,
    wait_until, words,
};
use serde_json::{Value, json};

/// The output of the recorded desktop that [`Desktop::new`] has no counterpart of.
const LAPTOP_SCREEN: &str = "eDP-1";
const LAPTOP_SCREEN_IDENTITY: &str = "Lenovo Group Limited 0x40A9 Unknown";
const REFUSED_OUTPUTS: &str = "error: no outputs";
const UNREACHABLE: &str = "error: cannot connect to umbriel socket (is the compositor running?)";

fn host_request(directory: &Path) -> Value {
    json!({"directory": path_arg(directory), "location": "host"})
}

fn cage_request(directory: &Path) -> Value {
    json!({"directory": path_arg(directory), "location": "cage"})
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

fn umbriel_program(desktop: &Desktop) -> String {
    path_arg(&desktop.stand_ins().join("umbriel")).to_owned()
}

/// The sentence of a start whose window waits for a monitor.
fn waiting_warning(name: &str) -> String {
    format!(
        "the session {name} runs, but the monitors are powered off, so its window has no \
         workspace of its own; it will appear on the workspace a monitor shows when the monitors \
         come on"
    )
}

/// What a desktop is before a start, to compare with what it is after.
#[derive(Debug, PartialEq, Eq)]
struct Shown {
    outputs: Vec<DesktopOutput>,
    workspaces: Vec<DesktopWorkspace>,
    windows: Vec<DesktopWindow>,
}

impl Shown {
    fn of(desktop: &Desktop) -> Self {
        Self {
            outputs: desktop.outputs(),
            workspaces: desktop.workspaces(),
            windows: desktop.windows(),
        }
    }
}

fn monitors_off(settings: &[(&str, &str)]) -> Starting {
    let starting = Starting::on(Desktop::powered_off_as_recorded(), settings);
    starting.record("claude");
    starting.record("claude-cage");
    starting
}

/// Asserts that the reply is a start that warned, and returns the name and the warning.
fn started_with_warning(reply: &(u16, Value)) -> (&str, &str) {
    let (status, body) = reply;
    assert_eq!(*status, 200, "{body}");
    assert_eq!(
        body.as_object().map(serde_json::Map::len),
        Some(3),
        "{body}"
    );
    assert_eq!(body["startingTerminal"], true, "{body}");
    (
        body["name"].as_str().expect("a name"),
        body["warning"].as_str().expect("a warning"),
    )
}

/// Asserts that a start sent the spawn and nothing else, and returns the command line.
fn assert_only_spawned(starting: &Starting) -> String {
    let (others, line) = separate_spawn(&starting.desktop.umbriel_requests());
    assert_eq!(others, [words(&["spawn"])]);
    line
}

/// Asserts that the one new window is the session's, which has no workspace and no output, and
/// that nothing else of the desktop changed.
fn assert_window_waits(desktop: &Desktop, before: &Shown) {
    let spawned = desktop.wait_for_spawns(1);
    let after = Shown::of(desktop);
    assert_eq!(after.outputs, before.outputs);
    assert_eq!(after.workspaces, before.workspaces);
    assert_eq!(after.windows[..before.windows.len()], before.windows);
    let [window] = &after.windows[before.windows.len()..] else {
        panic!("one window opened: {:?}", after.windows);
    };
    assert_eq!(window.pid, spawned[0].pid);
    assert_eq!(
        (window.workspace.as_str(), window.output.as_str()),
        ("", "")
    );
}

fn assert_session_started(starting: &Starting, expected: &Value) {
    let events = starting
        .board
        .wait_for_events("session_started", 1, PATIENCE);
    assert_eq!(events.len(), 1, "{events:?}");
    let mut event = events[0].clone();
    assert!(event["at"].is_string(), "{event}");
    event.as_object_mut().expect("an object").remove("at");
    assert_eq!(&event, expected);
}

mod monitors_off {
    use super::*;

    fn assert_waiting_start(starting: &Starting, request: &Value) -> String {
        let before = Shown::of(&starting.desktop);

        let reply = starting.start(request);

        let (name, warning) = started_with_warning(&reply);
        assert_eq!(warning, waiting_warning(name));
        assert_requests(
            &starting.desktop,
            &starting.terminal_words(),
            &[words(&["spawn"])],
        );
        assert_window_waits(&starting.desktop, &before);
        name.to_owned()
    }

    #[test]
    fn a_host_session_gets_a_window_with_no_workspace_and_a_warning() {
        let starting = monitors_off(&[]);
        let directory = starting.directory_outside_work_roots("harbor-app");

        let name = assert_waiting_start(&starting, &host_request(&directory));

        assert_session_started(
            &starting,
            &json!({
                "event": "session_started",
                "name": name,
                "location": "host",
                "directory": path_arg(&directory),
                "remote": "127.0.0.1",
            }),
        );
    }

    #[test]
    fn a_cage_session_gets_a_window_with_no_workspace_and_a_warning() {
        let starting = monitors_off(&[]);
        let directory = starting.directory_in_work_root("harbor-app");

        let name = assert_waiting_start(&starting, &cage_request(&directory));

        assert_session_started(
            &starting,
            &json!({
                "event": "session_started",
                "name": name,
                "location": "cage",
                "directory": path_arg(&directory),
                "mode": "auto",
                "remote": "127.0.0.1",
            }),
        );
    }

    #[test]
    fn the_session_output_plays_no_part_and_is_not_mentioned() {
        let starting = monitors_off(&[("SESSION_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
        let directory = starting.directory_outside_work_roots("harbor-app");

        assert_waiting_start(&starting, &host_request(&directory));
    }

    #[test]
    fn a_refused_spawn_is_reported_with_umbriels_words_and_nothing_else_was_asked() {
        let starting = monitors_off(&[]);
        let desktop = &starting.desktop;
        desktop.fail_umbriel("msg spawn", 1, "error: spawn refused");
        let before = Shown::of(desktop);
        let directory = starting.directory_outside_work_roots("harbor-app");

        let reply = starting.start(&host_request(&directory));

        let line = assert_only_spawned(&starting);
        let umbriel = umbriel_program(desktop);
        assert_eq!(
            failure(&reply),
            (
                503,
                format!(
                    "the terminal could not be started: the window manager refused \
                     `{umbriel} msg spawn {line}`: error: spawn refused"
                )
                .as_str(),
                None
            )
        );
        assert_eq!(Shown::of(desktop), before);
        assert_eq!(desktop.terminal_calls(), []);
        assert_eq!(desktop.spawned(), []);
    }

    #[test]
    fn a_window_that_never_appears_fails_after_the_wait_with_only_the_spawn_asked() {
        let starting = monitors_off(&[]);
        let desktop = &starting.desktop;
        desktop.hold_spawns();
        let before = Shown::of(desktop);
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
        assert_only_spawned(&starting);
        assert_eq!(Shown::of(desktop), before);
        assert_eq!(desktop.terminal_calls(), []);
    }

    #[test]
    fn a_window_put_on_a_workspace_after_all_is_reported_and_left_there() {
        let starting = monitors_off(&[]);
        let desktop = &starting.desktop;
        let workspace = desktop.workspace_id(SECOND_OUTPUT, 2);
        desktop.next_spawn(Spawning {
            window: WindowOpening::On(workspace.clone()),
            ..Spawning::default()
        });
        let before = Shown::of(desktop);
        let directory = starting.directory_outside_work_roots("harbor-app");

        let reply = starting.start(&host_request(&directory));

        let (name, warning) = started_with_warning(&reply);
        assert_eq!(
            warning,
            format!(
                "the session {name} runs, but its window opened on workspace 2 of DP-3, not on a \
                 new workspace; it was left there"
            )
        );
        assert_only_spawned(&starting);
        let spawned = desktop.wait_for_spawns(1);
        let after = Shown::of(desktop);
        assert_eq!(after.outputs, before.outputs);
        let layout = |shown: &Shown| -> Vec<(String, u32, String)> {
            shown
                .workspaces
                .iter()
                .map(|workspace| {
                    (
                        workspace.id.clone(),
                        workspace.index,
                        workspace.output.clone(),
                    )
                })
                .collect()
        };
        assert_eq!(layout(&after), layout(&before));
        let [window] = &after.windows[before.windows.len()..] else {
            panic!("one window opened: {:?}", after.windows);
        };
        assert_eq!(window.pid, spawned[0].pid);
        assert_eq!(
            (window.workspace.as_str(), window.output.as_str()),
            (workspace.as_str(), SECOND_OUTPUT)
        );
    }
}

mod monitors_off_with_a_window_focused {
    use super::*;

    /// A screens-off desktop on which one of the user's windows kept the focus, and that window.
    fn keeping_focus() -> (Starting, String) {
        let starting = monitors_off(&[]);
        let window = starting.desktop.windows()[0].id.clone();
        starting.desktop.keep_focus_in_the_dark(&window);
        (starting, window)
    }

    /// The desktop acts on a request a moment after it has answered it.
    fn wait_for_focus(desktop: &Desktop, window: &str) {
        wait_until(
            || desktop.focused_window().as_deref() == Some(window),
            PATIENCE,
            "the focus to be given back",
        );
    }

    #[test]
    fn the_focus_is_given_back_after_the_spawn_and_the_reply_is_the_same() {
        let (starting, window) = keeping_focus();
        let desktop = &starting.desktop;
        let before = Shown::of(desktop);
        let directory = starting.directory_outside_work_roots("harbor-app");

        let reply = starting.start(&host_request(&directory));

        let (name, warning) = started_with_warning(&reply);
        assert_eq!(warning, waiting_warning(name));
        assert_requests(
            desktop,
            &starting.terminal_words(),
            &[words(&["spawn"]), focus(&window)],
        );
        assert_window_waits(desktop, &before);
        wait_for_focus(desktop, &window);
    }

    #[test]
    fn a_refused_focus_request_leaves_the_reply_successful() {
        let (starting, window) = keeping_focus();
        let desktop = &starting.desktop;
        desktop.fail_umbriel("msg window-focus", 1, "error: focus refused");
        let before = Shown::of(desktop);
        let directory = starting.directory_outside_work_roots("harbor-app");

        let reply = starting.start(&host_request(&directory));

        let (name, warning) = started_with_warning(&reply);
        assert_eq!(warning, waiting_warning(name));
        assert_requests(
            desktop,
            &starting.terminal_words(),
            &[words(&["spawn"]), focus(&window)],
        );
        assert_window_waits(desktop, &before);
        let waiting = desktop.windows().last().map(|window| window.id.clone());
        assert_eq!(desktop.focused_window(), waiting);
    }

    #[test]
    fn a_window_that_never_appears_fails_the_same_way_and_the_focus_is_given_back() {
        let (starting, window) = keeping_focus();
        let desktop = &starting.desktop;
        desktop.hold_spawns();
        let before = Shown::of(desktop);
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
        assert_eq!(others, [words(&["spawn"]), focus(&window)]);
        assert_eq!(Shown::of(desktop), before);
        assert_eq!(desktop.focused_window(), Some(window));
        assert_eq!(desktop.terminal_calls(), []);
    }
}

mod one_monitor_lit {
    use super::*;

    #[test]
    fn a_session_output_that_is_powered_off_gives_way_to_the_lit_output_with_a_warning() {
        let starting = monitors_off(&[("SESSION_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
        let desktop = &starting.desktop;
        desktop.set_output_powered(LAPTOP_SCREEN, Some(true));
        desktop.focus_output(LAPTOP_SCREEN);
        let earlier_window = desktop.add_window(LAPTOP_SCREEN);
        let new_workspace = desktop.workspace_id(LAPTOP_SCREEN, 2);
        let directory = starting.directory_outside_work_roots("harbor-app");

        let reply = starting.start(&host_request(&directory));

        let (_, warning) = started_with_warning(&reply);
        assert_eq!(
            warning,
            format!(
                "the session output DP-3 is powered off, so the window opened on {LAPTOP_SCREEN} \
                 ({LAPTOP_SCREEN_IDENTITY})"
            )
        );
        assert_requests(
            desktop,
            &starting.terminal_words(),
            &[
                switch(2, LAPTOP_SCREEN),
                words(&["spawn"]),
                switch(1, LAPTOP_SCREEN),
                focus(&earlier_window),
            ],
        );
        let spawned = desktop.wait_for_spawns(1);
        assert!(
            desktop
                .windows()
                .iter()
                .any(|window| window.pid == spawned[0].pid && window.workspace == new_workspace)
        );
    }

    #[test]
    fn outputs_that_do_not_say_whether_they_are_powered_start_as_ordinary() {
        let starting = Starting::new(&[("SESSION_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
        starting.record("claude");
        let desktop = &starting.desktop;
        desktop.add_output(SECOND_OUTPUT);
        for output in [FIRST_OUTPUT, SECOND_OUTPUT] {
            desktop.set_output_powered(output, None);
        }
        desktop.add_window(SECOND_OUTPUT);
        let earlier_window = desktop.add_window(FIRST_OUTPUT);
        let new_workspace = desktop.workspace_id(SECOND_OUTPUT, 2);
        let directory = starting.directory_outside_work_roots("harbor-app");

        starting.start_cleanly(&host_request(&directory));

        assert_requests(
            desktop,
            &starting.terminal_words(),
            &[
                switch(2, SECOND_OUTPUT),
                words(&["spawn"]),
                switch(1, SECOND_OUTPUT),
                switch(1, FIRST_OUTPUT),
                focus(&earlier_window),
            ],
        );
        let spawned = desktop.wait_for_spawns(1);
        assert!(
            desktop
                .windows()
                .iter()
                .any(|window| window.pid == spawned[0].pid && window.workspace == new_workspace)
        );
    }
}

mod window_manager_failing {
    use super::*;

    fn assert_start_refused(starting: &Starting, reason: &str) {
        let directory = starting.directory_outside_work_roots("harbor-app");

        let reply = starting.start(&host_request(&directory));

        assert_eq!(failure(&reply), (503, reason, None));
        let desktop = &starting.desktop;
        assert_eq!(desktop.umbriel_requests(), Vec::<Vec<String>>::new());
        assert_eq!(desktop.terminal_calls(), []);
        assert_eq!(desktop.spawned(), []);
        assert_eq!(desktop.systemd_run_calls(), Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_start_whose_outputs_are_refused_spawns_nothing() {
        let starting = Starting::new(&[]);
        starting.desktop.fail_umbriel("outputs", 1, REFUSED_OUTPUTS);

        assert_start_refused(
            &starting,
            &format!(
                "the window manager refused `{} outputs --json`: {REFUSED_OUTPUTS}",
                umbriel_program(&starting.desktop)
            ),
        );
    }

    #[test]
    fn a_start_whose_compositor_cannot_be_reached_spawns_nothing() {
        let starting = Starting::new(&[]);
        starting.desktop.fail_umbriel("outputs", 1, UNREACHABLE);

        assert_start_refused(
            &starting,
            &format!("the window manager cannot be reached: {UNREACHABLE}"),
        );
    }
}
