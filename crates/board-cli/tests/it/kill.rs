//! `kill` run against real session hosts: the program is ended and the session goes the way it
//! does when the program exits by itself, for the launching terminal, every viewer and the control
//! socket.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;
use std::process::{Child, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use board_session_host::Size;
use board_session_host::end::{EndTimings, Ended, end_session};
use board_session_host::protocol::{Message, Role};
use board_session_host::socket_dir::SessionName;
use rustix::process::{Pid, Signal, kill_process};
use rustix::termios::Termios;
use tempfile::TempDir;

use crate::pty::{
    PATIENCE, POLL, Peer, Running, Sandbox, Terminal, assert_same_settings, launch_args, path_arg,
    report_dir, wait_until,
};

const SIZE: Size = Size { cols: 80, rows: 24 };
const BRACKETED_PASTE_OFF: &[u8] = b"\x1b[?2004l";
const NO_SESSIONS: &str = "no controllable sessions are running\n";
/// What the real grace period of ending is, and so how long the command may take at most: the
/// grace period, the wait after the forced stage and some time to start and report.
const COMMAND_PATIENCE: Duration = Duration::from_secs(30);

/// Writes its process ID into the directory given as its first argument, turns bracketed paste on
/// and prints `READY`. A trap is given as the argument and set before all that, so a program that
/// said it is ready already handles the signals a test sends it.
macro_rules! announce {
    ($($trap:literal)?) => {
        concat!(
            "#!/bin/sh\n",
            $($trap, "\n",)?
            "echo $$ >\"$1/pid\"\nprintf '\\033[?2004hREADY'\n"
        )
    };
}

/// Ends on SIGTERM; its process ID is the one of the `sleep` it becomes.
const ENDS_ON_TERM: &str = concat!(announce!(), "exec sleep 300\n");
/// Ignores SIGTERM, so only the forced stage ends it.
const IGNORES_TERM: &str = concat!(announce!("trap '' TERM"), "while :; do sleep 0.05; done\n");
/// Ends on SIGTERM only after a second, so two callers both find it still running.
const SLOW_TO_END: &str = concat!(
    announce!("trap 'sleep 1; exit 143' TERM"),
    "while :; do sleep 0.05; done\n"
);
/// Exits 0 once a file `go` appears in the directory it is given, and leaves a background job
/// printing for three seconds: the program has gone, and the session has not finished. The job
/// ignores the hangup that the program's exit sends to its terminal's foreground processes.
const EXITS_LEAVING_OUTPUT: &str = concat!(
    announce!("trap '' HUP"),
    "while [ ! -e \"$1/go\" ]; do sleep 0.05; done\n\
     ( i=0; while [ $i -lt 60 ]; do printf .; sleep 0.05; i=$((i+1)); done ) &\n\
     exit 0\n"
);

/// A session on a launching terminal of its own, whose program has said `READY`.
struct Launched {
    terminal: Terminal,
    launcher: Running,
    reports: TempDir,
    settings: Termios,
}

fn launch(sandbox: &Sandbox, name: &str, program: &str) -> Launched {
    sandbox.stand_in("claude", program);
    let reports = report_dir();
    let terminal = Terminal::new(SIZE);
    let settings = terminal.termios();
    let launcher = sandbox.start(&terminal, launch_args(name, &[path_arg(reports.path())]));
    terminal.wait_for(b"READY");
    Launched {
        terminal,
        launcher,
        reports,
        settings,
    }
}

impl Launched {
    /// The process ID the program wrote down.
    fn program_pid(&self) -> Pid {
        let pid = fs::read_to_string(self.reports.path().join("pid")).expect("the program's pid");
        Pid::from_raw(pid.trim().parse().expect("a process ID")).expect("a process ID above 0")
    }

    /// Waits for the launcher, which exits with `status`, and checks that it left its terminal
    /// as it found it.
    fn assert_left_with(&mut self, status: i32) {
        assert_eq!(self.launcher.wait().code(), Some(status));
        assert_restored(&self.terminal, &self.settings);
    }
}

fn assert_restored(terminal: &Terminal, settings: &Termios) {
    assert_same_settings(settings, &terminal.termios());
    terminal.wait_for(BRACKETED_PASTE_OFF);
}

/// A `kill` command that has been started.
struct Kill(Child);

impl Kill {
    fn start(sandbox: &Sandbox, names: &[&str]) -> Self {
        let mut command = sandbox.command(["kill"]);
        command
            .args(names)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Self(command.spawn().expect("kill starts"))
    }

    /// Waits for the command to end, which it must do in time.
    fn finish(mut self) -> Output {
        let deadline = Instant::now() + COMMAND_PATIENCE;
        while self.0.try_wait().expect("kill's status").is_none() {
            if Instant::now() >= deadline {
                self.0
                    .kill()
                    .expect("a command that took too long is killed");
                panic!("kill did not end in {COMMAND_PATIENCE:?}");
            }
            thread::sleep(POLL);
        }
        self.0.wait_with_output().expect("kill's output")
    }
}

fn kill(sandbox: &Sandbox, names: &[&str]) -> Output {
    Kill::start(sandbox, names).finish()
}

fn assert_printed(output: &Output, lines: &[&str]) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}\n", lines.join("\n"))
    );
    assert!(output.stderr.is_empty(), "{output:?}");
}

