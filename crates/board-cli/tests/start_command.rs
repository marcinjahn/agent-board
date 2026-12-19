//! What a start session asks of the desktop: the terminal command the launcher runs with, what its
//! programs receive, and the requests that place the window. A real board server runs on the
//! stand-in desktop, and the programs of a started session are recording stand-ins.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::path::{Path, PathBuf};

use common::Board;
use pty::{Desktop, FIRST_OUTPUT, PATIENCE, Spawning, WindowOpening, path_arg, wait_until};
use serde_json::{Value, json};
use tempfile::TempDir;

const SECOND_OUTPUT: &str = "DP-3";
const TERMINAL: &str = "alacritty -e ";

/// What a recording stand-in saw when the session host ran it.
#[derive(Debug, PartialEq, Eq)]
struct Recorded {
    /// The directory it ran in.
    directory: String,
    arguments: Vec<String>,
}

/// A board server on a stand-in desktop whose cage work root is `<projects>/work`, and whose
/// started sessions run recording stand-ins.
struct Starting {
    desktop: Desktop,
    board: Board,
    projects: TempDir,
    reports: TempDir,
}

impl Starting {
    fn new(settings: &[(&str, &str)]) -> Self {
        let desktop = Desktop::new();
        let projects = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a projects directory");
        let work = projects.path().join("work");
        fs::create_dir(&work).expect("the work root");
        let work = canonical(&work);
        let mut all = vec![("SESSION_BOARD_CAGE_WORK_ROOTS", path_arg(&work))];
        all.extend_from_slice(settings);
        let board = desktop.serve_board(&all);
        Self {
            desktop,
            board,
            projects,
            reports: TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a report directory"),
        }
    }

    /// A directory under the cage's work root.
    fn directory_in_work_root(&self, name: &str) -> PathBuf {
        self.directory("work", name)
    }

    /// A directory the cage does not reach by itself.
    fn directory_outside_work_roots(&self, name: &str) -> PathBuf {
        self.directory("elsewhere", name)
    }

    fn directory(&self, root: &str, name: &str) -> PathBuf {
        let directory = self.projects.path().join(root).join(name);
        fs::create_dir_all(&directory).expect("the session's directory");
        canonical(&directory)
    }

    /// Replaces the program `program` with a stand-in that records where it ran and what it was
    /// given, and stays running as a session does.
    fn record(&self, program: &str) {
        let record = self.reports.path().join(program);
        self.desktop.sandbox.stand_in(
            program,
            &format!(
                "#!/bin/sh\n\
                 record='{record}'\n\
                 printf '%s\\0' \"$(pwd -P)\" \"$#\" \"$@\" >\"$record.partial\"\n\
                 /bin/mv \"$record.partial\" \"$record\"\n\
                 exec /bin/sleep 600\n",
                record = record.display()
            ),
        );
    }

    /// Posts a start and returns the reply. Whatever the start asked of the window manager, it
    /// never asked for more than switching, spawning and focusing the window that had the focus.
    fn start(&self, request: &Value) -> (u16, Value) {
        let focused_before = self.desktop.focused_window();
        let reply = self
            .board
            .http("POST", "/api/start", Some(request))
            .expect("the board answers");
        assert_only_known_requests(&self.desktop.umbriel_requests(), focused_before.as_deref());
        reply
    }

    /// Starts a session and returns its name; the start must not have warned.
    fn start_cleanly(&self, request: &Value) -> String {
        let (status, reply) = self.start(request);
        assert_eq!(status, 200, "{reply}");
        assert_eq!(
            reply.as_object().map(serde_json::Map::len),
            Some(1),
            "{reply}"
        );
        reply["name"].as_str().expect("a name").to_owned()
    }

    /// What the stand-in `program` recorded, once it has run.
    fn recorded(&self, program: &str) -> Recorded {
        let record = self.reports.path().join(program);
        wait_until(|| record.exists(), PATIENCE, &format!("{program} to run"));
        let bytes = fs::read(&record).expect("the record");
        let mut words: Vec<String> = bytes
            .split(|&byte| byte == 0)
            .map(|word| String::from_utf8_lossy(word).into_owned())
            .collect();
        words.pop();
        let directory = words.remove(0);
        let count: usize = words.remove(0).parse().expect("a count of arguments");
        assert_eq!(words.len(), count, "{words:?}");
        Recorded {
            directory,
            arguments: words,
        }
    }

