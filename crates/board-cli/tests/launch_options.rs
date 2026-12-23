//! What `launch` does when it starts, seen from outside: the session's name, the directory the
//! program starts in, the error file of a named launcher, the processes the session descends from,
//! the terminal guard and the terminal settings the program is given.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::ExitStatus;
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};

use board_session_host::Size;
use board_session_host::ledger::FIXED_RESET;
use board_session_host::protocol::{Message, Role, SessionInfo};
use rustix::fs::{Mode, OFlags};
use rustix::process::Signal;
use rustix::termios::{InputModes, OptionalActions, Termios};
use serde_json::Value;

use pty::{
    PATIENCE, POLL, Peer, Running, SCREEN_DRAWN, Sandbox, Terminal, assert_refused,
    assert_same_settings, launch_args, path_arg, report_dir, screen_stand_in, wait_until,
};

const SIZE: Size = Size { cols: 97, rows: 31 };
/// How many times the race for one name is run.
const RACE_ROUNDS: usize = 10;
const KITTY_KEYBOARD_POP: &[u8] = b"\x1b[<99u";
const BRACKETED_PASTE_OFF: &[u8] = b"\x1b[?2004l";
const INIT_PID: u32 = 1;

/// Prints `READY`, then waits for a line of input and exits 0.
const READY_THEN_A_LINE: &str = "#!/bin/sh\nprintf READY\nhead -c 1 >/dev/null\n";
/// Appends a line to `runs` in the directory given as its first argument, prints `READY`, then
/// waits for a line of input and exits 0.
const COUNTING_PROGRAM: &str =
    "#!/bin/sh\necho run >>\"$1/runs\"\nprintf READY\nhead -c 1 >/dev/null\n";
/// Records its working directory in `pwd` in the directory given as its first argument, prints
/// `READY`, then waits for a line of input and exits 0.
const PWD_PROGRAM: &str = "#!/bin/sh\npwd -P >\"$1/pwd\"\nprintf READY\nhead -c 1 >/dev/null\n";

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("a report")
}

fn lines(path: &Path) -> Vec<String> {
    read(path).lines().map(str::to_owned).collect()
}

/// The names of everything in the control socket directory, sorted.
fn entries(sandbox: &Sandbox) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(sandbox.socket_dir())
        .expect("the control socket directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .into_string()
                .expect("a UTF-8 name")
        })
        .collect();
    names.sort();
    names
}

/// The names of the control sockets in the directory, without their extension, sorted.
fn sockets(sandbox: &Sandbox) -> Vec<String> {
    entries(sandbox)
        .iter()
        .filter_map(|name| name.strip_suffix(".sock").map(str::to_owned))
        .collect()
}

fn session_info(sandbox: &Sandbox, name: &str) -> SessionInfo {
    Peer::connect(sandbox, name, Role::Listing).info()
}

/// What the launcher prints when a launch fails with `message`, as a terminal shows it.
fn refusal_on_a_terminal(message: &str) -> String {
    format!("session-board: launch: {message}\r\n")
}

/// Ends a launcher whose program waits for a line, and checks that it ended well.
fn finish(terminal: &Terminal, launcher: &mut Running) {
    terminal.write(b"\r");
    assert_eq!(launcher.wait().code(), Some(0));
}

/// Starts `launch` on the host without a name, as run from `working_dir`, with `options` after it.
fn start_unnamed(
    sandbox: &Sandbox,
    terminal: &Terminal,
    working_dir: &Path,
    options: &[&str],
) -> Running {
    let mut args = vec!["launch", "--host"];
    args.extend_from_slice(options);
    let mut command = sandbox.session_command(terminal, args);
    command.current_dir(working_dir);
    Running::spawn(command)
}

#[test]
fn name_gives_the_session_that_name() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("api", &[]));
    terminal.wait_for(b"READY");

    assert_eq!(session_info(&sandbox, "api").name, "api");
    assert_eq!(sockets(&sandbox), ["api"]);

    finish(&terminal, &mut launcher);
}

