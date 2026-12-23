//! The hook set and the capability names `launch` gives the program, seen from the program: the
//! arguments and the environment it is started with, and what a shell makes of the hook commands.
//! And whether the session host announces that the session takes deliveries.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::ffi::OsStr;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use board_session_host::Size;
use board_session_host::protocol::Role;
use serde_json::{Value, json};
use tempfile::TempDir;

use pty::{Peer, Running, Sandbox, Terminal, path_arg, report_dir};

const SIZE: Size = Size { cols: 97, rows: 31 };
const CAPABILITIES: &str = "CLAUDE_SESSION_BOARD_CAPABILITIES";
/// How the line that says why there is no hook set starts.
const NO_HOOK_SET: &str = "launch: no hook set for this session: ";
/// How the line that says why the further commands are left out starts.
const NO_PR_COMMANDS: &str = "launch: no further pull request commands for this session: ";
/// What the recording program prints first.
const STARTED: &str = "READY";
/// The events the whole hook set has entries for.
const EVENTS: [&str; 15] = [
    "Interrupt",
    "Notification",
    "PermissionRequest",
    "PostToolBatch",
    "PostToolUse",
    "PostToolUseFailure",
    "PreToolUse",
    "SessionEnd",
    "SessionStart",
    "Stop",
    "StopFailure",
    "SubagentStop",
    "TaskCompleted",
    "TaskCreated",
    "UserPromptSubmit",
];

/// The events the hook set has entries for when the setting leaves the calls out.
fn events_without_calls() -> Vec<&'static str> {
    EVENTS
        .into_iter()
        .filter(|event| *event != "PostToolBatch")
        .collect()
}

/// What the program of a launch was started with.
struct Started {
    args: Vec<String>,
    environment: Vec<String>,
    /// What the terminal showed until the program's first output.
    shown_before: String,
    /// The names of the sessions that ran.
    sessions: Vec<String>,
    /// What the session host of the one session announced.
    takes_deliveries: bool,
}

impl Started {
    fn capabilities(&self) -> Option<&str> {
        self.environment
            .iter()
            .find_map(|entry| entry.strip_prefix(CAPABILITIES)?.strip_prefix('='))
    }

    /// The settings in the only `--settings`, which has to be the argument at `index`.
    fn settings_at(&self, index: usize) -> Value {
        let places: Vec<usize> = (0..self.args.len())
            .filter(|&place| self.args[place].starts_with("--settings"))
            .collect();
        assert_eq!(places, [index], "{:?}", self.args);
        serde_json::from_str(&self.args[index + 1]).expect("the settings are JSON")
    }

    /// The arguments without the `--settings` at `index` and its value.
    fn args_without_settings_at(&self, index: usize) -> Vec<&str> {
        let mut args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        args.drain(index..index + 2);
        args
    }

    fn assert_untouched(&self, args: &[&str]) {
        assert_eq!(self.args, args);
        assert_eq!(self.capabilities(), None);
        assert!(!self.takes_deliveries);
    }

    /// The reason in the one line shown before the program started, which says there is no hook
    /// set.
    fn reason(&self) -> &str {
        self.reason_after(NO_HOOK_SET)
    }

    /// The reason in the one line shown before the program started, which starts with `start`.
    fn reason_after(&self, start: &str) -> &str {
        self.shown_before
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix("\r\n"))
            .filter(|reason| !reason.contains('\n'))
            .unwrap_or_else(|| panic!("not the one line: {:?}", self.shown_before))
    }
}

fn nul_separated(path: &Path) -> Vec<String> {
    let content = fs::read_to_string(path).expect("a report");
    content.split_terminator('\0').map(str::to_owned).collect()
}

