//! A start without a window, and a window opened later for a session that runs, end to end: a real
//! board server, a real launcher and session host, and the stand-in desktop.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use board_session_host::Size;
use board_session_host::protocol::{Message, Role, SessionInfo};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::common::Asked;
use crate::pty::{
    ASKED_SESSION_ID, ControlView, FIRST_OUTPUT, PATIENCE, Peer, Spawning, Starting, Terminal,
    WindowOpening, board_state, focus, host_request, path_arg, resumed_start_path, separate_spawn,
    switch, wait_until, words,
};

const SETTING_OFF: (&str, &str) = ("AGENT_BOARD_START_WINDOW", "0");
const WINDOW_OPENED: &str = "session_window_opened";
const NO_DISPLAY: &str = "no desktop session is reachable: the user manager's environment has \
                          neither WAYLAND_DISPLAY nor DISPLAY";
/// The size of a session that no viewer has given another one.
const SIZE_WITHOUT_A_VIEWER: Size = Size {
    cols: 100,
    rows: 30,
};

/// A start in `directory` on the host that says whether it wants a window.
fn request(directory: &Path, window: bool) -> Value {
    let mut request = host_request(directory);
    request["window"] = json!(window);
    request
}

/// Has the desktop run the next command as a unit of the user manager runs: with no terminal and
/// no window.
fn plan_a_unit(starting: &Starting) {
    starting.desktop.next_spawn(Spawning {
        window: WindowOpening::Never,
        without_terminal: true,
        ..Spawning::default()
    });
}