#[test]
fn a_second_launcher_cannot_take_the_name_of_a_running_session() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    sandbox.stand_in("claude", COUNTING_PROGRAM);
    let args = launch_args("api", &[path_arg(reports.path())]);
    let first_terminal = Terminal::new(SIZE);
    let second_terminal = Terminal::new(SIZE);
    let mut first = sandbox.start(&first_terminal, args.clone());
    first_terminal.wait_for(b"READY");

    let status = sandbox.start(&second_terminal, args).wait();

    assert_eq!(status.code(), Some(1));
    second_terminal
        .wait_for(refusal_on_a_terminal("a session named api is already running").as_bytes());
    assert_eq!(lines(&reports.path().join("runs")), ["run"]);
    assert_eq!(sockets(&sandbox), ["api"]);
    assert!(first.try_wait().is_none(), "the first session runs on");
    finish(&first_terminal, &mut first);
}

/// Waits until one of `launchers` has ended, and tells which and how.
fn first_to_end(launchers: &mut [Running]) -> (usize, ExitStatus) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        for (index, launcher) in launchers.iter_mut().enumerate() {
            if let Some(status) = launcher.try_wait() {
                return (index, status);
            }
        }
        assert!(
            Instant::now() < deadline,
            "no launcher ended, though they share a name"
        );
        thread::sleep(POLL);
    }
}

#[test]
fn of_two_launchers_started_together_with_one_name_exactly_one_hosts() {
    for round in 0..RACE_ROUNDS {
        let sandbox = Sandbox::new();
        let reports = report_dir();
        sandbox.stand_in("claude", COUNTING_PROGRAM);
        let terminals = [Terminal::new(SIZE), Terminal::new(SIZE)];
        let commands = terminals.each_ref().map(|terminal| {
            sandbox.session_command(terminal, launch_args("race", &[path_arg(reports.path())]))
        });
        let start = Barrier::new(terminals.len());

        let mut launchers: Vec<Running> = thread::scope(|scope| {
            let starting: Vec<_> = commands
                .into_iter()
                .map(|command| {
                    let start = &start;
                    scope.spawn(move || {
                        start.wait();
                        Running::spawn(command)
                    })
                })
                .collect();
            starting
                .into_iter()
                .map(|launcher| launcher.join().expect("a launcher starts"))
                .collect()
        });

        let (loser, status) = first_to_end(&mut launchers);
        let winner = 1 - loser;
        assert_eq!(status.code(), Some(1), "round {round}");
        terminals[loser]
            .wait_for(refusal_on_a_terminal("a session named race is already running").as_bytes());
        terminals[winner].wait_for(b"READY");
        assert_eq!(sockets(&sandbox), ["race"], "round {round}");
        assert_eq!(
            lines(&reports.path().join("runs")),
            ["run"],
            "round {round}"
        );
        assert!(launchers[winner].try_wait().is_none(), "round {round}");
        finish(&terminals[winner], &mut launchers[winner]);
    }
}

#[test]
fn a_session_without_a_name_is_named_after_its_directory() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    let directories = report_dir();
    let project = directories.path().join("My Project!");
    fs::create_dir(&project).expect("the project directory");
    let first_terminal = Terminal::new(SIZE);
    let second_terminal = Terminal::new(SIZE);
    let mut first = start_unnamed(&sandbox, &first_terminal, &project, &[]);
    first_terminal.wait_for(b"READY");
    let mut second = start_unnamed(&sandbox, &second_terminal, &project, &[]);
    second_terminal.wait_for(b"READY");

    assert_eq!(sockets(&sandbox), ["My-Project--2", "My-Project-"]);
    assert_eq!(session_info(&sandbox, "My-Project-").name, "My-Project-");
    assert_eq!(
        session_info(&sandbox, "My-Project--2").name,
        "My-Project--2"
    );

    finish(&first_terminal, &mut first);
    finish(&second_terminal, &mut second);
}

#[test]
fn the_root_directory_gives_a_session_named_session() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    let directories = report_dir();
    let terminal = Terminal::new(SIZE);
    let mut launcher = start_unnamed(&sandbox, &terminal, directories.path(), &["--cwd", "/"]);
    terminal.wait_for(b"READY");

    assert_eq!(sockets(&sandbox), ["session"]);
    let info = session_info(&sandbox, "session");
    assert_eq!(info.name, "session");
    assert_eq!(info.directory, "/");

    finish(&terminal, &mut launcher);
}