/// Runs `launch` with `words` until its program, whichever it is, has recorded what it was started
/// with. `adjust` changes the launcher's surroundings.
fn launch(sandbox: &Sandbox, words: &[&str], adjust: impl FnOnce(&mut Command)) -> Started {
    let reports = report_dir();
    let recorder = format!(
        "#!/bin/sh\n\
         : >'{reports}/args'\n\
         [ $# -eq 0 ] || printf '%s\\000' \"$@\" >'{reports}/args'\n\
         cat /proc/$$/environ >'{reports}/environ'\n\
         printf {STARTED}\n\
         head -c 1 >/dev/null\n",
        reports = path_arg(reports.path()),
    );
    sandbox.stand_in("claude", &recorder);
    sandbox.stand_in("claude-cage", &recorder);
    let terminal = Terminal::new(SIZE);
    let mut command = sandbox.session_command(&terminal, [&["launch"], words].concat());
    adjust(&mut command);
    let mut launcher = Running::spawn(command);

    let output = terminal.wait_for(STARTED.as_bytes());
    let sessions = session_names(sandbox);
    let [name] = &sessions[..] else {
        panic!("one session: {sessions:?}");
    };
    let takes_deliveries = Peer::connect(sandbox, name, Role::Listing)
        .info()
        .takes_deliveries;
    terminal.write(b"\r");
    assert_eq!(launcher.wait().code(), Some(0));

    let output = String::from_utf8(output).expect("the output is text");
    let (shown_before, _) = output.split_once(STARTED).expect("the program's output");
    Started {
        args: nul_separated(&reports.path().join("args")),
        environment: nul_separated(&reports.path().join("environ")),
        shown_before: shown_before.to_owned(),
        sessions,
        takes_deliveries,
    }
}

fn unchanged(_: &mut Command) {}

fn session_names(sandbox: &Sandbox) -> Vec<String> {
    fs::read_dir(sandbox.socket_dir())
        .expect("the control sockets")
        .filter_map(|entry| {
            let name = entry.expect("an entry").file_name();
            name.to_str()?.strip_suffix(".sock").map(str::to_owned)
        })
        .collect()
}

fn with_hook_set(value: &str) -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.choose_hook_set(value);
    sandbox
}

fn events(settings: &Value) -> Vec<&str> {
    let hooks = settings["hooks"].as_object().expect("the hooks");
    let mut events: Vec<&str> = hooks.keys().map(String::as_str).collect();
    events.sort_unstable();
    events
}

fn matchers<'a>(settings: &'a Value, event: &str) -> Vec<&'a str> {
    settings["hooks"][event]
        .as_array()
        .expect("the entries of the event")
        .iter()
        .map(|group| group["matcher"].as_str().unwrap_or_default())
        .collect()
}

/// The command every entry of the hook set runs but the one of the start note.
fn hook_command(settings: &Value) -> &str {
    the_command(settings, |hook| hook["async"] == true)
}

/// The command of the entry Claude Code waits for.
fn start_note_command(settings: &Value) -> &str {
    the_command(settings, |hook| hook["async"] != true)
}

/// The one command of all the hooks that `wanted` picks.
fn the_command(settings: &Value, wanted: impl Fn(&Value) -> bool) -> &str {
    let mut commands: Vec<&str> = settings["hooks"]
        .as_object()
        .expect("the hooks")
        .values()
        .flat_map(|groups| groups.as_array().expect("the entries of an event"))
        .flat_map(|group| group["hooks"].as_array().expect("the hooks of an entry"))
        .filter(|hook| wanted(hook))
        .map(|hook| hook["command"].as_str().expect("a command"))
        .collect();
    commands.dedup();
    let [command] = commands[..] else {
        panic!("one command for all entries: {commands:?}");
    };
    command
}

#[test]
fn a_host_session_started_with_a_prompt_gets_the_hook_set_before_everything_else() {
    let sandbox = with_hook_set("whole");

    let started = launch(
        &sandbox,
        &["--host", "--name", "api", "--", "--", "--settings are odd"],
        unchanged,
    );

    let prompt_at = started.args.len() - 1;
    assert_eq!(started.args[prompt_at], "--settings are odd");
    assert_eq!(started.args[0], "--settings");
    assert_eq!(started.args[2..prompt_at], ["--"]);
    let settings: Value = serde_json::from_str(&started.args[1]).expect("the settings are JSON");
    assert_eq!(events(&settings), EVENTS);
    assert!(hook_command(&settings).contains("event 'api' "));
    assert_eq!(started.capabilities(), Some("events,typing,start-note"));
    assert_eq!(started.shown_before, "");
}

