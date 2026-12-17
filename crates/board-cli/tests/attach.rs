#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod pty;

use std::fs;
use std::path::Path;
use std::process::Output;
use std::thread;
use std::time::Instant;

use board_session_host::Size;
use jiff::Timestamp;
use rustix::process::Signal;
use serde_json::Value;
use tempfile::TempDir;

use pty::{PATIENCE, POLL, Running, Sandbox, Terminal, assert_same_settings};

const LAUNCH_SIZE: Size = Size { cols: 80, rows: 24 };
const ATTACH_SIZE: Size = Size {
    cols: 100,
    rows: 30,
};
const MODES_ON: &[&[u8]] = &[
    b"\x1b[?1049h",
    b"\x1b[?2004h",
    b"\x1b[?1000h",
    b"\x1b[?1006h",
    b"\x1b[>1u",
];
const MODES_OFF: &[&[u8]] = &[
    b"\x1b[?1000l",
    b"\x1b[?1006l",
    b"\x1b[?2004l",
    b"\x1b[<1u",
    b"\x1b[?1049l",
];

/// Switches on five terminal modes, records every size the program is told about and every line
/// typed at it in the directory given as its first argument, and exits 5 when it reads `quit`.
/// The terminal stays cooked, so input arrives in lines.
const RECORDING_PROGRAM: &str = "#!/bin/sh\n\
    trap 'stty size >>\"$1/sizes\"' WINCH\n\
    ( while IFS= read -r line; do\n\
        printf '%s\\n' \"$line\" >>\"$1/input\"\n\
        [ \"$line\" = quit ] && touch \"$1/quit\"\n\
      done ) </dev/tty &\n\
    printf '\\033[?1049h\\033[?2004h\\033[?1000h\\033[?1006h\\033[>1u'\n\
    printf READY\n\
    while [ ! -e \"$1/quit\" ]; do sleep 0.05; done\n\
    exit 5\n";

fn launch_args<'a>(name: &'a str, program_args: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["launch", "--name", name, "host"];
    args.extend_from_slice(program_args);
    args
}

fn report_dir() -> TempDir {
    TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a report directory")
}

fn path_arg(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

/// Waits until the file at `path` holds a line equal to `line`.
fn wait_for_line(path: &Path, line: &str) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let content = fs::read_to_string(path).unwrap_or_default();
        if content.lines().any(|candidate| candidate == line) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{} never held the line {line:?}; it holds {content:?}",
            path.display()
        );
        thread::sleep(POLL);
    }
}

fn wait_for_file(path: &Path) {
    let deadline = Instant::now() + PATIENCE;
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "{} never appeared",
            path.display()
        );
        thread::sleep(POLL);
    }
}

fn refusal_line(name: &str) -> String {
    format!("session-board: attach: session {name} already has a desktop viewer\r\n")
}

/// The output of a terminal without the refusals of the attempts that came before the join.
fn without_refusals<'a>(mut output: &'a [u8], name: &str) -> &'a [u8] {
    let refusal = refusal_line(name);
    while let Some(rest) = output.strip_prefix(refusal.as_bytes()) {
        output = rest;
    }
    output
}

/// Waits until `terminal` has shown every sequence, and returns what it showed.
fn wait_for_all(terminal: &Terminal, sequences: &[&[u8]]) -> Vec<u8> {
    for sequence in sequences {
        terminal.wait_for(sequence);
    }
    terminal.output()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn assert_refused(output: &Output, message: &str) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("session-board: {message}\n")
    );
    assert!(output.stdout.is_empty(), "{output:?}");
}

/// Starts the recording program on a launching terminal of `LAUNCH_SIZE` and returns once it is
/// running.
fn launch_recording_program(sandbox: &Sandbox, name: &str, reports: &Path) -> (Terminal, Running) {
    sandbox.stand_in("claude", RECORDING_PROGRAM);
    let terminal = Terminal::new(LAUNCH_SIZE);
    let launcher = sandbox.start(&terminal, launch_args(name, &[path_arg(reports)]));
    terminal.wait_for(b"READY");
    (terminal, launcher)
}

/// Ends the recording program through the desktop viewer and waits for both processes.
fn end_session(viewer: &Terminal, mut attach: Running, mut launcher: Running) {
    viewer.write(b"quit\r");
    assert_eq!(attach.wait().code(), Some(5));
    assert_eq!(launcher.wait().code(), Some(5));
}

