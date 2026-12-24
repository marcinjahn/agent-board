#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use board_session_host::Size;
use rustix::process::Signal;
use tempfile::TempDir;

use pty::{
    Running, Sandbox, Terminal, assert_refused, assert_same_settings, contains, launch_args,
    path_arg, report_dir, wait_for_line,
};

const SIZE: Size = Size { cols: 97, rows: 31 };
const BRACKETED_PASTE_ON: &[u8] = b"\x1b[?2004h";
const BRACKETED_PASTE_OFF: &[u8] = b"\x1b[?2004l";
const ALTERNATE_SCREEN_ON: &[u8] = b"\x1b[?1049h";
const ALTERNATE_SCREEN_OFF: &[u8] = b"\x1b[?1049l";

/// Prints `READY`, then waits for a line of input and exits 0.
const READY_THEN_A_LINE: &str = "#!/bin/sh\nprintf READY\nhead -c 1 >/dev/null\n";
/// Prints `READY`, then runs until it is ended.
const READY_THEN_SLEEP: &str = "#!/bin/sh\nprintf READY\nexec sleep 30\n";

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("a report")
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).expect("the file").permissions().mode() & 0o777
}

fn after<'a>(haystack: &'a [u8], marker: &[u8]) -> &'a [u8] {
    let start = haystack
        .windows(marker.len())
        .position(|window| window == marker)
        .expect("the marker is there");
    &haystack[start + marker.len()..]
}

#[test]
fn the_program_gets_a_controlling_terminal_the_terminal_size_and_the_launchers_environment_with_its_process_id()
 {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    // As given, because a shell in between would add variables of its own.
    sandbox.stand_in_as_given(
        "claude",
        &format!(
            "#!/bin/sh\n\
             pwd -P >'{reports}/pwd'\n\
             cd '{reports}'\n\
             cut -d' ' -f6-8 /proc/$$/stat >stat\n\
             echo $$ >pid\n\
             stty size >size\n\
             cat /proc/$$/environ >environ\n",
            reports = path_arg(reports.path())
        ),
    );
    let working_dir = report_dir();
    let terminal = Terminal::new(SIZE);
    let mut command = sandbox.session_command(&terminal, launch_args("environment", &[]));
    command.current_dir(working_dir.path());
    let mut launcher = Running::spawn(command);

    let status = launcher.wait();

    assert_eq!(status.code(), Some(0));
    let pid = read(&reports.path().join("pid")).trim().to_owned();
    let stat = read(&reports.path().join("stat"));
    let [session, tty_nr, foreground_group] = stat.split_whitespace().collect::<Vec<_>>()[..]
    else {
        panic!("three fields of the program's stat: {stat:?}");
    };
    assert_eq!(session, pid, "the program leads its own session");
    assert_eq!(
        foreground_group, pid,
        "the program is the terminal's foreground"
    );
    assert_ne!(tty_nr, "0", "the program has a controlling terminal");
    assert_eq!(
        read(&reports.path().join("size")),
        format!("{} {}\n", SIZE.rows, SIZE.cols)
    );
    let canonical = fs::canonicalize(working_dir.path()).expect("the working directory");
    assert_eq!(
        read(&reports.path().join("pwd")),
        format!("{}\n", canonical.display())
    );
    let environ = fs::read(reports.path().join("environ")).expect("the environment");
    let environment: BTreeSet<&[u8]> = environ
        .split(|&byte| byte == 0)
        .filter(|entry| !entry.is_empty())
        .collect();
    let given: Vec<Vec<u8>> = sandbox
        .env()
        .iter()
        .map(|(name, value)| [name.as_bytes(), b"=", value.as_bytes()].concat())
        .chain([
            format!("CLAUDE_SESSION_BOARD_PROGRAM_PID={pid}").into_bytes(),
            b"CLAUDE_SESSION_BOARD_CAPABILITIES=events,typing,start-note".to_vec(),
        ])
        .collect();
    let expected: BTreeSet<&[u8]> = given.iter().map(Vec::as_slice).collect();
    assert_eq!(environment, expected);
}

#[test]
fn bytes_pass_through_unaltered_in_both_directions() {
    let sandbox = Sandbox::new();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\nstty raw -echo\nprintf READY\ncat \"$1\"\nhead -c 256 >\"$2\"\n",
    );
    let files = report_dir();
    let fixture_path = files.path().join("fixture");
    let received_path = files.path().join("received");
    let fixture: Vec<u8> = (0..=u8::MAX).collect();
    fs::write(&fixture_path, &fixture).expect("the fixture is written");
    let expected_output = [b"READY".as_slice(), &fixture].concat();
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(
        &terminal,
        launch_args(
            "bytes",
            &[path_arg(&fixture_path), path_arg(&received_path)],
        ),
    );
    terminal.wait_for(&expected_output);

    terminal.write(&fixture);
    let status = launcher.wait();

    assert_eq!(status.code(), Some(0));
    assert_eq!(terminal.output(), expected_output);
    assert_eq!(
        fs::read(&received_path).expect("the received bytes"),
        fixture
    );
}