#[test]
fn a_directory_whose_name_maps_to_nothing_gives_a_session_named_session() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    let directories = report_dir();
    let dashes = directories.path().join("-.-");
    fs::create_dir(&dashes).expect("the directory");
    let terminal = Terminal::new(SIZE);
    let mut launcher = start_unnamed(&sandbox, &terminal, &dashes, &[]);
    terminal.wait_for(b"READY");

    assert_eq!(sockets(&sandbox), ["session"]);

    finish(&terminal, &mut launcher);
}

/// Starts session `name` on the host with `--cwd cwd`, run from `from` when given, with the
/// program given the directory of `reports`, and returns once the program is up.
fn launch_in(
    sandbox: &Sandbox,
    reports: &Path,
    name: &str,
    cwd: &OsStr,
    from: Option<&Path>,
) -> (Terminal, Running) {
    sandbox.stand_in("claude", PWD_PROGRAM);
    let terminal = Terminal::new(SIZE);
    let mut command = sandbox.session_command(
        &terminal,
        [
            OsStr::new("launch"),
            OsStr::new("--name"),
            OsStr::new(name),
            OsStr::new("--host"),
            OsStr::new("--cwd"),
            cwd,
            reports.as_os_str(),
        ],
    );
    if let Some(from) = from {
        command.current_dir(from);
    }
    let launcher = Running::spawn(command);
    terminal.wait_for(b"READY");
    (terminal, launcher)
}

#[test]
fn cwd_starts_the_program_in_that_directory() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let directories = report_dir();
    let awkward = directories.path().join("it's a \"quiet\" place");
    fs::create_dir(&awkward).expect("the directory");
    let (terminal, mut launcher) = launch_in(
        &sandbox,
        reports.path(),
        "awkward",
        awkward.as_os_str(),
        None,
    );

    let canonical = fs::canonicalize(&awkward).expect("the directory");
    assert_eq!(
        read(&reports.path().join("pwd")),
        format!("{}\n", canonical.display())
    );
    assert_eq!(
        session_info(&sandbox, "awkward").directory,
        canonical.display().to_string()
    );

    finish(&terminal, &mut launcher);
}

#[test]
fn a_relative_cwd_is_relative_to_where_launch_ran() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let directories = report_dir();
    fs::create_dir(directories.path().join("inner")).expect("the directory");
    let (terminal, mut launcher) = launch_in(
        &sandbox,
        reports.path(),
        "relative",
        OsStr::new("inner"),
        Some(directories.path()),
    );

    let canonical = fs::canonicalize(directories.path().join("inner")).expect("the directory");
    assert_eq!(
        read(&reports.path().join("pwd")),
        format!("{}\n", canonical.display())
    );
    assert_eq!(
        session_info(&sandbox, "relative").directory,
        canonical.display().to_string()
    );

    finish(&terminal, &mut launcher);
}

#[test]
fn a_missing_cwd_fails_the_launch_and_runs_nothing() {
    let sandbox = Sandbox::new();
    let directories = report_dir();
    let missing = directories.path().join("missing");

    let output = sandbox
        .command(["launch", "--host", "--cwd", path_arg(&missing)])
        .output()
        .expect("the launcher runs");

    assert_refused(
        &output,
        &format!(
            "launch: cannot change to directory {}: No such file or directory (os error 2)",
            missing.display()
        ),
    );
    assert!(!sandbox.a_default_stand_in_ran());
}

/// The error file `<name>.error` as JSON, which ends with a line feed.
fn error_file(sandbox: &Sandbox, name: &str) -> Value {
    let content = fs::read_to_string(sandbox.socket_dir().join(format!("{name}.error")))
        .expect("the error file");
    let json = content
        .strip_suffix('\n')
        .unwrap_or_else(|| panic!("the error file does not end with a line feed: {content:?}"));
    serde_json::from_str(json).expect("the error file is JSON")
}

fn keys(report: &Value) -> BTreeSet<&str> {
    report
        .as_object()
        .expect("a JSON object")
        .keys()
        .map(String::as_str)
        .collect()
}

/// Checks the fields every report has: the name, and a time in RFC 3339 with milliseconds in UTC.
fn assert_name_and_time(report: &Value, name: &str) {
    assert_eq!(report["name"], name);
    let time = report["time"].as_str().expect("a time");
    assert_eq!(time.len(), "2000-01-01T00:00:00.000Z".len(), "{time}");
    assert!(time.ends_with('Z'), "{time}");
    time.parse::<jiff::Timestamp>().expect("a timestamp");
}

