//! What a start session asks of the desktop: the terminal command the launcher runs with, what its
//! programs receive, and the requests that place the window. A real board server runs on the
//! stand-in desktop, and the programs of a started session are recording stand-ins.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use crate::pty::{
    FIRST_OUTPUT, PATIENCE, Recorded, SECOND_OUTPUT, Spawning, Starting, TERMINAL, WindowOpening,
    assert_requests, canonical, focus, path_arg, switch, wait_until, words,
};
use serde_json::json;

#[test]
fn a_host_session_starts_the_launcher_without_a_permission_flag() {
    let starting = Starting::new(&[]);
    starting.record("claude");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let name =
        starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

    assert_eq!(name, "harbor-app");
    assert_eq!(
        starting.terminal_words(),
        starting.launcher_words("--host", &name, &directory, &[])
    );
    assert_eq!(
        starting.recorded("claude"),
        Recorded {
            directory: path_arg(&directory).to_owned(),
            arguments: Vec::new(),
        }
    );
    assert!(!starting.desktop.sandbox.a_default_stand_in_ran());
}

#[test]
fn a_host_session_gets_its_first_prompt_behind_a_separator() {
    let starting = Starting::new(&[]);
    starting.record("claude");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let name = starting.start_cleanly(&json!({
        "directory": path_arg(&directory),
        "location": "host",
        "prompt": "--fix the build",
    }));

    assert_eq!(
        starting.terminal_words(),
        starting.launcher_words("--host", &name, &directory, &["--", "--fix the build"])
    );
    assert_eq!(
        starting.recorded("claude").arguments,
        words(&["--", "--fix the build"])
    );
    assert!(!starting.desktop.sandbox.a_default_stand_in_ran());
}

#[test]
fn a_cage_session_runs_in_auto_mode_unless_another_is_chosen() {
    let starting = Starting::new(&[]);
    starting.record("claude-cage");
    let first = starting.directory_in_work_root("auto-app");
    let second = starting.directory_in_work_root("plan-app");

    let by_default =
        starting.start_cleanly(&json!({"directory": path_arg(&first), "location": "cage"}));
    let chosen = starting.start_cleanly(&json!({
        "directory": path_arg(&second),
        "location": "cage",
        "mode": "plan",
    }));

    let calls = starting.desktop.terminal_calls();
    assert_eq!(
        calls
            .iter()
            .map(|call| call.words.clone())
            .collect::<Vec<_>>(),
        [
            starting.launcher_words("--cage", &by_default, &first, &["--mode", "auto"]),
            starting.launcher_words("--cage", &chosen, &second, &["--mode", "plan"]),
        ]
    );
    wait_until(
        || starting.desktop.spawned().len() == 2,
        PATIENCE,
        "both sessions to be spawned",
    );
    assert!(!starting.desktop.sandbox.a_default_stand_in_ran());
}

#[test]
fn a_cage_is_told_to_mount_only_a_directory_it_does_not_reach() {
    let starting = Starting::new(&[]);
    starting.record("claude-cage");
    let outside = starting.directory_outside_work_roots("outside-app");
    let inside = starting.directory_in_work_root("inside-app");
    let home = canonical(starting.board.home());

    let mounted =
        starting.start_cleanly(&json!({"directory": path_arg(&outside), "location": "cage"}));
    let work_root =
        starting.start_cleanly(&json!({"directory": path_arg(&inside), "location": "cage"}));
    let at_home =
        starting.start_cleanly(&json!({"directory": path_arg(&home), "location": "cage"}));

    let mut expected = [
        starting.launcher_words(
            "--cage",
            &mounted,
            &outside,
            &["--mode", "auto", "--mount-cwd"],
        ),
        starting.launcher_words("--cage", &work_root, &inside, &["--mode", "auto"]),
        starting.launcher_words("--cage", &at_home, &home, &["--mode", "auto"]),
    ];
    let mut calls: Vec<Vec<String>> = starting
        .desktop
        .terminal_calls()
        .into_iter()
        .map(|call| call.words)
        .collect();
    expected.sort();
    calls.sort();
    assert_eq!(calls, expected);
}

#[test]
fn a_cage_session_gets_its_first_prompt_behind_the_mode() {
    let starting = Starting::new(&[]);
    starting.record("claude-cage");
    let directory = starting.directory_outside_work_roots("harbor-app");

    let name = starting.start_cleanly(&json!({
        "directory": path_arg(&directory),
        "location": "cage",
        "mode": "accept-edits",
        "prompt": "-v fix the build",
    }));

    let arguments = [
        "--mode",
        "accept-edits",
        "--mount-cwd",
        "--",
        "--",
        "-v fix the build",
    ];
    assert_eq!(
        starting.terminal_words(),
        starting.launcher_words("--cage", &name, &directory, &arguments)
    );
    assert_eq!(
        starting.recorded("claude-cage").arguments,
        words(&arguments)
    );
    assert!(!starting.desktop.sandbox.a_default_stand_in_ran());
}