#[test]
fn a_hang_up_leaves_the_session_running_and_draining() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         printf READY\n\
         while [ ! -e \"$1/go\" ]; do sleep 0.05; done\n\
         head -c 4194304 /dev/zero\n\
         touch \"$1/drained\"\n\
         while [ ! -e \"$1/stop\" ]; do sleep 0.05; done\n",
    );
    let mut terminal = Terminal::new(LAUNCH_SIZE);
    let mut launcher = sandbox.start(
        &terminal,
        launch_args("drained", &[path_arg(reports.path())]),
    );
    terminal.wait_for(b"READY");

    terminal.hang_up();
    fs::write(reports.path().join("go"), "").expect("the go file");
    wait_for_file(&reports.path().join("drained"));

    assert!(launcher.try_wait().is_none(), "the launcher runs on");
    assert!(sandbox.socket_path("drained").exists());
    fs::write(reports.path().join("stop"), "").expect("the stop file");
    assert_eq!(launcher.wait().code(), Some(0));
}

#[test]
fn attach_rejoins_with_the_modes_replayed_and_its_size_applied() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, launcher) = launch_recording_program(&sandbox, "rejoined", reports.path());
    launching.hang_up();
    let attaching = Terminal::new(ATTACH_SIZE);

    let attach = sandbox.attach_when_headless(&attaching, "rejoined");

    let output = wait_for_all(&attaching, MODES_ON);
    let joined = without_refusals(&output, "rejoined");
    let replay = &joined[..MODES_ON.concat().len()];
    for mode in MODES_ON {
        assert!(contains(replay, mode), "{}", joined.escape_ascii());
    }
    wait_for_line(&reports.path().join("sizes"), "30 100");
    attaching.write(b"hello\r");
    wait_for_line(&reports.path().join("input"), "hello");
    end_session(&attaching, attach, launcher);
}

#[test]
fn attach_leaves_with_the_programs_exit_status_and_restores_its_terminal() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, mut launcher) =
        launch_recording_program(&sandbox, "leaving", reports.path());
    launching.hang_up();
    let attaching = Terminal::new(ATTACH_SIZE);
    let before = attaching.termios();
    let mut attach = sandbox.attach_when_headless(&attaching, "leaving");
    wait_for_all(&attaching, MODES_ON);

    attaching.write(b"quit\r");
    let attach_status = attach.wait();
    let launcher_status = launcher.wait();

    assert_eq!(attach_status.code(), Some(5));
    assert_eq!(launcher_status.code(), Some(5));
    assert_same_settings(&before, &attaching.termios());
    let output = wait_for_all(&attaching, MODES_OFF);
    let resets = &output[output.len() - MODES_OFF.concat().len()..];
    for reset in MODES_OFF {
        assert!(contains(resets, reset), "{}", output.escape_ascii());
    }
}

#[test]
fn attach_at_the_same_size_nudges_the_program_to_redraw() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, launcher) = launch_recording_program(&sandbox, "nudged", reports.path());
    launching.hang_up();
    let attaching = Terminal::new(LAUNCH_SIZE);

    let attach = sandbox.attach_when_headless(&attaching, "nudged");

    let sizes = reports.path().join("sizes");
    wait_for_line(&sizes, "24 80");
    assert_eq!(
        fs::read_to_string(&sizes).expect("the sizes"),
        "24 79\n24 80\n"
    );
    end_session(&attaching, attach, launcher);
}

#[test]
fn a_second_desktop_viewer_is_refused() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch_recording_program(&sandbox, "taken", reports.path());
    let second = Terminal::new(ATTACH_SIZE);
    let before = second.termios();

    let status = sandbox.start(&second, ["attach", "taken"]).wait();

    assert_eq!(status.code(), Some(1));
    second.wait_for(refusal_line("taken").as_bytes());
    assert_same_settings(&before, &second.termios());
    assert!(launcher.try_wait().is_none(), "the session runs on");
    launching.write(b"still here\r");
    wait_for_line(&reports.path().join("input"), "still here");
    launching.write(b"quit\r");
    assert_eq!(launcher.wait().code(), Some(5));
}

