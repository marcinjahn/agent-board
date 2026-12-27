//! `launch-shell` started without a terminal, with stand-in programs in place of a shell.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::num::NonZeroU16;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use board_core::config::SESSION_KEY_VARIABLE;
use board_core::procfs;
use board_session_host::Size;
use board_session_host::error_file::{self, Outcome};
use board_session_host::protocol::{Message, Role, SessionKind};
use board_session_host::shell_record::{self, AttachedRole, HowEnded, ShellRecord};
use board_session_host::socket_dir::SessionName;
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use tempfile::TempDir;

use crate::pty::{
    PATIENCE, Peer, Running, Sandbox, Terminal, kind_listed, launch_args, path_arg, report_dir,
    wait_for_line, wait_until,
};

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
/// Ignores SIGTERM, as an interactive shell does.
const IGNORES_SIGTERM: &str = "#!/bin/sh\n\
    trap '' TERM\n\
    echo READY >\"$1/state\"\n\
    read -r line\n";
/// The rows [`ASKS_ITS_TERMINAL`] prints before its first prompt.
const ROWS_BEFORE_A_PROMPT: usize = 40;
/// Asks its terminal for its primary device attributes before each prompt and goes on only with
/// the answer, which it adds to `answers` without the escape character. It is ready at its first
/// prompt. After the line `later` it waits for the file `left` before it asks again.
const ASKS_ITS_TERMINAL: &str = "#!/bin/sh\n\
    stty -icanon -echo min 1\n\
    i=1\n\
    while [ \"$i\" -le 40 ]; do echo \"row $i.\"; i=$((i + 1)); done\n\
    n=1\n\
    while [ -d \"$1\" ]; do\n\
      printf '\\033[c'\n\
      { dd bs=1 count=7 2>/dev/null | tr -d '\\033'; echo; } >>\"$1/answers\"\n\
      printf 'prompt %s>' \"$n\"\n\
      echo READY >\"$1/state\"\n\
      echo \"$n\" >>\"$1/prompts\"\n\
      read -r line || exit 1\n\
      echo \" read $line\"\n\
      if [ \"$line\" = later ]; then\n\
        while [ -d \"$1\" ] && [ ! -e \"$1/left\" ]; do sleep 0.02; done\n\
      fi\n\
      n=$((n + 1))\n\
    done\n";
/// Clearly less than a program is given to end before it is killed.
const WELL_WITHIN_THE_GRACE_TIME: Duration = Duration::from_secs(5);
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

fn session_name() -> SessionName {
    NAME.parse().expect("a session name")
}

/// The record of session [`NAME`].
fn record(sandbox: &Sandbox) -> ShellRecord {
    shell_record::read(&sandbox.socket_directory(), &session_name())
        .expect("the record is read")
        .expect("the shell has a record")
}