#[test]
fn a_cage_session_started_with_a_prompt_gets_the_hook_set_behind_the_options_of_the_cage() {
    for own in [&["--mode", "plan"][..], &["--mode", "auto", "--mount-cwd"]] {
        let sandbox = with_hook_set("whole");
        let words = [
            &["--cage", "--name", "api", "--"],
            own,
            &["--", "--", "hello"],
        ]
        .concat();

        let started = launch(&sandbox, &words, unchanged);

        let settings_at = own.len() + 1;
        let settings = started.settings_at(settings_at);
        assert_eq!(events(&settings), EVENTS);
        assert!(hook_command(&settings).contains("event 'api' "));
        assert_eq!(
            started.args_without_settings_at(settings_at),
            [own, &["--", "--", "hello"]].concat()
        );
        assert_eq!(started.capabilities(), Some("events,typing,start-note"));
        assert_eq!(started.shown_before, "");
    }
}

#[test]
fn a_cage_without_a_separator_gets_one_before_the_hook_set() {
    let sandbox = with_hook_set("whole");

    let started = launch(&sandbox, &["--cage", "--", "--mode", "plan"], unchanged);

    assert_eq!(events(&started.settings_at(3)), EVENTS);
    assert_eq!(
        started.args_without_settings_at(3),
        ["--mode", "plan", "--"]
    );
}

#[test]
fn the_setting_chooses_the_entries_and_the_capability_names() {
    const WAITING: &str = "AskUserQuestion|ExitPlanMode";
    let every_call: &[&str] = &["Bash|Agent", WAITING];

    for (env_file, named, before_calls) in [
        (
            "SESSION_BOARD_HOOK_SET=whole\n",
            EVENTS.to_vec(),
            every_call,
        ),
        ("SESSION_BOARD_HOOK_SET=\n", EVENTS.to_vec(), every_call),
        ("SESSION_BOARD_PORT=1\n", EVENTS.to_vec(), every_call),
        (
            "SESSION_BOARD_HOOK_SET=without-calls\n",
            events_without_calls(),
            &[WAITING],
        ),
    ] {
        for (location, settings_at) in [("--host", 0), ("--cage", 1)] {
            let sandbox = Sandbox::new();
            sandbox.write_env_file(env_file);

            let started = launch(&sandbox, &[location], unchanged);

            let settings = started.settings_at(settings_at);
            assert_eq!(events(&settings), named, "{env_file:?} {location}");
            assert_eq!(
                matchers(&settings, "PreToolUse"),
                before_calls,
                "{env_file:?} {location}"
            );
            assert_eq!(started.capabilities(), Some("events,typing,start-note"));
            assert!(started.takes_deliveries, "{env_file:?} {location}");
            assert_eq!(started.shown_before, "");
        }
    }
}

/// The conditions of the `Bash` entries of `event`, each with the end of its command from the
/// session's name on.
fn bash_entries<'a>(settings: &'a Value, event: &str) -> Vec<(&'a str, &'a str)> {
    settings["hooks"][event]
        .as_array()
        .expect("the entries of the event")
        .iter()
        .filter(|group| group["matcher"] == "Bash")
        .map(|group| {
            let hook = &group["hooks"][0];
            let command = hook["command"].as_str().expect("a command");
            let (_, from_name) = command.split_once(" event ").expect("the subcommand");
            (hook["if"].as_str().expect("a condition"), from_name)
        })
        .collect()
}

