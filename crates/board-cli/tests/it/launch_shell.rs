//! `launch-shell` started without a terminal, with stand-in programs in place of a shell.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::num::NonZeroU16;
use std::process::{Output, Stdio};

use board_core::config::SESSION_KEY_VARIABLE;
use board_session_host::Size;
use board_session_host::protocol::{Role, SessionKind};
use rustix::process::Signal;
use tempfile::TempDir;

use crate::pty::{Peer, Running, Sandbox, path_arg, report_dir, wait_for_line};

const NAME: &str = "shell";
/// The size of a shell that no viewer has given another one.
const SIZE: Size = Size {
    cols: 100,
    rows: 30,
};
/// The program's process id, by its name and the one it had before.
const PROGRAM_PID_VARIABLES: [&str; 2] = [
    "CLAUDE_AGENT_BOARD_PROGRAM_PID",
    "CLAUDE_SESSION_BOARD_PROGRAM_PID",
];

/// Reports its environment and the size of its controlling terminal in the directory given as its
/// first argument, then exits 7 after one line of input.
const READS_A_LINE: &str = "#!/bin/sh\n\
    tr '\\0' '\\n' </proc/$$/environ >\"$1/environment\"\n\
    stty size </dev/tty >\"$1/size\"\n\
    echo READY\n\
    echo READY >\"$1/state\"\n\
    read -r line\n\
    echo \"read $line\"\n\
    exit 7\n";

/// The rows [`PRINTS_ROWS`] prints, which are many more than the terminal has.
const PRINTED_ROWS: usize = 300;
/// Prints `row 1.` to `row 300.` and `PRINTED`, and exits 0 after one line of input.
const PRINTS_ROWS: &str = "#!/bin/sh\n\
    i=1\n\
    while [ \"$i\" -le 300 ]; do echo \"row $i.\"; i=$((i + 1)); done\n\
    echo PRINTED\n\
    echo READY >\"$1/state\"\n\
    read -r line\n";
/// What ends a snapshot of a screen whose program is not inside a synchronized update.
const END_OF_SNAPSHOT: &[u8] = b"\x1b[?2026l";

/// A session host started by `launch-shell`, whose program has said that it is ready.
struct Shell {
    host: Running,
    reports: TempDir,
}

/// Starts [`READS_A_LINE`] as session [`NAME`], with `inherited` in the environment of the session
/// host.
fn launch_shell(sandbox: &Sandbox, inherited: &[(&str, &str)]) -> Shell {
    launch_stand_in(sandbox, READS_A_LINE, inherited)
}

/// Starts `script` as session [`NAME`], with standard streams that are no terminal and `inherited`
/// in the environment of the session host.
fn launch_stand_in(sandbox: &Sandbox, script: &str, inherited: &[(&str, &str)]) -> Shell {
    sandbox.stand_in("stand-in-shell", script);
    let reports = report_dir();
    let mut command = sandbox.command(["launch-shell", "--name", NAME, "--cwd"]);
    command
        .arg(sandbox.home())
        .args(["--", "stand-in-shell", path_arg(reports.path())])
        .envs(inherited.iter().copied())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let host = Running::spawn(command);
    wait_for_line(&reports.path().join("state"), "READY");
    Shell { host, reports }
}

impl Shell {
    fn report(&self, name: &str) -> String {
        fs::read_to_string(self.reports.path().join(name)).expect("a report of the program")
    }
}

fn run(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox.command(args).output().expect("the command runs")
}

fn assert_succeeded(output: &Output) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn a_shell_runs_on_a_terminal_of_its_own_until_its_program_exits() {
    let sandbox = Sandbox::new();
    let mut shell = launch_shell(&sandbox, &[]);
    let mut viewer = Peer::connect(&sandbox, NAME, Role::Server);
    let info = viewer.info();

    viewer.join();
    viewer.wait_for_output(b"READY");
    viewer.send_input(b"a line\r");
    viewer.wait_for_output(b"read a line");

    assert_eq!(shell.host.wait().code(), Some(7));
    assert_eq!(shell.report("size"), "30 100\n");
    assert_eq!(info.kind, SessionKind::Shell);
    assert_eq!(info.size, SIZE);
    assert!(info.viewers.is_empty(), "{:?}", info.viewers);
    assert!(!sandbox.socket_path(NAME).exists());
}