    /// The only command the terminal ran: the words it was given, `-e` included.
    fn terminal_words(&self) -> Vec<String> {
        let calls = self.desktop.terminal_calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        calls[0].words.clone()
    }

    /// The words the terminal is expected to be given for a start.
    fn launcher_words(
        &self,
        location: &str,
        name: &str,
        directory: &Path,
        program_arguments: &[&str],
    ) -> Vec<String> {
        let launcher = self.board.entry();
        [
            "-e",
            path_arg(&launcher),
            "launch",
            location,
            "--name",
            name,
        ]
        .into_iter()
        .chain(["--cwd", path_arg(directory), "--"])
        .chain(program_arguments.iter().copied())
        .map(str::to_owned)
        .collect()
    }
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).expect("a canonical path")
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

fn switch(index: u32, output: &str) -> Vec<String> {
    words(&[
        "workspace-switch",
        "--index",
        &index.to_string(),
        "--output",
        output,
    ])
}

fn focus(window: &str) -> Vec<String> {
    words(&["window-focus", window])
}

fn assert_only_known_requests(requests: &[Vec<String>], focused_before: Option<&str>) {
    for request in requests {
        match request.first().map(String::as_str) {
            Some("workspace-switch" | "spawn") => {}
            Some("window-focus") => assert_eq!(
                request.get(1..),
                focused_before
                    .map(|window| vec![window.to_owned()])
                    .as_deref(),
                "{requests:?}"
            ),
            _ => panic!("an unexpected request to the window manager: {requests:?}"),
        }
    }
}

/// The requests with the spawn's command line, which must be one argument, replaced by `SPAWN`;
/// the command line is returned.
fn separate_spawn(requests: &[Vec<String>]) -> (Vec<Vec<String>>, String) {
    let mut line = None;
    let others = requests
        .iter()
        .map(|request| {
            if request.first().map(String::as_str) != Some("spawn") {
                return request.clone();
            }
            assert_eq!(request.len(), 2, "{requests:?}");
            assert!(line.replace(request[1].clone()).is_none(), "{requests:?}");
            words(&["spawn"])
        })
        .collect();
    (others, line.expect("a spawn request"))
}

/// Asserts the exact requests of a start, the spawn being one request that carries the whole
/// command line of the terminal.
fn assert_requests(desktop: &Desktop, terminal_words: &[String], expected: &[Vec<String>]) {
    let (requests, line) = separate_spawn(&desktop.umbriel_requests());
    assert_eq!(requests, expected, "{line}");
    assert!(line.starts_with(TERMINAL), "{line}");
    for word in terminal_words.iter().skip(1) {
        assert!(line.contains(word.as_str()), "{word} is not in {line}");
    }
}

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
    let starting = Starting::new(&[("SESSION_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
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
fn a_session_output_that_is_not_connected_gives_way_to_the_focused_output() {
    let starting = Starting::new(&[("SESSION_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
    starting.record("claude");
    let desktop = &starting.desktop;
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let directory = starting.directory_outside_work_roots("harbor-app");

    starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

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
fn a_session_output_that_is_disabled_gives_way_to_the_focused_output() {
    let starting = Starting::new(&[("SESSION_BOARD_SESSION_OUTPUT", SECOND_OUTPUT)]);
    starting.record("claude");
    let desktop = &starting.desktop;
    desktop.add_output(SECOND_OUTPUT);
    desktop.add_window(SECOND_OUTPUT);
    desktop.set_output_enabled(SECOND_OUTPUT, false);
    let earlier_window = desktop.add_window(FIRST_OUTPUT);
    let directory = starting.directory_outside_work_roots("harbor-app");

    starting.start_cleanly(&json!({"directory": path_arg(&directory), "location": "host"}));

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
    let starting = Starting::new(&[("SESSION_BOARD_WINDOW_MANAGER", "plain")]);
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
            ["--user", "--collect", "--quiet", "--"].as_slice(),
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