#[test]
fn further_commands_get_their_entries_and_the_session_the_capability() {
    const GH: (&str, &str) = ("Bash(gh pr create *)", "'api' >/dev/null 2>&1 || true");
    const PLAIN: (&str, &str) = (
        "Bash(create-pr *)",
        "'api' 'create-pr' >/dev/null 2>&1 || true",
    );
    const PATHED: (&str, &str) = (
        "Bash(*/open pr *)",
        "'api' 'open pr' >/dev/null 2>&1 || true",
    );

    for (hook_set, named) in [
        ("whole", EVENTS.to_vec()),
        ("without-calls", events_without_calls()),
    ] {
        for (location, settings_at) in [("--host", 0), ("--cage", 1)] {
            let sandbox = Sandbox::new();
            sandbox.write_env_file(&format!(
                "SESSION_BOARD_HOOK_SET={hook_set}\n\
                 SESSION_BOARD_PR_COMMANDS=Bash(create-pr *), Bash(*/open pr *),Bash(create-pr *)\n"
            ));

            let started = launch(&sandbox, &[location, "--name", "api"], unchanged);

            let settings = started.settings_at(settings_at);
            assert_eq!(events(&settings), named, "{hook_set} {location}");
            for event in ["PostToolUse", "PostToolUseFailure"] {
                assert_eq!(
                    bash_entries(&settings, event),
                    [GH, PLAIN, PATHED],
                    "{hook_set} {location} {event}"
                );
            }
            assert_eq!(
                started.capabilities(),
                Some("events,pr-commands,typing,start-note")
            );
            assert_eq!(started.shown_before, "");
        }
    }
}

#[test]
fn further_commands_of_another_form_are_left_out_behind_one_line() {
    for (location, settings_at) in [("--host", 0), ("--cage", 1)] {
        let sandbox = Sandbox::new();
        sandbox.write_env_file("SESSION_BOARD_PR_COMMANDS=Bash(create-pr *),hidden\n");

        let started = launch(&sandbox, &[location, "--name", "api"], unchanged);

        let settings = started.settings_at(settings_at);
        assert_eq!(events(&settings), EVENTS, "{location}");
        assert!(hook_command(&settings).contains("event 'api' "));
        assert_eq!(bash_entries(&settings, "PostToolUse").len(), 1);
        assert_eq!(started.capabilities(), Some("events,typing,start-note"));
        let reason = started.reason_after(NO_PR_COMMANDS);
        assert!(reason.starts_with("SESSION_BOARD_PR_COMMANDS "), "{reason}");
        assert!(reason.contains("Bash(<command> *)"), "{reason}");
        assert!(!reason.contains("hidden"), "{reason}");
    }
}

#[test]
fn further_commands_do_nothing_without_a_hook_set() {
    for value in ["Bash(create-pr *)", "hidden"] {
        let sandbox = Sandbox::new();
        sandbox.write_env_file(&format!(
            "SESSION_BOARD_HOOK_SET=none\nSESSION_BOARD_PR_COMMANDS={value}\n"
        ));

        let started = launch(&sandbox, &["--host", "--", "hello"], unchanged);

        started.assert_untouched(&["hello"]);
        assert_eq!(started.shown_before, "", "{value}");
    }
}

#[test]
fn without_an_environment_file_the_hook_set_is_whole() {
    let sandbox = Sandbox::new();
    fs::remove_file(sandbox.env_file()).expect("the environment file is removed");

    let started = launch(&sandbox, &["--host"], unchanged);

    assert_eq!(events(&started.settings_at(0)), EVENTS);
    assert_eq!(started.capabilities(), Some("events,typing,start-note"));
}

#[test]
fn a_launcher_without_a_home_gives_a_host_session_the_whole_hook_set() {
    let sandbox = Sandbox::new();

    let started = launch(&sandbox, &["--host"], |command| {
        command.env_remove("HOME");
    });

    assert_eq!(events(&started.settings_at(0)), EVENTS);
    assert_eq!(started.shown_before, "");
}

#[test]
fn the_value_none_passes_the_arguments_through_in_silence() {
    let args = ["--settings", "{\"broken", "--settings=x", "", "--", "a b"];

    for location in ["--host", "--cage"] {
        let sandbox = with_hook_set("none");

        let started = launch(
            &sandbox,
            &[&[location, "--"], &args[..]].concat(),
            unchanged,
        );

        started.assert_untouched(&args);
        assert_eq!(started.shown_before, "");
    }
}

#[test]
fn the_setting_is_not_read_from_the_launchers_environment() {
    let sandbox = with_hook_set("none");

    let started = launch(&sandbox, &["--host", "--", "hello"], |command| {
        command.env("SESSION_BOARD_HOOK_SET", "whole");
    });

    started.assert_untouched(&["hello"]);
}