/// The text of every row a terminal of [`SIZE`] has, above its screen and on it, after it was
/// written `bytes`.
fn rows_shown_after(bytes: &[u8]) -> Vec<String> {
    let count = |count| NonZeroU16::new(count).expect("a terminal has rows and columns");
    let mut terminal = vt100::Parser::new(count(SIZE.rows), count(SIZE.cols), 2 * PRINTED_ROWS);
    terminal.process(bytes);
    let screen = terminal.screen_mut();
    let on_screen: Vec<String> = screen.rows(0, SIZE.cols).collect();
    (1..=screen.scrollback_len())
        .rev()
        .map(|offset| {
            screen.set_scrollback(offset);
            screen.rows(0, SIZE.cols).next().expect("a row")
        })
        .chain(on_screen)
        .collect()
}

#[test]
fn a_viewer_gets_the_rows_above_a_shells_screen_each_time_it_joins() {
    let sandbox = Sandbox::new();
    let mut shell = launch_stand_in(&sandbox, PRINTS_ROWS, &[]);
    // The session host has followed all of the output once it has passed it on.
    let mut watcher = Peer::connect(&sandbox, NAME, Role::Server);
    watcher.join();
    watcher.wait_for_output(b"PRINTED");
    let printed: Vec<String> = (1..=PRINTED_ROWS)
        .map(|number| format!("row {number}."))
        .chain(["PRINTED".to_owned()])
        .collect();

    for _ in 0..2 {
        let mut viewer = Peer::connect(&sandbox, NAME, Role::Server);
        viewer.join();
        let snapshot = viewer.wait_for_output(END_OF_SNAPSHOT);
        viewer.close();

        let shown = rows_shown_after(&snapshot);
        assert_eq!(shown[..printed.len()], printed);
        assert!(shown[printed.len()..].iter().all(String::is_empty));
    }

    watcher.send_input(b"done\r");
    assert_eq!(shell.host.wait().code(), Some(0));
}

#[test]
fn a_shell_gets_neither_a_session_key_nor_the_process_id_of_a_program() {
    let sandbox = Sandbox::new();
    let withheld = [
        SESSION_KEY_VARIABLE,
        PROGRAM_PID_VARIABLES[0],
        PROGRAM_PID_VARIABLES[1],
    ];
    let mut inherited = withheld.map(|variable| (variable, "inherited")).to_vec();
    inherited.push(("OTHER_VARIABLE", "inherited"));

    let shell = launch_shell(&sandbox, &inherited);

    let environment = shell.report("environment");
    let given: Vec<&str> = environment
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(variable, _)| variable)
        .collect();
    assert!(given.contains(&"OTHER_VARIABLE"), "{given:?}");
    for variable in withheld {
        assert!(!given.contains(&variable), "{variable} was given");
    }
}

#[test]
fn a_running_shell_is_listed() {
    let sandbox = Sandbox::new();
    let _shell = launch_shell(&sandbox, &[]);

    let output = run(&sandbox, &["list"]);

    assert_succeeded(&output);
    let listing = String::from_utf8_lossy(&output.stdout);
    let row = listing
        .lines()
        .find(|line| line.split_whitespace().next() == Some(NAME))
        .expect("a row for the shell");
    assert!(row.contains("100x30"), "{row}");
}

#[test]
fn kill_ends_a_shell() {
    let sandbox = Sandbox::new();
    let mut shell = launch_shell(&sandbox, &[]);

    let output = run(&sandbox, &["kill", NAME]);

    assert_succeeded(&output);
    assert_eq!(shell.host.wait().code(), Some(143));
    assert!(!sandbox.socket_path(NAME).exists());
}

#[test]
fn kill_with_force_ends_a_shell_whose_session_host_is_silent() {
    let sandbox = Sandbox::new();
    let mut shell = launch_shell(&sandbox, &[]);
    shell.host.signal(Signal::STOP);

    let output = run(&sandbox, &["kill", "--force", NAME]);

    assert_succeeded(&output);
    assert_eq!(shell.host.wait().code(), None);
}