#[test]
fn the_launcher_exits_with_the_programs_exit_status() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", "#!/bin/sh\nexit 7\n");
    let terminal = Terminal::new(SIZE);

    let status = sandbox.start(&terminal, launch_args("status", &[])).wait();

    assert_eq!(status.code(), Some(7));
}

#[test]
fn a_program_killed_by_a_signal_gives_128_plus_the_signal() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", "#!/bin/sh\nkill -TERM $$\nexit 0\n");
    let terminal = Terminal::new(SIZE);

    let status = sandbox.start(&terminal, launch_args("killed", &[])).wait();

    assert_eq!(status.code(), Some(143));
}

#[test]
fn the_terminal_settings_are_restored_when_the_program_ends() {
    let sandbox = Sandbox::new();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\nprintf '\\033[?2004h\\033[?1049h'\nexit 0\n",
    );
    let terminal = Terminal::new(SIZE);
    let before = terminal.termios();

    let status = sandbox
        .start(&terminal, launch_args("restored", &[]))
        .wait();

    assert_eq!(status.code(), Some(0));
    assert_same_settings(&before, &terminal.termios());
}

#[test]
fn the_terminal_is_restored_and_reset_on_a_termination_signal() {
    let sandbox = Sandbox::new();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\nprintf '\\033[?2004h\\033[?1049hREADY'\nexec sleep 30\n",
    );
    let terminal = Terminal::new(SIZE);
    let before = terminal.termios();
    let mut launcher = sandbox.start(&terminal, launch_args("terminated", &[]));
    let shown = terminal.wait_for(b"READY");
    assert!(contains(&shown, BRACKETED_PASTE_ON) && contains(&shown, ALTERNATE_SCREEN_ON));

    launcher.signal(Signal::TERM);
    let status = launcher.wait();

    assert_eq!(status.code(), Some(143));
    assert_same_settings(&before, &terminal.termios());
    terminal.wait_for(BRACKETED_PASTE_OFF);
    let output = terminal.wait_for(ALTERNATE_SCREEN_OFF);
    let reset = after(&output, b"READY");
    assert!(
        contains(reset, BRACKETED_PASTE_OFF) && contains(reset, ALTERNATE_SCREEN_OFF),
        "{}",
        reset.escape_ascii()
    );
    assert!(!sandbox.socket_path("terminated").exists());
}

#[test]
fn a_stalled_launching_terminal_holds_up_only_the_program() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         printf READY\n\
         while [ ! -e \"$1/go\" ]; do sleep 0.05; done\n\
         exec cat /dev/zero\n",
    );
    let mut terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(
        &terminal,
        launch_args("stalled", &[path_arg(reports.path())]),
    );
    terminal.wait_for(b"READY");

    terminal.stall();
    fs::write(reports.path().join("go"), "").expect("the go file");
    // Endless output fills the terminal and the launcher's queue for it in far less time.
    thread::sleep(Duration::from_millis(500));
    let viewer = Terminal::new(SIZE);
    let mut attach = sandbox.attach(&viewer, "stalled");
    let joined = attach.try_wait().is_none();
    let signalled = Instant::now();
    launcher.signal(Signal::TERM);
    let status = launcher.wait();

    assert!(
        joined,
        "a viewer joins while the launching terminal is stalled"
    );
    assert_eq!(status.code(), Some(143));
    assert!(
        signalled.elapsed() < Duration::from_secs(5),
        "the launcher took {:?} to end",
        signalled.elapsed()
    );
    attach.wait();
}