#[test]
fn a_name_the_launcher_chose_is_the_one_the_hooks_report() {
    let sandbox = with_hook_set("whole");
    let parent = report_dir();
    let project = parent.path().join("harbor");
    fs::create_dir(&project).expect("a project directory");

    let started = launch(&sandbox, &["--host"], |command| {
        command.current_dir(&project);
    });

    let [name] = &started.sessions[..] else {
        panic!("one session: {:?}", started.sessions);
    };
    assert!(name.contains("harbor"), "{name}");
    let settings = started.settings_at(0);
    assert!(hook_command(&settings).contains(&format!("event '{name}' ")));
}

#[test]
fn the_users_settings_file_is_found_from_the_directory_of_the_session() {
    let sandbox = with_hook_set("whole");
    let project = report_dir();
    let own_entry = json!({"hooks": [{"type": "command", "command": "true"}]});
    fs::write(
        project.path().join("mine.json"),
        json!({"model": "opus", "hooks": {"Stop": [own_entry]}}).to_string(),
    )
    .expect("the user's settings");
    let cwd = path_arg(project.path());

    for (location, own, settings_at) in [("--host", &[][..], 0), ("--cage", &["--"][..], 1)] {
        let words = [
            &[location, "--cwd", cwd, "--"],
            own,
            &["--continue", "--settings", "mine.json", "--", "hello"],
        ]
        .concat();

        let started = launch(&sandbox, &words, unchanged);

        let settings = started.settings_at(settings_at);
        assert_eq!(settings["model"], "opus");
        let stop = settings["hooks"]["Stop"].as_array().expect("the entries");
        assert_eq!(stop.len(), 2, "{stop:?}");
        assert_eq!(stop[0], own_entry);
        assert_eq!(
            started.args_without_settings_at(settings_at),
            [own, &["--continue", "--", "hello"]].concat()
        );
        assert_eq!(started.capabilities(), Some("events,typing,start-note"));
    }
}

#[test]
fn settings_that_cannot_take_the_hook_set_reach_the_program_as_they_are_behind_one_line() {
    for (location, own) in [("--host", &[][..]), ("--cage", &["--mode", "plan", "--"])] {
        for value in [
            "{\"hidden\": ",
            "missing-hidden.json",
            "{\"hooks\": \"hidden\"}",
        ] {
            let sandbox = with_hook_set("whole");
            let args = [own, &["--settings", value, "-c", "--", "hello"]].concat();

            let started = launch(
                &sandbox,
                &[&[location, "--"], &args[..]].concat(),
                unchanged,
            );

            started.assert_untouched(&args);
            assert!(started.reason().contains("--settings"), "{value}");
            assert!(!started.reason().contains("hidden"), "{value}");
        }
    }
}

#[test]
fn a_setting_that_cannot_be_used_leaves_the_program_as_it_is_behind_one_line() {
    let unknown = with_hook_set("everything");
    let unreadable = Sandbox::new();
    fs::remove_file(unreadable.env_file()).expect("the environment file is removed");
    fs::create_dir(unreadable.env_file()).expect("a directory in its place");

    for (sandbox, reason) in [
        (unknown, "SESSION_BOARD_HOOK_SET is not one of"),
        (unreadable, "cannot read "),
    ] {
        for location in ["--host", "--cage"] {
            let started = launch(&sandbox, &[location, "--", "--", "hello"], unchanged);

            started.assert_untouched(&["--", "hello"]);
            assert!(started.reason().starts_with(reason), "{}", started.reason());
        }
    }
}

#[test]
fn capability_names_in_the_launchers_environment_do_not_reach_the_program() {
    for (hook_set, args, capabilities) in [
        ("none", &["hello"][..], None),
        ("unknown", &["hello"], None),
        ("whole", &["--settings", "{"], None),
        ("whole", &["hello"], Some("events,typing,start-note")),
    ] {
        for location in ["--host", "--cage"] {
            let sandbox = with_hook_set(hook_set);
            let separator: &[&str] = if location == "--cage" { &["--"] } else { &[] };
            let words = [&[location, "--"], separator, args].concat();

            let started = launch(&sandbox, &words, |command| {
                command.env(CAPABILITIES, "stale");
            });

            assert_eq!(
                started.capabilities(),
                capabilities,
                "{hook_set} {location}"
            );
        }
    }
}