/// The asked session as the page gets it, if it is there.
fn shown(starting: &Starting) -> Option<Value> {
    board_state(&starting.board)["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|session| session["id"] == ASKED_SESSION_ID)
        .cloned()
}

fn is_live(starting: &Starting) -> bool {
    shown(starting).is_some_and(|session| session["live"] == true)
}

fn wait_until_linked(starting: &Starting, name: &str) {
    wait_until(
        || {
            shown(starting)
                .is_some_and(|session| session["live"] == true && session["name"] == name)
        },
        PATIENCE,
        "the session to register and link",
    );
}

fn wait_until_typed(starting: &Starting, text: &str) {
    wait_until(|| starting.typed().contains(text), PATIENCE, text);
}

/// What the session host tells a listing.
fn listed(starting: &Starting, name: &str) -> SessionInfo {
    Peer::connect(&starting.desktop.sandbox, name, Role::Listing).info()
}

/// A session that a start without a window brought up, and its name.
fn started_without_a_window() -> (Starting, String) {
    started_without_a_window_on(&[])
}

/// Like [`started_without_a_window`], on a board with `settings`.
fn started_without_a_window_on(settings: &[(&str, &str)]) -> (Starting, String) {
    let starting = Starting::new(settings);
    starting.register(ASKED_SESSION_ID);
    let directory = starting.directory_outside_work_roots("harbor-app");
    plan_a_unit(&starting);
    let name = starting.start_cleanly(&request(&directory, false));
    wait_until_linked(&starting, &name);
    (starting, name)
}

/// Asserts that one unit ran, and that neither the terminal nor the window manager was called.
fn assert_only_a_unit_ran(starting: &Starting) {
    let units = starting.desktop.systemd_run_calls();
    assert_eq!(units.len(), 1, "{units:?}");
    assert_no_window_asked_for(starting);
    let windows = starting.desktop.windows();
    assert!(windows.is_empty(), "{windows:?}");
}

fn assert_no_window_asked_for(starting: &Starting) {
    let terminals = starting.desktop.terminal_calls();
    assert!(terminals.is_empty(), "{terminals:?}");
    let requests = starting.desktop.umbriel_calls();
    assert!(requests.is_empty(), "{requests:?}");
}

/// The requests of one window on a workspace of its own that gives the keyboard back to `earlier`.
fn requests_of_a_window(earlier: &str) -> [Vec<String>; 4] {
    [
        switch(2, FIRST_OUTPUT),
        words(&["spawn"]),
        switch(1, FIRST_OUTPUT),
        focus(earlier),
    ]
}

fn ask_for_a_window_of(starting: &Starting, sid: &str, body: &Value) -> (u16, Value) {
    starting
        .board
        .send_over_the_owners_channel(&format!("sessions/{sid}/window"), body)
}

fn ask_for_a_window(starting: &Starting) -> (u16, Value) {
    ask_for_a_window_of(starting, ASKED_SESSION_ID, &json!({}))
}

/// Like [`ask_for_a_window`], for a request that waits for one of the server's own timeouts or for
/// what the test does meanwhile.
fn ask_slowly_for_a_window(starting: &Starting) -> Asked {
    starting.board.send_slowly_over_the_owners_channel(
        &format!("sessions/{ASKED_SESSION_ID}/window"),
        &json!({}),
    )
}

fn wait_until_a_window_is_asked_for(starting: &Starting) {
    wait_until(
        || {
            let requests = starting.desktop.umbriel_requests();
            requests.iter().any(|request| request[0] == "spawn")
        },
        PATIENCE,
        "the window's terminal to be asked for",
    );
}

/// Runs the terminal that was held back while its opening failed, and asserts that it ends by
/// itself with nothing attached, and that the next request, answered with `opened`, opens the only
/// window of the session.
fn assert_the_late_terminal_leaves_room_for_one_window(
    starting: &Starting,
    name: &str,
    opened: &(u16, Value),
) {
    let desktop = &starting.desktop;
    desktop.release_spawns();
    let late = desktop.wait_for_spawns(2)[1].pid;
    wait_until(
        || desktop.has_ended(late) || !listed(starting, name).viewers.is_empty(),
        PATIENCE,
        "the late terminal to end or to attach",
    );
    let viewers = listed(starting, name).viewers;
    assert!(
        viewers.is_empty(),
        "the late terminal attached: {viewers:?}"
    );
    assert_runs_on_without_a_window(starting, name);
    let windows_before = desktop.windows().len();

    assert_eq!(&ask_for_a_window(starting), opened);

    wait_until(
        || listed(starting, name).viewers.len() == 1,
        PATIENCE,
        "the window's terminal to be the only viewer",
    );
    let spawned = desktop.spawned();
    assert_eq!(spawned.len(), 3, "{spawned:?}");
    assert!(!desktop.has_ended(spawned[2].pid));
    wait_until(
        || desktop.windows().len() == windows_before + 1,
        PATIENCE,
        "one window more",
    );
    let events = starting.board.events(Some(WINDOW_OPENED));
    assert_eq!(events.len(), 1, "{events:?}");
}

/// The answer to a request that opened a window on the new workspace `workspace`.
fn opened_on_workspace(workspace: u32) -> (u16, Value) {
    (
        200,
        json!({"window": {
            "outcome": "opened",
            "output": FIRST_OUTPUT,
            "workspace": workspace.to_string(),
            "newWorkspace": true,
            "says": format!("A window opened on workspace {workspace} of {FIRST_OUTPUT}"),
        }}),
    )
}

/// Asserts that a request for a window is answered that one is still open, and that nothing was
/// asked of the desktop for it.
fn assert_still_open(starting: &Starting) {
    let desktop = &starting.desktop;
    let before = (
        desktop.terminal_calls().len(),
        desktop.umbriel_requests(),
        desktop.windows().len(),
        starting.board.events(Some(WINDOW_OPENED)).len(),
    );

    assert_eq!(
        ask_for_a_window(starting),
        (
            200,
            json!({"window": {
                "outcome": "alreadyOpen",
                "says": "A window the board opened for this session is still open on the desktop; \
                         no other was opened",
            }})
        )
    );

    let after = (
        desktop.terminal_calls().len(),
        desktop.umbriel_requests(),
        desktop.windows().len(),
        starting.board.events(Some(WINDOW_OPENED)).len(),
    );
    assert_eq!(after, before);
}

/// Asserts that the session runs on after a window that did not open, which left no event.
fn assert_runs_on_without_a_window(starting: &Starting, name: &str) {
    assert!(is_live(starting));
    assert_eq!(listed(starting, name).viewers.len(), 0);
    let events = starting.board.events(Some(WINDOW_OPENED));
    assert!(events.is_empty(), "{events:?}");
}

/// Puts a script in the place of the board's binary that has every launcher fail, as its program is
/// given settings that are not JSON.
fn break_the_launcher(starting: &Starting) {
    let binary = starting.board.checkout().join(".bin/agent-board");
    let moved = binary.with_file_name("the-binary");
    fs::rename(&binary, &moved).expect("the binary is moved");
    let script = format!(
        "#!/bin/sh\nexec '{}' \"$@\" --settings '{{'\n",
        moved.display()
    );
    fs::write(&binary, script).expect("a script in its place");
    fs::set_permissions(&binary, Permissions::from_mode(0o755)).expect("it is runnable");
}

#[test]
fn a_start_without_a_window_registers_and_links_and_uses_no_desktop() {
    for (settings, window) in [(vec![], Some(false)), (vec![SETTING_OFF], None)] {
        let starting = Starting::new(&settings);
        starting.register(ASKED_SESSION_ID);
        let directory = starting.directory_outside_work_roots("harbor-app");
        plan_a_unit(&starting);

        let name = starting.start_cleanly(&window.map_or_else(
            || host_request(&directory),
            |window| request(&directory, window),
        ));

        wait_until_linked(&starting, &name);
        let session = starting.board.page_session(ASKED_SESSION_ID);
        assert_eq!(session["location"], "host");
        assert_only_a_unit_ran(&starting);
    }
}

#[test]
fn with_the_setting_off_a_start_that_asks_for_a_window_gets_one() {
    let starting = Starting::new(&[SETTING_OFF]);
    let desktop = &starting.desktop;
    let earlier = desktop.add_window(FIRST_OUTPUT);
    starting.register(ASKED_SESSION_ID);
    let directory = starting.directory_outside_work_roots("harbor-app");

    let name = starting.start_cleanly(&request(&directory, true));

    wait_until_linked(&starting, &name);
    let (requests, _) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(requests, requests_of_a_window(&earlier));
    let units = desktop.systemd_run_calls();
    assert!(units.is_empty(), "{units:?}");
    let terminal = starting.terminal_words();
    assert!(terminal.iter().any(|word| word == "launch"), "{terminal:?}");
    assert!(
        !terminal.iter().any(|word| word == "--no-terminal"),
        "{terminal:?}"
    );
    assert_eq!(desktop.windows().len(), 2);
}

#[test]
fn without_a_display_only_a_start_without_a_window_comes_up() {
    let starting = Starting::new(&[]);
    starting.desktop.remove_variable("WAYLAND_DISPLAY");
    starting.register(ASKED_SESSION_ID);
    let directory = starting.directory_outside_work_roots("harbor-app");

    assert_eq!(
        starting.start(&request(&directory, true)),
        (503, json!({"error": NO_DISPLAY}))
    );

    plan_a_unit(&starting);
    let name = starting.start_cleanly(&request(&directory, false));
    wait_until_linked(&starting, &name);
    assert_only_a_unit_ran(&starting);
}

#[test]
fn a_session_without_a_viewer_is_typed_into_and_then_sized_and_attached_to() {
    let (starting, name) = started_without_a_window();
    let before = listed(&starting, &name);
    assert!(before.viewers.is_empty(), "{:?}", before.viewers);
    assert_eq!(before.size, SIZE_WITHOUT_A_VIEWER);

    let mut server = Peer::connect(&starting.desktop.sandbox, &name, Role::Server);
    assert!(server.info().takes_deliveries);
    server.send(Message::Deliver {
        text: "typed with no viewer".to_owned(),
    });
    wait_until_typed(&starting, "typed with no viewer");
    server.close();

    let mut page = ControlView::connect(starting.board.port, ASKED_SESSION_ID);
    page.send_fit(71, 19);
    wait_until(
        || listed(&starting, &name).size == Size { cols: 71, rows: 19 },
        PATIENCE,
        "the page to set the size",
    );

    let terminal = Terminal::new(Size { cols: 90, rows: 25 });
    let _attached = starting.desktop.sandbox.attach(&terminal, &name);
    terminal.write(b"typed at the desk");
    wait_until_typed(&starting, "typed at the desk");
}

#[test]
fn a_session_without_a_window_outlives_the_board_server() {
    let (starting, name) = started_without_a_window();

    starting.board.stop_serving();
    starting.board.start_serving();

    wait_until_linked(&starting, &name);
    let mut page = ControlView::connect(starting.board.port, ASKED_SESSION_ID).joined();
    page.send_input(b"typed after the restart");
    wait_until_typed(&starting, "typed after the restart");
}

#[test]
fn a_resumed_start_without_a_window_is_told_to_go_on_and_uses_no_desktop() {
    let starting = Starting::new(&[]);
    starting.register_resumed(None);
    let directory = starting.directory_outside_work_roots("harbor-app");
    starting.write_paused("host", &directory);
    plan_a_unit(&starting);

    let name = starting.resume(&json!({"window": false}));

    wait_until_linked(&starting, &name);
    wait_until_typed(&starting, "Board: resume");
    assert_only_a_unit_ran(&starting);
}

#[test]
fn a_launcher_that_fails_without_a_window_is_answered_with_its_reason() {
    const REASON: &str = "the launcher failed: the --settings value is not a JSON object; correct \
                          what --settings is given, or leave it out";
    let starting = Starting::new(&[]);
    let directory = starting.directory_outside_work_roots("harbor-app");
    starting.write_ended("host", &directory);
    break_the_launcher(&starting);

    plan_a_unit(&starting);
    assert_eq!(
        starting.start(&request(&directory, false)),
        (503, json!({"error": REASON}))
    );

    plan_a_unit(&starting);
    let (status, reply) = starting
        .board
        .send_over_the_owners_channel(&resumed_start_path(), &json!({"window": false}));
    assert_eq!(status, 503, "{reply}");
    assert_eq!(reply["error"], REASON);
    assert_no_window_asked_for(&starting);
}

#[test]
fn a_window_for_a_running_session_attaches_to_it_and_gives_the_keyboard_back() {
    let (starting, name) = started_without_a_window();
    let desktop = &starting.desktop;
    let earlier = desktop.add_window(FIRST_OUTPUT);

    assert_eq!(ask_for_a_window(&starting), opened_on_workspace(2));

    let terminal = starting.terminal_words();
    let opening = terminal.get(4).map_or("", String::as_str);
    assert_eq!(
        terminal,
        words(&[
            "-e",
            path_arg(&starting.board.entry()),
            "attach",
            "--opening",
            opening,
            &name
        ])
    );
    let (requests, _) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(requests, requests_of_a_window(&earlier));
    let windows = desktop.windows();
    assert_eq!(windows.len(), 2, "{windows:?}");
    let spawned = desktop.spawned();
    assert_eq!(spawned.len(), 2, "{spawned:?}");
    assert_eq!(windows[1].pid, spawned[1].pid);
    assert_eq!(windows[1].workspace, desktop.workspace_id(FIRST_OUTPUT, 2));
    assert_eq!(desktop.focused_window(), Some(earlier));
    wait_until(
        || listed(&starting, &name).viewers.len() == 1,
        PATIENCE,
        "the window's terminal to be a viewer",
    );
    let events = starting.board.events(Some(WINDOW_OPENED));
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["session"], ASKED_SESSION_ID);
    assert_eq!(events[0]["name"], name.as_str());
}