#[test]
fn a_launcher_refused_for_a_taken_name_leaves_the_reason() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    let first_terminal = Terminal::new(SIZE);
    let second_terminal = Terminal::new(SIZE);
    let mut first = sandbox.start(&first_terminal, launch_args("taken", &[]));
    first_terminal.wait_for(b"READY");

    let status = sandbox
        .start(&second_terminal, launch_args("taken", &[]))
        .wait();

    assert_eq!(status.code(), Some(1));
    let reason = "a session named taken is already running";
    second_terminal.wait_for(refusal_on_a_terminal(reason).as_bytes());
    let report = error_file(&sandbox, "taken");
    assert_eq!(keys(&report), BTreeSet::from(["name", "reason", "time"]));
    assert_name_and_time(&report, "taken");
    assert_eq!(report["reason"], reason);
    finish(&first_terminal, &mut first);
}

#[test]
fn a_named_launcher_with_a_missing_cwd_leaves_the_reason() {
    let sandbox = Sandbox::new();
    let directories = report_dir();
    let missing = directories.path().join("missing");

    let output = sandbox
        .command([
            "launch",
            "--name",
            "lost",
            "--host",
            "--cwd",
            path_arg(&missing),
        ])
        .output()
        .expect("the launcher runs");

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let printed = String::from_utf8(output.stderr).expect("UTF-8 output");
    let reason = printed
        .strip_prefix("session-board: launch: ")
        .and_then(|printed| printed.strip_suffix('\n'))
        .unwrap_or_else(|| panic!("an unexpected message: {printed:?}"));
    let report = error_file(&sandbox, "lost");
    assert_eq!(keys(&report), BTreeSet::from(["name", "reason", "time"]));
    assert_name_and_time(&report, "lost");
    assert_eq!(report["reason"], reason);
    assert!(
        reason.starts_with("cannot change to directory "),
        "{reason}"
    );
}

#[test]
fn a_program_that_ends_before_a_server_joined_leaves_its_plain_output() {
    let sandbox = Sandbox::new();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         printf '\\033[1;31mred\\033[0m plain\\n'\n\
         printf '\\033]0;a title\\007\\033[2Jtail line\\n'\n\
         exit 3\n",
    );
    let terminal = Terminal::new(SIZE);

    let status = sandbox
        .start(&terminal, launch_args("short-lived", &[]))
        .wait();

    assert_eq!(status.code(), Some(3));
    let report = error_file(&sandbox, "short-lived");
    assert_eq!(
        keys(&report),
        BTreeSet::from(["exit_code", "name", "output", "time"])
    );
    assert_name_and_time(&report, "short-lived");
    assert_eq!(report["exit_code"], 3);
    assert_eq!(report["output"], "red plain\ntail line\n");
}

#[test]
fn a_program_that_ends_after_a_server_joined_leaves_nothing() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", "#!/bin/sh\nprintf READY\nread -r line\nexit 3\n");
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("served", &[]));
    terminal.wait_for(b"READY");
    let mut server = Peer::connect(&sandbox, "served", Role::Server);
    server.info();
    server.join();
    server.wait_for(
        |message| matches!(message, Message::Responder { .. }),
        PATIENCE,
    );

    terminal.write(b"\r");

    assert_eq!(launcher.wait().code(), Some(3));
    assert_eq!(entries(&sandbox), Vec::<String>::new());
}

#[test]
fn a_program_that_ends_with_a_server_connected_that_never_joined_leaves_its_output() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", "#!/bin/sh\nprintf READY\nread -r line\nexit 3\n");
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("unwatched", &[]));
    terminal.wait_for(b"READY");
    let mut server = Peer::connect(&sandbox, "unwatched", Role::Server);
    server.info();

    terminal.write(b"\r");

    assert_eq!(launcher.wait().code(), Some(3));
    let report = error_file(&sandbox, "unwatched");
    assert_eq!(report["exit_code"], 3);
}

#[test]
fn a_launcher_without_a_name_leaves_no_error_file() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", "#!/bin/sh\nexit 3\n");
    let directories = report_dir();
    let terminal = Terminal::new(SIZE);

    let status = start_unnamed(&sandbox, &terminal, directories.path(), &[]).wait();

    assert_eq!(status.code(), Some(3));
    assert_eq!(entries(&sandbox), Vec::<String>::new());
}