#[test]
fn attach_refuses_an_unknown_session_and_inside_a_cage() {
    let sandbox = Sandbox::new();
    let terminal = Terminal::new(ATTACH_SIZE);

    let unknown = sandbox.start(&terminal, ["attach", "nowhere"]).wait();
    let caged = sandbox
        .command(["attach", "nowhere"])
        .env("AGENT_CAGE", "1")
        .output()
        .expect("attach runs");

    assert_eq!(unknown.code(), Some(1));
    terminal.wait_for(b"session-board: attach: there is no session named nowhere\r\n");
    assert_refused(
        &caged,
        "attach runs on the host, not inside a cage: a cage cannot reach the sessions' control \
         sockets; run it in a terminal on the host",
    );
}

#[test]
fn resize_changes_the_session_size_and_restores_it() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (_launching, mut launcher) = launch_recording_program(&sandbox, "resized", reports.path());
    let sizes = reports.path().join("sizes");

    assert_eq!(resize(&sandbox, "resized", "narrower"), "79x24\n");
    wait_for_line(&sizes, "24 79");
    assert_eq!(resize(&sandbox, "resized", "restore"), "80x24\n");
    assert_eq!(resize(&sandbox, "resized", "phone"), "46x30\n");
    wait_for_line(&sizes, "30 46");
    assert_eq!(resize(&sandbox, "resized", "restore"), "80x24\n");

    launcher.signal(Signal::TERM);
    assert_eq!(launcher.wait().code(), Some(143));
}

fn resize(sandbox: &Sandbox, name: &str, change: &str) -> String {
    let output = sandbox
        .command(["resize", name, change])
        .output()
        .expect("resize runs");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8")
}

#[test]
fn a_recording_holds_the_exact_output_with_sizes_and_times() {
    const FIRST: &[u8] = b"first \x1b[1mbold\x1b[0m\n";
    const SECOND: &[u8] = b"second \x1b[7mpart\x1b[0m\n";
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let recording = reports.path().join("rec");
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         stty raw -echo\n\
         printf 'first \\033[1mbold\\033[0m\\n'\n\
         while [ ! -e \"$1/go\" ]; do sleep 0.05; done\n\
         printf 'second \\033[7mpart\\033[0m\\n'\n\
         exit 3\n",
    );
    let terminal = Terminal::new(LAUNCH_SIZE);
    let mut launcher = sandbox.start(
        &terminal,
        [
            "launch",
            "--name",
            "recorded",
            "--record",
            path_arg(&recording),
            "host",
            path_arg(reports.path()),
        ],
    );
    terminal.wait_for(FIRST);

    assert_eq!(resize(&sandbox, "recorded", "narrower"), "79x24\n");
    fs::write(reports.path().join("go"), "").expect("the go file");
    let status = launcher.wait();

    assert_eq!(status.code(), Some(3));
    let output = fs::read(recording.join("output.bin")).expect("the recorded output");
    assert_eq!(output, [FIRST, SECOND].concat());
    let events = fs::read_to_string(recording.join("events.jsonl")).expect("the events");
    let events: Vec<Value> = events
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect();
    let first_length = FIRST.len() as u64;
    let total_length = (FIRST.len() + SECOND.len()) as u64;
    let [start, .., end] = events.as_slice() else {
        panic!("a recording holds a start and an end: {events:?}");
    };
    assert_eq!(start["event"], "start");
    assert_eq!(
        (start["cols"].as_u64(), start["rows"].as_u64()),
        (Some(80), Some(24))
    );
    assert_eq!(start["offset"], 0);
    assert_eq!(end["event"], "end");
    assert_eq!(end["exit_code"], 3);
    assert_eq!(end["offset"], total_length);
    let size = events
        .iter()
        .find(|event| event["event"] == "size")
        .expect("a size event");
    assert_eq!(
        (size["cols"].as_u64(), size["rows"].as_u64()),
        (Some(79), Some(24))
    );
    assert_eq!(size["offset"], first_length);
    let times: Vec<Timestamp> = events
        .iter()
        .map(|event| {
            event["time"]
                .as_str()
                .expect("a time")
                .parse()
                .expect("a timestamp")
        })
        .collect();
    assert!(times.is_sorted(), "{times:?}");
}