#[test]
fn a_window_is_found_while_another_terminal_is_attached() {
    let (starting, name) = started_without_a_window();
    let desktop = &starting.desktop;
    let terminal = Terminal::new(Size { cols: 90, rows: 25 });
    let attached = desktop.sandbox.attach(&terminal, &name);
    let attached_pid =
        u32::try_from(attached.pid().as_raw_nonzero().get()).expect("a process ID is positive");
    let earlier = desktop.add_window_on(&desktop.workspace_id(FIRST_OUTPUT, 1), attached_pid);

    assert_eq!(ask_for_a_window(&starting), opened_on_workspace(2));

    let (requests, _) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(requests, requests_of_a_window(&earlier));
    let windows = desktop.windows();
    assert_eq!(windows.len(), 2, "{windows:?}");
    let spawned = desktop.spawned();
    assert_eq!(spawned.len(), 2, "{spawned:?}");
    assert_eq!(windows[1].pid, spawned[1].pid);
    wait_until(
        || listed(&starting, &name).viewers.len() == 2,
        PATIENCE,
        "both terminals to be viewers",
    );
}

#[test]
fn no_other_window_opens_until_the_one_the_board_opened_is_closed() {
    let (starting, _) = started_without_a_window();
    let desktop = &starting.desktop;
    assert_eq!(ask_for_a_window(&starting), opened_on_workspace(1));

    assert_still_open(&starting);

    desktop.close_terminal(desktop.spawned()[1].pid);
    assert_eq!(ask_for_a_window(&starting), opened_on_workspace(2));
    assert_eq!(desktop.spawned().len(), 3);
    assert_eq!(starting.board.events(Some(WINDOW_OPENED)).len(), 2);
}