#[test]
fn a_stale_error_file_is_removed_when_the_next_launcher_of_the_name_starts() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    sandbox
        .socket_directory()
        .ensure()
        .expect("the control socket directory");
    let stale = sandbox.socket_dir().join("again.error");
    fs::write(&stale, "left by an earlier launcher").expect("a stale error file");
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("again", &[]));

    terminal.wait_for(b"READY");

    assert!(!stale.exists());
    finish(&terminal, &mut launcher);
}

#[test]
fn list_skips_error_files_and_its_cleanup_leaves_them() {
    let sandbox = Sandbox::new();
    sandbox
        .socket_directory()
        .ensure()
        .expect("the control socket directory");
    let directory = sandbox.socket_dir();
    fs::write(directory.join("failed.error"), "{\"name\":\"failed\"}\n").expect("an error file");
    fs::write(directory.join("ghost.error"), "{\"name\":\"ghost\"}\n").expect("an error file");
    // Binding leaves a socket file behind that nothing listens on.
    drop(
        std::os::unix::net::UnixListener::bind(directory.join("ghost.sock"))
            .expect("a leftover socket"),
    );

    let output = sandbox.command(["list"]).output().expect("list runs");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "no controllable sessions are running\n"
    );
    assert_eq!(entries(&sandbox), ["failed.error", "ghost.error"]);
    assert_eq!(
        read(&directory.join("ghost.error")),
        "{\"name\":\"ghost\"}\n"
    );
}

#[test]
fn the_error_file_is_private_and_no_temporary_file_is_left() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", "#!/bin/sh\nexit 3\n");
    let directories = report_dir();
    let missing = directories.path().join("missing");
    let terminal = Terminal::new(SIZE);
    let mode_of_error_file = |name: &str| {
        fs::metadata(sandbox.socket_dir().join(format!("{name}.error")))
            .expect("the error file")
            .permissions()
            .mode()
            & 0o777
    };

    let failed = sandbox
        .command([
            "launch",
            "--name",
            "failed",
            "--host",
            "--cwd",
            path_arg(&missing),
        ])
        .output()
        .expect("the launcher runs");
    let ended = sandbox.start(&terminal, launch_args("ended", &[])).wait();

    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert_eq!(ended.code(), Some(3));
    assert_eq!(entries(&sandbox), ["ended.error", "failed.error"]);
    assert_eq!(mode_of_error_file("failed"), 0o600);
    assert_eq!(mode_of_error_file("ended"), 0o600);
}

/// The fields of `/proc/<pid>/stat` after the command name, which starts with the state and is
/// followed by the parent's pid; `None` when the process is gone.
fn stat_after_command(pid: u32) -> Option<Vec<String>> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, after_command) = stat.rsplit_once(')')?;
    Some(
        after_command
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
    )
}

fn process_id(process: &Running) -> u32 {
    u32::try_from(process.pid().as_raw_nonzero().get()).expect("a process ID is positive")
}

fn parent_of(pid: u32) -> Option<u32> {
    stat_after_command(pid)?.get(1)?.parse().ok()
}

/// Whether the process runs: one that ended and is only waiting to be reaped does not.
fn is_running(pid: u32) -> bool {
    stat_after_command(pid).is_some_and(|stat| stat.first().is_some_and(|state| state != "Z"))
}

#[test]
fn the_session_information_lists_the_launcher_and_its_ancestors_nearest_first() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("descent", &[]));
    terminal.wait_for(b"READY");

    let pids = session_info(&sandbox, "descent").session_host_pids;

    assert_eq!(pids[0], process_id(&launcher));
    assert_eq!(pids[1], std::process::id());
    assert_eq!(pids.last(), Some(&INIT_PID));
    assert_eq!(
        pids.iter().copied().collect::<BTreeSet<_>>().len(),
        pids.len(),
        "{pids:?} repeats a process"
    );
    for pair in pids.windows(2) {
        assert_eq!(parent_of(pair[0]), Some(pair[1]), "{pids:?}");
    }
    finish(&terminal, &mut launcher);
}

/// The terminal guard that `launcher` started, found among the processes of the machine.
fn guard_of(launcher: u32) -> Option<u32> {
    fs::read_dir("/proc")
        .expect("the process directory")
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<u32>().ok())
        .filter(|&pid| parent_of(pid) == Some(launcher))
        .find(|&pid| {
            fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|command| {
                command.split(|&byte| byte == 0).nth(1) == Some(b"terminal-guard".as_slice())
            })
        })
}