fn ended(name: &str) -> String {
    format!("session {name} ended")
}

fn list(sandbox: &Sandbox) -> String {
    let output = sandbox.command(["list"]).output().expect("list runs");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8 on standard output")
}

fn wait_for_stop(pid: Pid) {
    let stat = format!("/proc/{}/stat", pid.as_raw_nonzero());
    wait_until(
        || {
            fs::read_to_string(&stat)
                .ok()
                .and_then(|stat| {
                    stat.rsplit_once(") ")
                        .map(|(_, rest)| rest.starts_with('T'))
                })
                .unwrap_or(false)
        },
        PATIENCE,
        "the program to be stopped",
    );
}

#[test]
fn kill_ends_a_session_without_viewers_as_an_ordinary_exit_does() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "plain", ENDS_ON_TERM);

    let output = kill(&sandbox, &["plain"]);

    assert_printed(&output, &[&ended("plain")]);
    session.assert_left_with(143);
    assert!(!sandbox.socket_path("plain").exists());
    assert_eq!(list(&sandbox), NO_SESSIONS);
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn kill_ends_the_viewers_of_a_session_with_the_programs_status() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "watched", ENDS_ON_TERM);
    let first = Terminal::new(SIZE);
    let second = Terminal::new(SIZE);
    let (first_settings, second_settings) = (first.termios(), second.termios());
    let mut first_attach = sandbox.attach(&first, "watched");
    let mut second_attach = sandbox.attach(&second, "watched");
    let mut browser = Peer::connect(&sandbox, "watched", Role::Server);
    browser.info();
    browser.join();

    let output = kill(&sandbox, &["watched"]);

    assert_printed(&output, &[&ended("watched")]);
    assert_eq!(first_attach.wait().code(), Some(143));
    assert_eq!(second_attach.wait().code(), Some(143));
    assert_restored(&first, &first_settings);
    assert_restored(&second, &second_settings);
    browser.wait_for(
        |message| *message == Message::Exit { exit_code: 143 },
        PATIENCE,
    );
    session.assert_left_with(143);
    assert!(!sandbox.socket_path("watched").exists());
}