#[test]
fn a_window_from_before_an_update_of_the_board_is_still_known() {
    let (starting, _) = started_without_a_window();
    assert_eq!(ask_for_a_window(&starting), opened_on_workspace(1));

    let binary = starting.board.checkout().join(".bin/agent-board");
    let staged = binary.with_file_name("staged");
    fs::copy(&binary, &staged).expect("a new binary");
    fs::rename(&staged, &binary).expect("it takes the place of the old one");

    assert_still_open(&starting);
}

#[test]
fn a_window_opened_while_the_monitors_are_powered_off_waits() {
    let (starting, _) = started_without_a_window();
    starting.desktop.power_off();

    assert_eq!(
        ask_for_a_window(&starting),
        (
            200,
            json!({"window": {
                "outcome": "waiting",
                "says": "A window opened, but the monitors are powered off, so it has no workspace \
                         of its own; it will appear on the workspace a monitor shows when the \
                         monitors come on",
            }})
        )
    );
    assert_eq!(starting.board.events(Some(WINDOW_OPENED)).len(), 1);
}

#[test]
fn without_a_display_no_window_opens_for_a_running_session() {
    let (starting, name) = started_without_a_window();
    starting.desktop.remove_variable("WAYLAND_DISPLAY");

    assert_eq!(
        ask_for_a_window(&starting),
        (503, json!({"error": NO_DISPLAY}))
    );

    let terminals = starting.desktop.terminal_calls();
    assert!(terminals.is_empty(), "{terminals:?}");
    assert_runs_on_without_a_window(&starting, &name);
}