#[test]
fn the_program_is_found_on_path_and_gets_its_arguments_verbatim() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let arguments = reports.path().join("arguments");
    sandbox.stand_in(
        "claude",
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >'{}'\n",
            arguments.display()
        ),
    );
    let terminal = Terminal::new(SIZE);

    let status = sandbox
        .start(&terminal, launch_args("n", &["--", "--resume", "-x"]))
        .wait();

    assert_eq!(status.code(), Some(0));
    assert_eq!(read(&arguments), "--\n--resume\n-x\n");
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn launch_is_refused_inside_a_cage() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(launch_args("caged", &[]))
        .env("AGENT_CAGE", "1")
        .output()
        .expect("the launcher runs");

    assert_refused(
        &output,
        "launch: this runs on the host, not inside a cage: a cage has its own runtime directory, so \
         its session could not be reached from the host; run it in a terminal on the host",
    );
    assert!(!sandbox.socket_dir().exists());
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn launch_is_refused_without_a_runtime_directory() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(launch_args("nowhere", &[]))
        .env_remove("SESSION_BOARD_RUNTIME_DIR")
        .output()
        .expect("the launcher runs");

    assert_refused(
        &output,
        "launch: $XDG_RUNTIME_DIR is not set, and the sessions' control sockets live there",
    );
    assert!(!sandbox.socket_dir().exists());
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn launch_refuses_host_and_cage_together() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(["launch", "--host", "--cage"])
        .output()
        .expect("the launcher runs");

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(!sandbox.socket_dir().exists());
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn launch_is_refused_for_an_invalid_session_name() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(launch_args("a/b", &[]))
        .output()
        .expect("the launcher runs");

    assert_refused(
        &output,
        "launch: a session name may only hold letters, digits, '.', '_' and '-'",
    );
    assert!(!sandbox.socket_dir().exists());
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn launch_is_refused_without_a_terminal() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(launch_args("detached", &[]))
        .output()
        .expect("the launcher runs");

    assert_refused(
        &output,
        "launch: needs a terminal on its standard input and output",
    );
    let files: Vec<_> = fs::read_dir(sandbox.socket_dir())
        .expect("the directory of the error file")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(files, ["detached.error"]);
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn launch_is_refused_for_the_name_of_a_running_session() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_SLEEP);
    let first_terminal = Terminal::new(SIZE);
    let second_terminal = Terminal::new(SIZE);
    let mut first = sandbox.start(&first_terminal, launch_args("taken", &[]));
    first_terminal.wait_for(b"READY");

    let status = sandbox
        .start(&second_terminal, launch_args("taken", &[]))
        .wait();

    assert_eq!(status.code(), Some(1));
    second_terminal
        .wait_for(b"session-board: launch: a session named taken is already running\r\n");
    assert!(first.try_wait().is_none(), "the first session runs on");
    assert!(sandbox.socket_path("taken").exists());
    first.signal(Signal::TERM);
    assert_eq!(first.wait().code(), Some(143));
}

#[test]
fn the_control_socket_directory_is_private_and_the_socket_goes_away_at_exit() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("private", &[]));
    terminal.wait_for(b"READY");
    let socket = sandbox.socket_path("private");

    assert_eq!(mode_of(&sandbox.socket_dir()), 0o700);
    let metadata = fs::symlink_metadata(&socket).expect("the control socket");
    assert!(metadata.file_type().is_socket());
    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    let lock = sandbox.socket_dir().join("private.lock");
    assert!(lock.exists());

    terminal.write(b"\r");
    assert_eq!(launcher.wait().code(), Some(0));
    assert!(!socket.exists());
    assert!(!lock.exists());
}

#[test]
fn a_change_of_the_launching_terminals_size_reaches_the_program() {
    let sandbox = Sandbox::new();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         trap 'stty size >>\"$1/sizes\"' WINCH\n\
         printf READY\n\
         while :; do sleep 0.05; done\n",
    );
    let reports = report_dir();
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(
        &terminal,
        launch_args("resized", &[path_arg(reports.path())]),
    );
    terminal.wait_for(b"READY");

    terminal.set_size(Size {
        cols: 100,
        rows: 30,
    });

    wait_for_line(&reports.path().join("sizes"), "30 100");
    launcher.signal(Signal::TERM);
    assert_eq!(launcher.wait().code(), Some(143));
}

/// A sandbox whose `claude` and `claude-cage` write their own name and their arguments, one per
/// line, to the file `ran` of the returned report directory.
fn recording_stand_ins() -> (Sandbox, TempDir) {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    for program in ["claude", "claude-cage"] {
        sandbox.stand_in(
            program,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' '{program}' \"$@\" >'{}'\n",
                reports.path().join("ran").display()
            ),
        );
    }
    (sandbox, reports)
}