/// A directory and a prompt that the shell would take apart if anything quoted them badly.
fn assert_awkward_words_arrive_intact(location: &str, program: &str, rest: &[&str]) {
    let starting = Starting::new(&[]);
    starting.record(program);
    let directory = starting.directory_outside_work_roots(r#"it's a "dir" $(x)"#);
    let marker = starting.reports.path().join("marker");
    let prompt = format!("$(touch {}) `echo y` 'q' -v", marker.display());

    let name = starting.start_cleanly(&json!({
        "directory": path_arg(&directory),
        "location": location,
        "prompt": prompt,
    }));

    let flag = format!("--{location}");
    let mut arguments: Vec<&str> = rest.to_vec();
    arguments.extend(["--", &prompt]);
    assert_eq!(
        starting.terminal_words(),
        starting.launcher_words(&flag, &name, &directory, &arguments)
    );
    let recorded = starting.recorded(program);
    assert_eq!(recorded.directory, path_arg(&directory));
    assert_eq!(recorded.arguments, arguments);
    assert!(!marker.exists());
    assert!(!starting.desktop.sandbox.a_default_stand_in_ran());
}

#[test]
fn awkward_characters_reach_a_host_session_intact() {
    assert_awkward_words_arrive_intact("host", "claude", &[]);
}

#[test]
fn awkward_characters_reach_a_cage_session_intact() {
    assert_awkward_words_arrive_intact(
        "cage",
        "claude-cage",
        &["--mode", "auto", "--mount-cwd", "--"],
    );
}

#[test]
fn the_window_opens_on_a_new_workspace_of_the_session_output_and_the_desktop_returns() {
    let starting = Starting::new(&[("AGENT_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
    starting.record("claude");
    let desktop = &starting.desktop;
    desktop.add_output(SECOND_OUTPUT);
    let hidden_window = desktop.add_window(SECOND_OUTPUT);
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let new_workspace = desktop.workspace_id(SECOND_OUTPUT, 2);
    let first_shown = desktop.workspace_id(SECOND_OUTPUT, 1);
    let windows_before = desktop.windows();
    let directory = starting.directory_outside_work_roots("harbor-app");

    starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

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
    let windows = desktop.windows();
    assert_eq!(windows[..windows_before.len()], windows_before);
    assert_eq!(windows.len(), windows_before.len() + 1);
    let session_window = &windows[windows_before.len()];
    assert_eq!(session_window.pid, spawned[0].pid);
    assert_eq!(session_window.workspace, new_workspace);
    assert_eq!(session_window.output, SECOND_OUTPUT);
    let outputs = desktop.outputs();
    let shown = |name: &str| {
        outputs
            .iter()
            .find(|output| output.name == name)
            .map(|output| (output.focused, output.active_workspace.clone()))
    };
    assert_eq!(shown(SECOND_OUTPUT), Some((false, first_shown)));
    assert_eq!(
        shown(FIRST_OUTPUT),
        Some((true, desktop.workspace_id(FIRST_OUTPUT, 1)))
    );
    assert_eq!(desktop.focused_window(), Some(earlier_window));
    assert_ne!(hidden_window, session_window.id);
}

#[test]
fn a_session_output_named_by_its_identity_in_another_case_gets_the_window_without_a_warning() {
    let identity = "TEST VENDOR MONITOR 0002";
    let starting = Starting::new(&[("AGENT_BOARD_SESSION_OUTPUT", identity)]);
    starting.record("claude");
    let desktop = &starting.desktop;
    desktop.add_output(SECOND_OUTPUT);
    assert_eq!(
        desktop.output_identity(SECOND_OUTPUT).as_deref(),
        Some("Test Vendor Monitor 0002")
    );
    desktop.add_window(SECOND_OUTPUT);
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let new_workspace = desktop.workspace_id(SECOND_OUTPUT, 2);
    let directory = starting.directory_outside_work_roots("harbor-app");

    starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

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

#[test]
fn a_session_output_that_is_not_connected_gives_way_to_the_focused_output_with_a_warning() {
    let starting = Starting::new(&[("AGENT_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
    starting.record("claude");
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let directory = starting.directory_outside_work_roots("harbor-app");

    let warning = start_with_warning(
        &starting,
        &json!({"directory": path_arg(&directory), "location": "host"}),
    );

    assert_eq!(
        warning,
        "the session output DP-3 is not connected, so the window opened on DP-1 \
         (Test Vendor Monitor 0001)"
    );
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
}

#[test]
fn a_session_output_that_is_disabled_gives_way_to_the_focused_output_with_a_warning() {
    let starting = Starting::new(&[("AGENT_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
    starting.record("claude");
    let desktop = &starting.desktop;
    desktop.set_output_identity(FIRST_OUTPUT, None);
    desktop.add_output(SECOND_OUTPUT);
    desktop.add_window(SECOND_OUTPUT);
    desktop.set_output_enabled(SECOND_OUTPUT, false);
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let directory = starting.directory_outside_work_roots("harbor-app");

    let warning = start_with_warning(
        &starting,
        &json!({"directory": path_arg(&directory), "location": "host"}),
    );

    assert_eq!(
        warning,
        "the session output DP-3 is not connected, so the window opened on DP-1"
    );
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
}

/// Starts a session that comes up with a warning, and returns the warning.
fn start_with_warning(starting: &Starting, request: &serde_json::Value) -> String {
    let (status, reply) = starting.start(request);
    assert_eq!(status, 200, "{reply}");
    assert!(reply["name"].is_string(), "{reply}");
    assert_eq!(
        reply.as_object().map(serde_json::Map::len),
        Some(2),
        "{reply}"
    );
    reply["warning"].as_str().expect("a warning").to_owned()
}

#[test]
fn without_a_session_output_the_window_opens_on_the_output_that_has_the_focus() {
    let starting = Starting::new(&[]);
    starting.record("claude");
    let desktop = &starting.desktop;
    desktop.add_window(FIRST_OUTPUT);
    desktop.add_output(SECOND_OUTPUT);
    desktop.focus_output(SECOND_OUTPUT);
    let earlier_window = desktop.add_window(SECOND_OUTPUT);
    let directory = starting.directory_outside_work_roots("harbor-app");

    starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

    assert_requests(
        desktop,
        &starting.terminal_words(),
        &[
            switch(2, SECOND_OUTPUT),
            words(&["spawn"]),
            switch(1, SECOND_OUTPUT),
            focus(&earlier_window),
        ],
    );
    let spawned = desktop.wait_for_spawns(1);
    let new_workspace = desktop.workspace_id(SECOND_OUTPUT, 2);
    assert!(
        desktop
            .windows()
            .iter()
            .any(|window| window.pid == spawned[0].pid && window.workspace == new_workspace)
    );
}

#[test]
fn a_target_workspace_that_is_shown_and_focused_is_not_switched_to() {
    let starting = Starting::new(&[]);
    starting.record("claude");
    let desktop = &starting.desktop;
    desktop.add_window(FIRST_OUTPUT);
    desktop.show_workspace(FIRST_OUTPUT, 2);
    let directory = starting.directory_outside_work_roots("harbor-app");

    starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

    assert_requests(desktop, &starting.terminal_words(), &[words(&["spawn"])]);
}

#[test]
fn a_window_that_existed_before_is_never_taken_for_the_sessions_even_with_its_pid() {
    let starting = Starting::new(&[]);
    starting.record("claude");
    let desktop = &starting.desktop;
    let shown = desktop.workspace_id(FIRST_OUTPUT, 1);
    // The test process is an ancestor of every process the desktop spawns.
    let older_window = desktop.add_window_on(&shown, std::process::id());
    let new_workspace = desktop.workspace_id(FIRST_OUTPUT, 2);
    let directory = starting.directory_outside_work_roots("harbor-app");

    starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

    assert_requests(
        desktop,
        &starting.terminal_words(),
        &[
            switch(2, FIRST_OUTPUT),
            words(&["spawn"]),
            switch(1, FIRST_OUTPUT),
            focus(&older_window),
        ],
    );
    let spawned = desktop.wait_for_spawns(1);
    let windows = desktop.windows();
    assert_eq!(windows.len(), 2, "{windows:?}");
    assert_eq!(windows[0].id, older_window);
    assert_eq!(windows[0].workspace, shown);
    assert_eq!(windows[1].pid, spawned[0].pid);
    assert_eq!(windows[1].workspace, new_workspace);
}

#[test]
fn the_plain_integration_hands_the_command_to_systemd_run_and_never_calls_the_window_manager() {
    let starting = Starting::new(&[("AGENT_BOARD_WINDOW_MANAGER", "plain")]);
    starting.record("claude");
    let desktop = &starting.desktop;
    desktop.add_window(FIRST_OUTPUT);
    desktop.next_spawn(Spawning {
        window: WindowOpening::Never,
        ..Spawning::default()
    });
    let directory = starting.directory_outside_work_roots("harbor-app");

    let name =
        starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

    let calls = desktop.systemd_run_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let call: Vec<&str> = calls[0].iter().map(String::as_str).collect();
    let [options @ .., shell, flag, line] = call.as_slice() else {
        panic!("{call:?}");
    };
    assert_eq!(
        (options, shell, flag),
        (
            [
                "--user",
                "--collect",
                "--quiet",
                "--expand-environment=no",
                "--description=Agent board: session terminal",
                "--"
            ]
            .as_slice(),
            &"/bin/sh",
            &"-c"
        )
    );
    assert!(line.starts_with(TERMINAL), "{line}");
    assert_eq!(
        starting.terminal_words(),
        starting.launcher_words("--host", &name, &directory, &[])
    );
    assert_eq!(desktop.umbriel_calls(), []);
    assert_eq!(starting.recorded("claude").directory, path_arg(&directory));
    assert_eq!(desktop.windows().len(), 1);
    assert!(!desktop.sandbox.a_default_stand_in_ran());
}