/// A checkout of the board that sessions are launched from, with the repository's shim, which the
/// hook commands call.
struct BoardCheckout {
    dir: TempDir,
}

impl BoardCheckout {
    fn new() -> Self {
        let checkout = Self { dir: report_dir() };
        let shim = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/session-board");
        fs::create_dir(checkout.dir.path().join("bin")).expect("the bin directory");
        fs::create_dir(checkout.dir.path().join(".bin")).expect("the .bin directory");
        fs::copy(shim, checkout.dir.path().join("bin/session-board")).expect("a copy of the shim");
        // Not a symbolic link: the binary looks for its checkout where the link leads.
        fs::hard_link(env!("CARGO_BIN_EXE_session-board"), checkout.binary())
            .expect("a link to the binary");
        checkout
    }

    fn binary(&self) -> PathBuf {
        self.dir.path().join(".bin/session-board")
    }

    fn remove_binary(&self) {
        fs::remove_file(self.binary()).expect("the binary is removed");
    }

    /// Puts a binary in place that refuses its subcommand, as one from before `event` does. It
    /// appends its arguments and the board's variables it was given to `called`.
    fn add_binary_that_refuses(&self, called: &Path) {
        let refusing = format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$*\" \"$SESSION_BOARD_PORT\" \"$SESSION_BOARD_STATE\" \
             \"$SESSION_BOARD_RUNTIME_DIR\" >>'{}'\n\
             printf 'to stdout\\n'\n\
             printf 'unrecognized subcommand\\n' >&2\n\
             exit 2\n",
            path_arg(called)
        );
        fs::write(self.binary(), refusing).expect("a binary that refuses");
        fs::set_permissions(self.binary(), Permissions::from_mode(0o755))
            .expect("the binary is runnable");
    }
}

/// Runs `command` as Claude Code runs a hook, with nothing of the board in its environment.
fn run_hook(command: &str, home: &Path) -> Output {
    Command::new("sh")
        .args([OsStr::new("-c"), OsStr::new(command)])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .stdin(Stdio::null())
        .output()
        .expect("the hook command runs")
}

fn assert_quiet_success(output: &Output) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn a_hook_ends_quietly_and_successfully_without_its_binary_and_with_one_that_does_not_know_event() {
    for (location, settings_at) in [("--host", 0), ("--cage", 1)] {
        let checkout = BoardCheckout::new();
        let mut sandbox = with_hook_set("whole");
        sandbox.run_binary(checkout.binary());
        let started = launch(&sandbox, &[location, "--name", "api"], unchanged);
        let settings = started.settings_at(settings_at);
        let command = hook_command(&settings);
        let scratch = report_dir();
        let called = scratch.path().join("called");

        checkout.remove_binary();
        assert_quiet_success(&run_hook(command, scratch.path()));
        assert_quiet_success(&run_hook(start_note_command(&settings), scratch.path()));
        checkout.add_binary_that_refuses(&called);
        assert_quiet_success(&run_hook(command, scratch.path()));

        let variable = |name: &str| {
            let value = sandbox
                .env()
                .into_iter()
                .find_map(|(key, value)| (key == name).then_some(value))
                .expect("a variable of the sandbox");
            value.into_string().expect("a UTF-8 value")
        };
        let board = match location {
            "--cage" => [
                variable("SESSION_BOARD_PORT"),
                variable("SESSION_BOARD_STATE"),
                variable("SESSION_BOARD_RUNTIME_DIR"),
            ],
            _ => [String::new(), String::new(), String::new()],
        };
        assert_eq!(
            fs::read_to_string(&called).expect("the binary was called"),
            format!("event api\n{}\n", board.join("\n")),
            "{location}"
        );

        fs::remove_file(&called).expect("the record is removed");
        let start_note = run_hook(start_note_command(&settings), scratch.path());
        assert_eq!(start_note.status.code(), Some(0), "{start_note:?}");
        assert_eq!(start_note.stdout, b"to stdout\n");
        assert!(start_note.stderr.is_empty(), "{start_note:?}");
        assert_eq!(
            fs::read_to_string(&called).expect("the binary was called"),
            format!("start-note\n{}\n", board.join("\n")),
            "{location}"
        );
    }
}