fn how_ended(sandbox: &Sandbox) -> HowEnded {
    record(sandbox).end.expect("the record has an end").how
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
fn a_shell_that_asks_its_terminal_gets_one_answer_with_and_without_a_viewer_until_it_is_ended() {
    const QUERY: &[u8] = b"\x1b[c";
    const VIEWERS_ANSWER: &[u8] = b"\x1b[?62;c";
    let sandbox = Sandbox::new();
    let mut shell = launch_stand_in(&sandbox, ASKS_ITS_TERMINAL, &[]);

    let mut desktop = Peer::connect(&sandbox, NAME, Role::DesktopViewer);
    desktop.send(Message::ViewerSize(SIZE));
    desktop.wait_for(
        |message| matches!(message, Message::Responder { responder: true }),
        PATIENCE,
    );
    desktop.send_input(b"one\n");
    desktop.wait_for_output(QUERY);
    desktop.send_input(VIEWERS_ANSWER);
    desktop.wait_for_output(b"prompt 2>");
    desktop.send_input(b"later\n");
    desktop.wait_for_output(b"read later");
    desktop.close();
    wait_until(
        || {
            Peer::connect(&sandbox, NAME, Role::Listing)
                .info()
                .viewers
                .is_empty()
        },
        PATIENCE,
        "the desktop viewer to have left",
    );
    fs::write(shell.reports.path().join("left"), "").expect("the file is written");
    wait_for_line(&shell.reports.path().join("prompts"), "3");
    let mut server = Peer::connect(&sandbox, NAME, Role::Server);
    server.join();
    let snapshot = server.wait_for_output(END_OF_SNAPSHOT);

    assert_eq!(kind_listed(&sandbox, NAME), "shell");
    assert_succeeded(&run(&sandbox, &["kill", NAME]));
    assert_eq!(shell.host.wait().code(), Some(129));

    assert_eq!(shell.report("answers"), "[?1;2c\n[?62;c\n[?1;2c\n");
    // An answer too many would be read as the start of the next line.
    let printed: Vec<String> = (1..=ROWS_BEFORE_A_PROMPT)
        .map(|number| format!("row {number}."))
        .chain(["prompt 1> read one", "prompt 2> read later", "prompt 3>"].map(str::to_owned))
        .collect();
    let shown = rows_shown_after(&snapshot);
    assert_eq!(shown[..printed.len()], printed);
    let record = record(&sandbox);
    let attached: Vec<_> = record
        .attachments
        .iter()
        .map(|attachment| (attachment.role, attachment.left.is_some()))
        .collect();
    assert_eq!(
        attached,
        [
            (AttachedRole::DesktopViewer, true),
            (AttachedRole::BoardServer, true),
        ]
    );
    assert_eq!(
        record.end.expect("an end").how,
        HowEnded::Signal(Signal::HUP.as_raw())
    );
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
    assert_eq!(row.split_whitespace().nth(1), Some("shell"), "{row}");
    assert!(row.contains("100x30"), "{row}");
}

/// That the session host `host` says it is `session_host_pids[0]`, and is the parent of the program
/// of session `name`.
#[track_caller]
fn assert_program_is_a_direct_child(sandbox: &Sandbox, name: &str, host: &Running) {
    let info = Peer::connect(sandbox, name, Role::Listing).info();
    let host = u32::try_from(host.pid().as_raw_nonzero().get()).expect("a process id");
    assert_eq!(info.session_host_pids.first(), Some(&host), "{name}");
    assert_eq!(procfs::parent(info.program_pid), Some(host), "{name}");
}

#[test]
fn the_program_of_either_kind_is_a_direct_child_of_its_session_host_in_the_process_tree() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", "#!/bin/sh\nprintf READY\nread -r line\n");
    let terminal = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&terminal, launch_args("api", &[]));
    terminal.wait_for(b"READY");
    let mut shell = launch_shell(&sandbox, &[]);

    assert_program_is_a_direct_child(&sandbox, "api", &launcher);
    assert_program_is_a_direct_child(&sandbox, NAME, &shell.host);

    terminal.write(b"\r");
    assert_eq!(launcher.wait().code(), Some(0));
    assert_succeeded(&run(&sandbox, &["kill", NAME]));
    shell.host.wait();
}

#[test]
fn kill_ends_a_shell() {
    let sandbox = Sandbox::new();
    let mut shell = launch_shell(&sandbox, &[]);

    let output = run(&sandbox, &["kill", NAME]);

    assert_succeeded(&output);
    assert_eq!(shell.host.wait().code(), Some(129));
    assert!(!sandbox.socket_path(NAME).exists());
}

#[test]
fn kill_ends_a_shell_that_ignores_sigterm_without_waiting_for_the_grace_time() {
    for args in [&["kill", NAME][..], &["kill", "--force", NAME]] {
        let sandbox = Sandbox::new();
        let mut shell = launch_stand_in(&sandbox, IGNORES_SIGTERM, &[]);
        let asked = Instant::now();

        let output = run(&sandbox, args);

        assert!(asked.elapsed() < WELL_WITHIN_THE_GRACE_TIME, "{args:?}");
        assert_succeeded(&output);
        assert_eq!(shell.host.wait().code(), Some(129));
        assert_eq!(how_ended(&sandbox), HowEnded::Signal(Signal::HUP.as_raw()));
    }
}

/// A process that a stand-in left running, killed when this is dropped.
struct Job(Pid);

impl Job {
    /// The job whose process id the stand-in wrote to `path`.
    fn reported_in(path: &Path) -> Self {
        let pid = fs::read_to_string(path).expect("the job is reported");
        let pid = pid.trim().parse().expect("a process id");
        Self(Pid::from_raw(pid).expect("a process id"))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = kill_process(self.0, Signal::KILL);
    }
}

#[test]
fn a_background_job_outlives_the_shell_that_kill_ends() {
    let sandbox = Sandbox::new();
    let mut shell = launch_stand_in(
        &sandbox,
        "#!/bin/sh\n\
         set -m\n\
         sleep 60 &\n\
         echo $! >\"$1/job\"\n\
         echo READY >\"$1/state\"\n\
         read -r line\n",
        &[],
    );
    let job = Job::reported_in(&shell.reports.path().join("job"));

    let output = run(&sandbox, &["kill", NAME]);

    assert_succeeded(&output);
    shell.host.wait();
    assert!(test_kill_process(job.0).is_ok());
}