fn debug_text(settings: &Termios) -> String {
    format!("{settings:?}")
}

#[test]
fn the_guard_restores_the_terminal_when_the_launcher_is_killed() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    sandbox.stand_in("claude", &screen_stand_in(&reports.path().join("input")));
    let terminal = Terminal::new(SIZE);
    let before = terminal.termios();
    let launcher = sandbox.start(&terminal, launch_args("killed", &[]));
    terminal.wait_for(SCREEN_DRAWN.as_bytes());
    let guard = guard_of(process_id(&launcher)).expect("a guard runs");
    assert_ne!(
        debug_text(&before),
        debug_text(&terminal.termios()),
        "the session host leaves the terminal as it was"
    );

    launcher.signal(Signal::KILL);

    wait_until(
        || debug_text(&terminal.termios()) == debug_text(&before),
        PATIENCE,
        "the terminal's settings to be restored",
    );
    assert_same_settings(&before, &terminal.termios());
    let output = terminal.wait_for(FIXED_RESET);
    assert!(
        output.ends_with(FIXED_RESET),
        "the terminal's output ends with \"{}\"",
        output[output.len().saturating_sub(64)..].escape_ascii()
    );
    wait_until(|| !is_running(guard), PATIENCE, "the guard to end");
}

#[test]
fn the_guard_is_released_when_the_program_ends() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    sandbox.stand_in("claude", &screen_stand_in(&reports.path().join("input")));
    let terminal = Terminal::new(SIZE);
    let before = terminal.termios();
    let mut launcher = sandbox.start(&terminal, launch_args("released", &[]));
    terminal.wait_for(SCREEN_DRAWN.as_bytes());
    let guard = guard_of(process_id(&launcher)).expect("a guard runs");

    terminal.write(b"quit");

    assert_eq!(launcher.wait().code(), Some(0));
    terminal.wait_for(BRACKETED_PASTE_OFF);
    wait_until(|| !is_running(guard), PATIENCE, "the guard to end");
    // What the guard would write comes out before it ends, but the output is read by a thread of
    // its own; a pause lets it catch up.
    thread::sleep(Duration::from_millis(200));
    let output = terminal.output();
    assert!(
        !output
            .windows(KITTY_KEYBOARD_POP.len())
            .any(|window| window == KITTY_KEYBOARD_POP),
        "the terminal was reset a second time: {}",
        output.escape_ascii()
    );
    assert_same_settings(&before, &terminal.termios());
}

/// Gives the terminal's input the `IUTF8` flag, or takes it away.
fn set_utf8_input(terminal: &Terminal, on: bool) {
    let slave = rustix::fs::open(
        terminal.slave_path(),
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .expect("the slave opens");
    let mut settings = rustix::termios::tcgetattr(&slave).expect("the terminal's settings");
    settings.input_modes.set(InputModes::IUTF8, on);
    rustix::termios::tcsetattr(&slave, OptionalActions::Now, &settings)
        .expect("the terminal's settings are changed");
}

/// The flags `stty -a` reports to a program launched from a terminal whose `IUTF8` flag is `on`.
fn flags_of_the_program(on: bool) -> BTreeSet<String> {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    sandbox.stand_in("claude", "#!/bin/sh\nstty -a >\"$1/stty\"\n");
    let terminal = Terminal::new(SIZE);
    set_utf8_input(&terminal, on);

    let status = sandbox
        .start(
            &terminal,
            launch_args("settings", &[path_arg(reports.path())]),
        )
        .wait();

    assert_eq!(status.code(), Some(0));
    read(&reports.path().join("stty"))
        .split(|character: char| character.is_whitespace() || character == ';')
        .filter(|flag| !flag.is_empty())
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_program_gets_iutf8_from_a_terminal_that_has_it() {
    let flags = flags_of_the_program(true);

    assert!(flags.contains("iutf8"), "{flags:?}");
    assert!(!flags.contains("-iutf8"), "{flags:?}");
}

#[test]
fn the_program_gets_no_iutf8_from_a_terminal_that_lacks_it() {
    let flags = flags_of_the_program(false);

    assert!(flags.contains("-iutf8"), "{flags:?}");
    assert!(!flags.contains("iutf8"), "{flags:?}");
}