#[test]
fn a_window_the_window_manager_refuses_leaves_the_session_as_it_was() {
    let (starting, name) = started_without_a_window();
    starting
        .desktop
        .fail_umbriel("msg spawn", 3, "no room for a window");

    let (status, reply) = ask_for_a_window(&starting);

    assert_eq!(status, 503, "{reply}");
    let error = reply["error"].as_str().expect("a reason");
    assert!(
        error.starts_with("the window did not open: the terminal could not be started: "),
        "{error}"
    );
    assert!(error.ends_with("no room for a window"), "{error}");
    assert_runs_on_without_a_window(&starting, &name);
}

#[test]
fn a_terminal_that_comes_up_after_the_wait_for_its_window_attaches_to_nothing() {
    let (starting, name) = started_without_a_window();
    starting.desktop.hold_spawns();

    assert_eq!(
        ask_slowly_for_a_window(&starting).answer(),
        (
            503,
            json!({"error": "the window did not open within 15 seconds"})
        )
    );

    assert_the_late_terminal_leaves_room_for_one_window(&starting, &name, &opened_on_workspace(2));
}

#[test]
fn a_terminal_that_comes_up_after_the_window_manager_failed_attaches_to_nothing() {
    let (starting, name) = started_without_a_window();
    let desktop = &starting.desktop;
    desktop.hold_spawns();

    let asked = ask_slowly_for_a_window(&starting);
    wait_until_a_window_is_asked_for(&starting);
    desktop.fail_umbriel("windows", 1, "error: no list");
    let (status, reply) = asked.answer();
    desktop.stop_failing_umbriel("windows");

    assert_eq!(status, 503, "{reply}");
    let error = reply["error"].as_str().expect("a reason");
    assert!(error.starts_with("the window did not open: "), "{error}");
    assert!(error.ends_with("no list"), "{error}");
    assert_the_late_terminal_leaves_room_for_one_window(&starting, &name, &opened_on_workspace(2));
}

/// Asserts that a terminal the desktop started without answering the request for it attaches to
/// nothing, with a failure that ends with `ending`, and that the next request is answered with
/// `opened`.
fn assert_an_unanswered_request_leaves_no_window(
    (starting, name): (Starting, String),
    ending: &str,
    opened: &(u16, Value),
) {
    let desktop = &starting.desktop;
    desktop.hold_spawns();
    desktop.leave_spawns_unanswered();

    let (status, reply) = ask_slowly_for_a_window(&starting).answer();
    desktop.answer_spawns();

    assert_eq!(status, 503, "{reply}");
    let error = reply["error"].as_str().expect("a reason");
    assert!(
        error.starts_with("the window did not open: the terminal could not be started: "),
        "{error}"
    );
    assert!(error.ends_with(ending), "{error}");
    assert_the_late_terminal_leaves_room_for_one_window(&starting, &name, opened);
}