#[test]
fn a_session_host_that_is_told_to_end_ends_its_shell_first() {
    let sandbox = Sandbox::new();
    let mut shell = launch_stand_in(&sandbox, IGNORES_SIGTERM, &[]);

    shell.host.signal(Signal::TERM);

    assert_eq!(shell.host.wait().code(), Some(143));
    assert_eq!(how_ended(&sandbox), HowEnded::HostToldToEnd);
    assert!(!sandbox.socket_path(NAME).exists());
}

#[test]
fn the_record_of_a_shell_tells_who_attached_and_how_it_ended() {
    let sandbox = Sandbox::new();
    let mut shell = launch_shell(&sandbox, &[]);
    let mut desktop = Peer::connect(&sandbox, NAME, Role::DesktopViewer);
    desktop.wait_for_output(b"READY");
    desktop.close();
    wait_until(
        || record(&sandbox).attachments[0].left.is_some(),
        PATIENCE,
        "the desktop viewer to have left",
    );
    let mut server = Peer::connect(&sandbox, NAME, Role::Server);
    server.join();
    server.wait_for_output(b"READY");
    let while_attached = record(&sandbox);

    server.send_input(b"a line\r");
    assert_eq!(shell.host.wait().code(), Some(7));

    assert_eq!(while_attached.end, None);
    assert_eq!(while_attached.attachments[1].left, None);
    let ended = record(&sandbox);
    let attached: Vec<_> = ended
        .attachments
        .iter()
        .map(|attachment| (attachment.role, attachment.pid, attachment.left.is_some()))
        .collect();
    let this_process = Some(std::process::id());
    assert_eq!(
        attached,
        [
            (AttachedRole::DesktopViewer, this_process, true),
            (AttachedRole::BoardServer, this_process, true),
        ]
    );
    assert_eq!(ended.end.expect("an end").how, HowEnded::ExitCode(7));
}

#[test]
fn nothing_typed_shown_or_titled_in_a_shell_is_in_any_file_it_leaves() {
    let sandbox = Sandbox::new();
    let mut shell = launch_stand_in(
        &sandbox,
        "#!/bin/sh\n\
         printf '\\033]0;marked-title\\007marked-output\\n'\n\
         echo READY >\"$1/state\"\n\
         read -r line\n\
         echo \"read $line\"\n\
         exit 5\n",
        &[],
    );
    let mut viewer = Peer::connect(&sandbox, NAME, Role::DesktopViewer);
    viewer.wait_for_output(b"marked-output");
    viewer.send_input(b"marked-input\r");
    viewer.wait_for_output(b"read marked-input");
    assert_eq!(shell.host.wait().code(), Some(5));

    let report = error_file::read(&sandbox.socket_directory(), &session_name())
        .expect("the report is read")
        .expect("the shell left a report");
    assert_eq!(
        report.outcome,
        Outcome::Ended {
            exit_code: 5,
            output: String::new(),
        }
    );
    assert_eq!(how_ended(&sandbox), HowEnded::ExitCode(5));
    for entry in fs::read_dir(sandbox.socket_dir()).expect("the directory is listed") {
        let path = entry.expect("an entry").path();
        let content = fs::read(&path).expect("the file is read");
        let content = String::from_utf8_lossy(&content);
        assert!(
            !content.contains("marked-"),
            "{}: {content}",
            path.display()
        );
    }
}

#[test]
fn kill_with_force_ends_a_shell_whose_session_host_is_silent() {
    let sandbox = Sandbox::new();
    let mut shell = launch_shell(&sandbox, &[]);
    shell.host.signal(Signal::STOP);

    let output = run(&sandbox, &["kill", "--force", NAME]);

    assert_succeeded(&output);
    assert_eq!(shell.host.wait().code(), Some(143));
}

#[test]
fn a_shell_whose_background_job_goes_on_printing_is_ended_by_kill() {
    let sandbox = Sandbox::new();
    let mut shell = launch_stand_in(
        &sandbox,
        "#!/bin/sh\n\
         set -m\n\
         while [ -d \"$1\" ]; do echo printed; sleep 0.05; done &\n\
         echo $! >\"$1/job\"\n\
         echo READY >\"$1/state\"\n\
         read -r line\n",
        &[],
    );
    let job = Job::reported_in(&shell.reports.path().join("job"));
    let asked = Instant::now();

    let output = run(&sandbox, &["kill", NAME]);

    assert_succeeded(&output);
    assert!(asked.elapsed() < WELL_WITHIN_THE_GRACE_TIME);
    assert_eq!(shell.host.wait().code(), Some(129));
    assert!(test_kill_process(job.0).is_ok());
}