/// Runs `launch` with `words` on a terminal and returns the program that ran, followed by what it
/// was given besides the hook set.
fn launched(words: &[&str]) -> Vec<String> {
    let (sandbox, reports) = recording_stand_ins();
    let terminal = Terminal::new(SIZE);
    let mut command = vec!["launch", "--name", "located"];
    command.extend_from_slice(words);

    let status = sandbox.start(&terminal, command).wait();

    assert_eq!(status.code(), Some(0));
    read(&reports.path().join("ran"))
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn launch_runs_the_cage_program_unless_told_otherwise() {
    assert_eq!(launched(&[]), ["claude-cage", "--"]);
    assert_eq!(launched(&["--cage"]), ["claude-cage", "--"]);
    assert_eq!(launched(&["--host"]), ["claude"]);
}

#[test]
fn launch_gives_the_program_the_arguments_from_the_first_word_that_is_not_its_option() {
    assert_eq!(
        launched(&["--resume", "x"]),
        ["claude-cage", "--resume", "x", "--"]
    );
    assert_eq!(
        launched(&["--host", "-c", "fix it"]),
        ["claude", "-c", "fix it"]
    );
    assert_eq!(launched(&["--hots"]), ["claude-cage", "--hots", "--"]);
    assert_eq!(
        launched(&["--host", "foo", "--name", "x"]),
        ["claude", "foo", "--name", "x"]
    );
    assert_eq!(
        launched(&["foo", "--", "bar"]),
        ["claude-cage", "foo", "--", "bar"]
    );
}

/// For the program of each location: its process id, and the program pid it was given, or `unset`.
fn program_pids() -> Vec<(String, String, String)> {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let mut pids = Vec::new();
    for (program, option) in [("claude", "--host"), ("claude-cage", "--cage")] {
        let report = reports.path().join(program);
        sandbox.stand_in(
            program,
            &format!(
                "#!/bin/sh\nprintf '%s %s' $$ \"${{CLAUDE_SESSION_BOARD_PROGRAM_PID-unset}}\" >'{}'\n",
                report.display()
            ),
        );
        let terminal = Terminal::new(SIZE);

        let status = sandbox
            .start(&terminal, ["launch", "--name", "marked", option])
            .wait();

        assert_eq!(status.code(), Some(0));
        let report = read(&report);
        let (own, given) = report.split_once(' ').expect("two words");
        pids.push((program.to_owned(), own.to_owned(), given.to_owned()));
    }
    pids
}

#[test]
fn launch_gives_the_program_its_process_id_on_the_host_and_in_a_cage() {
    let pids = program_pids();

    assert_eq!(pids.len(), 2);
    for (program, own, given) in pids {
        assert_eq!(given, own, "{program}");
    }
}

#[test]
fn a_claude_launched_without_the_hook_set_is_given_the_board_instruction_and_a_claude_it_starts_is_not()
 {
    let sandbox = Sandbox::new();
    sandbox.choose_hook_set("none");
    let reports = report_dir();
    let nested_dir = reports.path().join("started-by-the-program");
    fs::create_dir(&nested_dir).expect("a directory for the nested claude");
    let hook = |report: &str| {
        format!(
            "printf '%s' '{{\"session_id\": \"s1\"}}' | '{}' instruction >'{}'\n",
            env!("CARGO_BIN_EXE_session-board"),
            reports.path().join(report).display()
        )
    };
    let nested = nested_dir.join("claude");
    fs::write(&nested, format!("#!/bin/sh\n{}", hook("nested"))).expect("the nested claude");
    fs::set_permissions(&nested, fs::Permissions::from_mode(0o755)).expect("it is runnable");
    sandbox.stand_in_as_given(
        "claude",
        &format!("#!/bin/sh\n{}'{}'\n", hook("main"), nested.display()),
    );
    let terminal = Terminal::new(SIZE);

    let status = sandbox
        .start(&terminal, ["launch", "--name", "instructed", "--host"])
        .wait();

    assert_eq!(status.code(), Some(0));
    let main = read(&reports.path().join("main"));
    assert!(
        main.contains(r#""additionalContext":"Session board:"#),
        "{main}"
    );
    assert!(main.contains("This session's id is `s1`"), "{main}");
    assert_eq!(read(&reports.path().join("nested")), "");
}

#[test]
fn a_leading_double_hyphen_ends_the_options_of_launch() {
    assert_eq!(launched(&["--", "host"]), ["claude-cage", "host", "--"]);
    assert_eq!(launched(&["--", "--help"]), ["claude-cage", "--help", "--"]);
}

#[test]
fn launch_names_the_session_before_a_double_hyphen_and_not_after_it() {
    let (sandbox, reports) = recording_stand_ins();
    sandbox.stand_in(
        "claude-cage",
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >'{}'\nprintf READY\nhead -c 1 >/dev/null\n",
            reports.path().join("ran").display()
        ),
    );
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, ["launch", "--name", "x", "--", "--name", "y"]);
    terminal.wait_for(b"READY");

    assert!(sandbox.socket_path("x").exists());
    assert!(!sandbox.socket_path("y").exists());
    terminal.write(b"\r");
    assert_eq!(launcher.wait().code(), Some(0));
    assert_eq!(read(&reports.path().join("ran")), "--name\ny\n--\n");
}