#[test]
fn a_terminal_the_window_manager_started_without_answering_attaches_to_nothing() {
    assert_an_unanswered_request_leaves_no_window(
        started_without_a_window(),
        "did not answer in time",
        &opened_on_workspace(2),
    );
}

#[test]
fn a_terminal_the_user_manager_started_without_answering_attaches_to_nothing() {
    assert_an_unanswered_request_leaves_no_window(
        started_without_a_window_on(&[("AGENT_BOARD_WINDOW_MANAGER", "plain")]),
        "systemd-run did not answer within 5 seconds",
        &(
            200,
            json!({"window": {
                "outcome": "opened",
                "says": "A window opened on the desktop",
            }}),
        ),
    );
}

#[test]
fn a_window_that_attached_and_was_not_found_is_said_to_have_opened() {
    let (starting, name) = started_without_a_window();
    let desktop = &starting.desktop;
    desktop.next_spawn(Spawning {
        window: WindowOpening::Never,
        ..Spawning::default()
    });

    let asked = ask_slowly_for_a_window(&starting);
    wait_until(
        || listed(&starting, &name).viewers.len() == 1,
        PATIENCE,
        "the window's terminal to be a viewer",
    );
    desktop.fail_umbriel("windows", 1, "error: no list");
    let (status, reply) = asked.answer();
    desktop.stop_failing_umbriel("windows");

    assert_eq!(status, 200, "{reply}");
    let window = reply["window"].as_object().expect("a window");
    let members: Vec<&str> = window.keys().map(String::as_str).collect();
    assert_eq!(members, ["outcome", "says"]);
    assert_eq!(window["outcome"], "opened");
    let says = window["says"].as_str().expect("a sentence");
    assert!(
        says.starts_with("A window opened on the desktop, but the board could not tell where: "),
        "{says}"
    );
    assert!(says.ends_with("no list"), "{says}");
    assert_eq!(starting.board.events(Some(WINDOW_OPENED)).len(), 1);
    assert_still_open(&starting);

    desktop.close_terminal(desktop.spawned()[1].pid);
    assert_eq!(ask_for_a_window(&starting), opened_on_workspace(1));
    assert_eq!(desktop.spawned().len(), 3);
}

#[test]
fn a_session_host_that_does_not_answer_gets_no_window() {
    let (starting, name) = started_without_a_window();
    let host = listed(&starting, &name).session_host_pids[0];
    let host = Pid::from_raw(host.cast_signed()).expect("a process ID above 0");
    kill_process(host, Signal::STOP).expect("the session host is stopped");

    let reply = ask_for_a_window(&starting);

    kill_process(host, Signal::CONT).expect("the session host goes on");
    assert_eq!(
        reply,
        (503, json!({"error": "the session does not answer"}))
    );
    assert_no_window_asked_for(&starting);
    assert_runs_on_without_a_window(&starting, &name);
}

#[test]
fn a_request_for_a_window_with_a_member_or_for_an_unknown_session_is_refused() {
    let (starting, _) = started_without_a_window();

    assert_eq!(
        ask_for_a_window_of(&starting, ASKED_SESSION_ID, &json!({"window": true})),
        (400, json!({"error": "the request takes no body"}))
    );
    let (status, reply) = ask_for_a_window_of(&starting, "never-seen", &json!({}));
    assert_eq!(status, 404, "{reply}");
    assert_no_window_asked_for(&starting);
}

#[test]
fn a_session_the_launcher_did_not_start_gets_no_window() {
    let starting = Starting::new(&[]);
    starting
        .board
        .session(ASKED_SESSION_ID, &json!({"title": "Work"}));
    starting.board.make_live(ASKED_SESSION_ID);

    assert_eq!(
        ask_for_a_window(&starting),
        (
            409,
            json!({
                "error": "this session was not started with the launcher, so no window can be \
                          opened for it"
            })
        )
    );
    assert_no_window_asked_for(&starting);
}

#[test]
fn a_session_that_has_ended_gets_no_window() {
    let (starting, _) = started_without_a_window();
    starting.end_program();
    wait_until(|| !is_live(&starting), PATIENCE, "the session to end");

    assert_eq!(
        ask_for_a_window(&starting),
        (409, json!({"error": "this session has ended"}))
    );
    assert_no_window_asked_for(&starting);
}