#[test]
fn kill_leaves_no_error_file_for_a_session_named_after_its_directory() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", ENDS_ON_TERM);
    let reports = report_dir();
    let directory = report_dir();
    let working_dir = directory.path().join("kill-unnamed");
    fs::create_dir(&working_dir).expect("the working directory");
    let terminal = Terminal::new(SIZE);
    let mut command = sandbox.session_command(
        &terminal,
        [
            "launch",
            "--host",
            "--cwd",
            path_arg(&working_dir),
            "--",
            path_arg(reports.path()),
        ],
    );
    command.current_dir(directory.path());
    let mut launcher = Running::spawn(command);
    terminal.wait_for(b"READY");
    assert!(sandbox.socket_path("kill-unnamed").exists());

    let output = kill(&sandbox, &["kill-unnamed"]);

    assert_printed(&output, &[&ended("kill-unnamed")]);
    assert_eq!(launcher.wait().code(), Some(143));
    assert!(!sandbox.socket_path("kill-unnamed").exists());
    assert!(!sandbox.socket_dir().join("kill-unnamed.error").exists());
}

#[test]
fn ending_a_program_that_ignores_sigterm_kills_it_after_the_grace_period() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "stubborn", IGNORES_TERM);
    let name: SessionName = "stubborn".parse().expect("a session name");
    let timings = EndTimings {
        grace: Duration::from_millis(300),
        after_force: Duration::from_secs(5),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");

    let result = runtime.block_on(end_session(
        &sandbox.socket_directory(),
        &name,
        timings,
        None,
    ));

    assert_eq!(result.expect("the session ends"), Ended::ByForce);
    session.assert_left_with(137);
    assert!(!sandbox.socket_path("stubborn").exists());
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn kill_says_when_it_had_to_kill_the_program_after_the_grace_period() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "stubborn", IGNORES_TERM);

    let output = kill(&sandbox, &["stubborn"]);

    assert_printed(
        &output,
        &["session stubborn ended; it was killed after 10 seconds"],
    );
    session.assert_left_with(137);
    assert!(!sandbox.socket_path("stubborn").exists());
}

#[test]
fn kill_ends_a_stopped_program() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "stopped", ENDS_ON_TERM);
    let pid = session.program_pid();
    kill_process(pid, Signal::STOP).expect("the program is stopped");
    wait_for_stop(pid);

    let output = kill(&sandbox, &["stopped"]);

    assert_printed(&output, &[&ended("stopped")]);
    session.assert_left_with(143);
    assert!(!sandbox.socket_path("stopped").exists());
}

#[test]
fn two_kills_of_one_session_both_end_it() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "twice", SLOW_TO_END);

    let first = Kill::start(&sandbox, &["twice"]);
    let second = Kill::start(&sandbox, &["twice"]);

    assert_printed(&first.finish(), &[&ended("twice")]);
    assert_printed(&second.finish(), &[&ended("twice")]);
    session.assert_left_with(143);
    assert!(!sandbox.socket_path("twice").exists());
}

#[test]
fn kill_finds_a_session_whose_program_has_gone_already_ending() {
    let sandbox = Sandbox::new();
    let mut session = launch(&sandbox, "finishing", EXITS_LEAVING_OUTPUT);
    let pid = session.program_pid();
    fs::write(session.reports.path().join("go"), "").expect("the program is let go");
    wait_until(
        || !Path::new(&format!("/proc/{}", pid.as_raw_nonzero())).exists(),
        PATIENCE,
        "the program to have gone",
    );
    assert!(sandbox.socket_path("finishing").exists());

    let output = kill(&sandbox, &["finishing"]);

    assert_printed(&output, &[&ended("finishing")]);
    session.assert_left_with(0);
    assert!(!sandbox.socket_path("finishing").exists());
}

#[test]
fn kill_ends_several_sessions_and_reports_them_in_the_order_given() {
    let sandbox = Sandbox::new();
    let mut sessions: Vec<Launched> = ["gamma", "alpha", "beta"]
        .into_iter()
        .map(|name| launch(&sandbox, name, ENDS_ON_TERM))
        .collect();

    let output = kill(&sandbox, &["gamma", "alpha", "beta"]);

    assert_printed(&output, &[&ended("gamma"), &ended("alpha"), &ended("beta")]);
    for session in &mut sessions {
        session.assert_left_with(143);
    }
    assert_eq!(list(&sandbox), NO_SESSIONS);
    assert!(!sandbox.a_default_stand_in_ran());
}
