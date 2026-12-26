//! The hook set `launch` gives the program, seen from the program: the arguments it is started
//! with, and what a shell makes of the hook commands. Whether the session host announces that the
//! session takes deliveries. And that a launch that cannot give the hook set starts nothing.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::ffi::OsStr;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use board_core::forwarding::OLD_BOARD_NAME;
use board_session_host::Size;
use board_session_host::protocol::Role;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::pty::{
    LaunchedArguments, Location, Peer, Running, Sandbox, Terminal, path_arg, report_dir,
    unlinked_run_of,
};

const SIZE: Size = Size { cols: 97, rows: 31 };
/// How the line that says why the further commands are left out starts.
const NO_PR_COMMANDS: &str = "launch: no further pull request commands for this session: ";
/// What the recording program prints first.
const STARTED: &str = "READY";
/// The events the hook set has entries for.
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

/// What the program of a launch was started with.
struct Started {
    location: Location,
    /// All arguments, the launcher's own included.
    args: Vec<String>,
    /// What the terminal showed until the program's first output.
    shown_before: String,
    /// The names of the sessions that ran.
    sessions: Vec<String>,
    /// What the session host of the one session announced.
    takes_deliveries: bool,
}

impl Started {
    /// The arguments with the launcher's own taken out, which have to be there.
    fn given(&self) -> LaunchedArguments {
        LaunchedArguments::of(self.location, &self.args).expect("the hook set")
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
         printf {STARTED}\n\
         head -c 1 >/dev/null\n",
        reports = path_arg(reports.path()),
    );
    sandbox.stand_in_as_given("claude", &recorder);
    sandbox.stand_in_as_given("claude-cage", &recorder);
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
        location: if words.contains(&"--cage") {
            Location::Cage
        } else {
            Location::Host
        },
        args: nul_separated(&reports.path().join("args")),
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

/// The command every entry of the hook set runs but the two that keep their output.
fn hook_command(settings: &Value) -> &str {
    the_command(settings, |command| !keeps_its_output(command))
}

/// The command that posts the start of the session.
fn start_command(settings: &Value) -> &str {
    the_command(settings, |command| {
        keeps_its_output(command) && !gives_the_start_note(command)
    })
}

fn start_note_command(settings: &Value) -> &str {
    the_command(settings, gives_the_start_note)
}

fn keeps_its_output(command: &str) -> bool {
    !command.ends_with(" >/dev/null 2>&1 || true")
}

fn gives_the_start_note(command: &str) -> bool {
    command.contains(" start-note ")
}

/// The one command of the hook set among those that `wanted` picks.
fn the_command(settings: &Value, wanted: impl Fn(&str) -> bool) -> &str {
    let mut commands: Vec<&str> = settings["hooks"]
        .as_object()
        .expect("the hooks")
        .values()
        .flat_map(|groups| groups.as_array().expect("the entries of an event"))
        .flat_map(|group| group["hooks"].as_array().expect("the hooks of an entry"))
        .map(|hook| hook["command"].as_str().expect("a command"))
        .filter(|command| wanted(command))
        .collect();
    commands.dedup();
    let [command] = commands[..] else {
        panic!("one command for all entries: {commands:?}");
    };
    command
}

#[test]
fn a_host_session_started_with_a_prompt_gets_the_hook_set_before_everything_else() {
    let sandbox = Sandbox::new();

    let started = launch(
        &sandbox,
        &["--host", "--name", "api", "--", "--", "--settings are odd"],
        unchanged,
    );

    let LaunchedArguments { own, settings } = started.given();
    assert_eq!(own, ["--", "--settings are odd"]);
    assert_eq!(events(&settings), EVENTS);
    assert!(hook_command(&settings).contains("event 'api' "));
    assert!(start_command(&settings).contains("event 'api' "));
    assert_eq!(started.shown_before, "");
}

#[test]
fn a_cage_session_started_with_a_prompt_gets_the_hook_set_behind_the_options_of_the_cage() {
    for own in [&["--mode", "plan"][..], &["--mode", "auto", "--mount-cwd"]] {
        let sandbox = Sandbox::new();
        let words = [
            &["--cage", "--name", "api", "--"],
            own,
            &["--", "--", "hello"],
        ]
        .concat();

        let started = launch(&sandbox, &words, unchanged);

        let given = started.given();
        let settings = given.settings;
        assert_eq!(events(&settings), EVENTS);
        assert!(hook_command(&settings).contains("event 'api' "));
        assert!(start_command(&settings).contains("event 'api' "));
        assert_eq!(given.own, [own, &["--", "--", "hello"]].concat());
        assert_eq!(started.shown_before, "");
    }
}

#[test]
fn a_cage_without_a_separator_gets_one_before_the_hook_set() {
    let sandbox = Sandbox::new();

    let started = launch(&sandbox, &["--cage", "--", "--mode", "plan"], unchanged);

    let given = started.given();
    assert_eq!(events(&given.settings), EVENTS);
    assert_eq!(given.own, ["--mode", "plan", "--"]);
}

#[test]
fn every_session_gets_the_one_hook_set_and_takes_deliveries() {
    for location in ["--host", "--cage"] {
        let sandbox = Sandbox::new();
        sandbox.write_env_file("AGENT_BOARD_PORT=1\n");

        let started = launch(&sandbox, &[location], unchanged);

        let settings = started.given().settings;
        assert_eq!(events(&settings), EVENTS, "{location}");
        assert_eq!(
            matchers(&settings, "PreToolUse"),
            ["Bash|Agent", "AskUserQuestion|ExitPlanMode"],
            "{location}"
        );
        assert!(started.takes_deliveries, "{location}");
        assert_eq!(started.shown_before, "");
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
fn further_commands_get_their_entries() {
    const GH: (&str, &str) = ("Bash(gh pr create *)", "'api' >/dev/null 2>&1 || true");
    const PLAIN: (&str, &str) = (
        "Bash(create-pr *)",
        "'api' 'create-pr' >/dev/null 2>&1 || true",
    );
    const PATHED: (&str, &str) = (
        "Bash(*/open pr *)",
        "'api' 'open pr' >/dev/null 2>&1 || true",
    );

    for location in ["--host", "--cage"] {
        let sandbox = Sandbox::new();
        sandbox.write_env_file(
            "AGENT_BOARD_PR_COMMANDS=Bash(create-pr *), Bash(*/open pr *),Bash(create-pr *)\n",
        );

        let started = launch(&sandbox, &[location, "--name", "api"], unchanged);

        let settings = started.given().settings;
        assert_eq!(events(&settings), EVENTS, "{location}");
        for event in ["PostToolUse", "PostToolUseFailure"] {
            assert_eq!(
                bash_entries(&settings, event),
                [GH, PLAIN, PATHED],
                "{location} {event}"
            );
        }
        assert_eq!(started.shown_before, "");
    }
}

#[test]
fn further_commands_of_another_form_are_left_out_behind_one_line() {
    for location in ["--host", "--cage"] {
        let sandbox = Sandbox::new();
        sandbox.write_env_file("AGENT_BOARD_PR_COMMANDS=Bash(create-pr *),hidden\n");

        let started = launch(&sandbox, &[location, "--name", "api"], unchanged);

        let settings = started.given().settings;
        assert_eq!(events(&settings), EVENTS, "{location}");
        assert!(hook_command(&settings).contains("event 'api' "));
        assert_eq!(bash_entries(&settings, "PostToolUse").len(), 1);
        let reason = started.reason_after(NO_PR_COMMANDS);
        assert!(reason.starts_with("AGENT_BOARD_PR_COMMANDS "), "{reason}");
        assert!(reason.contains("Bash(<command> *)"), "{reason}");
        assert!(!reason.contains("hidden"), "{reason}");
    }
}

#[test]
fn without_an_environment_file_the_hook_set_is_the_same() {
    let sandbox = Sandbox::new();
    assert!(!sandbox.env_file().exists());

    let started = launch(&sandbox, &["--host"], unchanged);

    assert_eq!(events(&started.given().settings), EVENTS);
}

#[test]
fn a_launcher_without_a_home_gives_a_host_session_the_hook_set() {
    let sandbox = Sandbox::new();
    // Without `HOME` the launcher takes the home of the account that runs the tests, and an install
    // there that still has its old name names the directory of the control sockets.
    let sockets = sandbox.socket_dir();
    fs::create_dir(&sockets).expect("a directory for the control sockets");
    symlink(&sockets, sockets.with_file_name(OLD_BOARD_NAME)).expect("its old name");

    let started = launch(&sandbox, &["--host"], |command| {
        command.env_remove("HOME");
    });

    assert_eq!(events(&started.given().settings), EVENTS);
    assert_eq!(started.shown_before, "");
}

#[test]
fn a_name_the_launcher_chose_is_the_one_the_hooks_report() {
    let sandbox = Sandbox::new();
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
    let settings = started.given().settings;
    assert!(hook_command(&settings).contains(&format!("event '{name}' ")));
    assert!(start_command(&settings).contains(&format!("event '{name}' ")));
}

#[test]
fn the_users_settings_file_is_found_from_the_directory_of_the_session() {
    let sandbox = Sandbox::new();
    let project = report_dir();
    let own_entry = json!({"hooks": [{"type": "command", "command": "true"}]});
    fs::write(
        project.path().join("mine.json"),
        json!({"model": "opus", "hooks": {"Stop": [own_entry]}}).to_string(),
    )
    .expect("the user's settings");
    let cwd = path_arg(project.path());

    for (location, own) in [("--host", &[][..]), ("--cage", &["--"][..])] {
        let words = [
            &[location, "--cwd", cwd, "--"],
            own,
            &["--continue", "--settings", "mine.json", "--", "hello"],
        ]
        .concat();

        let started = launch(&sandbox, &words, unchanged);

        let given = started.given();
        let settings = given.settings;
        assert_eq!(settings["model"], "opus");
        let stop = settings["hooks"]["Stop"].as_array().expect("the entries");
        assert_eq!(stop.len(), 2, "{stop:?}");
        assert_eq!(stop[0], own_entry);
        assert_eq!(given.own, [own, &["--continue", "--", "hello"]].concat());
    }
}

#[test]
fn an_environment_file_that_cannot_be_read_leaves_out_only_the_further_commands() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.env_file()).expect("a directory in its place");

    for location in ["--host", "--cage"] {
        let started = launch(&sandbox, &[location], unchanged);

        assert_eq!(events(&started.given().settings), EVENTS, "{location}");
        let reason = started.reason_after(NO_PR_COMMANDS);
        assert!(reason.starts_with("cannot read "), "{reason}");
    }
}

/// Asserts that `launch` with `words` says in one line that it fails with `message` and exits with
/// status 1, and that it neither ran a program nor left anything in the runtime directory. `adjust`
/// changes the launcher's surroundings.
fn assert_launch_fails(
    sandbox: &Sandbox,
    words: &[&str],
    message: &str,
    adjust: impl FnOnce(&mut Command),
) {
    let terminal = Terminal::new(SIZE);
    let mut command = sandbox.session_command(&terminal, [&["launch"], words].concat());
    adjust(&mut command);

    let status = Running::spawn(command).wait();

    terminal.wait_for(b"\n");
    assert_eq!(
        String::from_utf8_lossy(&terminal.output()),
        format!("agent-board: launch: {message}\r\n"),
        "{words:?}"
    );
    assert_eq!(status.code(), Some(1), "{words:?}");
    assert!(!sandbox.a_default_stand_in_ran(), "{words:?}");
    let sockets = sandbox.socket_dir();
    let runtime = sockets.parent().expect("the runtime directory");
    let left: Vec<PathBuf> = fs::read_dir(runtime)
        .expect("the runtime directory")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    assert_eq!(left, Vec::<PathBuf>::new(), "{words:?}");
}

#[test]
fn settings_that_cannot_take_the_hook_set_fail_the_launch() {
    const CORRECT: &str = "correct what --settings is given, or leave it out";

    for (location, own) in [("--host", &[][..]), ("--cage", &["--mode", "plan", "--"])] {
        for (value, reason) in [
            ("{\"hidden\": ", "the --settings value is not a JSON object"),
            (
                "missing-hidden.json",
                "cannot read the file given to --settings: No such file or directory (os error 2)",
            ),
            (
                "{\"hooks\": \"hidden\"}",
                "hooks in the --settings value is not an object",
            ),
        ] {
            let sandbox = Sandbox::new();
            // The launch says only why it failed, not also what else it would have left out.
            sandbox.write_env_file("AGENT_BOARD_PR_COMMANDS=unusable\n");
            let words = [
                &[location, "--"],
                own,
                &["--settings", value, "-c", "--", "hello"],
            ]
            .concat();

            assert_launch_fails(&sandbox, &words, &format!("{reason}; {CORRECT}"), unchanged);
        }
    }
}

#[test]
fn a_cage_whose_hooks_cannot_be_told_where_the_board_is_fails_the_launch() {
    const CANNOT: &str = "a cage's hooks cannot be told where the board is";
    const CORRECT: &str = "correct AGENT_BOARD_PORT, AGENT_BOARD_STATE or HOME";
    let sandbox = Sandbox::new();

    assert_launch_fails(
        &sandbox,
        &["--cage"],
        &format!("{CANNOT}: AGENT_BOARD_PORT must be a port number, got \"x\"; {CORRECT}"),
        |command| {
            command.env("AGENT_BOARD_PORT", "x");
        },
    );
    assert_launch_fails(
        &sandbox,
        &["--cage"],
        &format!(
            "{CANNOT}: the home directory is unknown, so the default state or projects directory \
             cannot be placed; {CORRECT}"
        ),
        |command| {
            command.env_remove("HOME").env_remove("AGENT_BOARD_STATE");
        },
    );
}

#[test]
fn a_launcher_whose_executable_is_gone_fails_the_launch() {
    for location in ["--host", "--cage"] {
        let checkout = BoardCheckout::new();
        let launcher = checkout.dir.path().join("launcher");
        fs::write(&launcher, unlinked_run_of(&checkout.binary())).expect("a launcher");
        fs::set_permissions(&launcher, Permissions::from_mode(0o755)).expect("it is runnable");
        let mut sandbox = Sandbox::new();
        sandbox.run_binary(launcher);

        assert_launch_fails(
            &sandbox,
            &[location],
            &format!(
                "the agent-board executable {}.run (deleted) is gone; build it again with \
                 scripts/build",
                checkout.binary().display()
            ),
            unchanged,
        );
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
        let shim = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/agent-board");
        fs::create_dir(checkout.dir.path().join("bin")).expect("the bin directory");
        fs::create_dir(checkout.dir.path().join(".bin")).expect("the .bin directory");
        fs::copy(shim, checkout.dir.path().join("bin/agent-board")).expect("a copy of the shim");
        // Not a symbolic link: the binary looks for its checkout where the link leads.
        fs::hard_link(env!("CARGO_BIN_EXE_agent-board"), checkout.binary())
            .expect("a link to the binary");
        checkout
    }

    fn binary(&self) -> PathBuf {
        self.dir.path().join(".bin/agent-board")
    }

    fn remove_binary(&self) {
        fs::remove_file(self.binary()).expect("the binary is removed");
    }

    /// Puts a binary in place that refuses its subcommand, as one from before `event` does. It
    /// appends its arguments and the board's variables it was given to `called`.
    fn add_binary_that_refuses(&self, called: &Path) {
        let refusing = format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$*\" \"$AGENT_BOARD_PORT\" \"$AGENT_BOARD_STATE\" \
             \"$AGENT_BOARD_RUNTIME_DIR\" >>'{}'\n\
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
    for location in ["--host", "--cage"] {
        let checkout = BoardCheckout::new();
        let mut sandbox = Sandbox::new();
        sandbox.run_binary(checkout.binary());
        let started = launch(&sandbox, &[location, "--name", "api"], unchanged);
        let settings = started.given().settings;
        let command = hook_command(&settings);
        let scratch = report_dir();
        let called = scratch.path().join("called");

        checkout.remove_binary();
        assert_quiet_success(&run_hook(command, scratch.path()));
        assert_quiet_success(&run_hook(start_command(&settings), scratch.path()));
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
                variable("AGENT_BOARD_PORT"),
                variable("AGENT_BOARD_STATE"),
                variable("AGENT_BOARD_RUNTIME_DIR"),
            ],
            _ => [String::new(), String::new(), String::new()],
        };
        assert_eq!(
            fs::read_to_string(&called).expect("the binary was called"),
            format!("event api\n{}\n", board.join("\n")),
            "{location}"
        );

        for (command, arguments) in [
            (start_command(&settings), "event api"),
            (start_note_command(&settings), "start-note"),
        ] {
            fs::remove_file(&called).expect("the record is removed");
            let output = run_hook(command, scratch.path());
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert_eq!(output.stdout, b"to stdout\n");
            assert!(output.stderr.is_empty(), "{output:?}");
            assert_eq!(
                fs::read_to_string(&called).expect("the binary was called"),
                format!("{arguments}\n{}\n", board.join("\n")),
                "{location}"
            );
        }
    }
}
