//! `launch --no-terminal`, with stand-in programs in place of `claude`.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::process::{Command, Stdio};

use board_session_host::Size;
use board_session_host::error_file::{self, Outcome};
use board_session_host::protocol::{Message, Role, SessionKind};
use rustix::process::Signal;
use tempfile::TempDir;

use crate::pty::{
    ANSWER_PREFIX, PATIENCE, Peer, Running, SCREEN_DRAWN, SCREEN_WORDS, Sandbox, Terminal,
    assert_refused, kind_listed, launch_args, path_arg, query_stand_in, report_dir,
    screen_stand_in, wait_for_line, wait_until,
};

const NAME: &str = "windowless";
/// The size of a session that no viewer has given another one.
const SIZE: Size = Size {
    cols: 100,
    rows: 30,
};
/// The session host's own answer to `ESC [ c`, `ESC [ ? 1 ; 2 c`, in hex.
const OWN_ANSWER_HEX: &str = "1b5b3f313b3263";

/// Reports its environment, its arguments and the size of its terminal in the directory given as
/// its first argument, then exits 7 after one line of input, which it reports too.
const READS_A_LINE: &str = "#!/bin/sh\n\
    tr '\\0' '\\n' </proc/$$/environ >\"$1/environment\"\n\
    printf '%s\\n' \"$@\" >\"$1/arguments\"\n\
    stty size </dev/tty >\"$1/size\"\n\
    echo READY >\"$1/state\"\n\
    read -r line\n\
    printf '%s\\n' \"$line\" >\"$1/input\"\n\
    exit 7\n";

/// The launcher of session [`NAME`] with `--no-terminal`, whose standard input and output are
/// `/dev/null`, for a program given `program_args`.
fn launcher(sandbox: &Sandbox, program_args: &[&str]) -> Command {
    let mut command = sandbox.command(["launch", "--no-terminal", "--name", NAME, "--host", "--"]);
    command
        .args(program_args)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// A session of [`READS_A_LINE`], which has said that it is ready.
struct Session {
    host: Running,
    reports: TempDir,
}

impl Session {
    /// Starts it with `further_args` behind its first argument and `inherited` in the environment
    /// of the launcher.
    fn start(sandbox: &Sandbox, further_args: &[&str], inherited: &[(&str, &str)]) -> Self {
        sandbox.stand_in("claude", READS_A_LINE);
        let reports = report_dir();
        let mut command = launcher(sandbox, &[path_arg(reports.path())]);
        command.args(further_args).envs(inherited.iter().copied());
        let host = Running::spawn(command);
        wait_for_line(&reports.path().join("state"), "READY");
        Self { host, reports }
    }

    fn report(&self, name: &str) -> String {
        fs::read_to_string(self.reports.path().join(name)).expect("a report of the program")
    }

    /// What the program has of the environment variable `name`.
    fn variable(&self, name: &str) -> Option<String> {
        self.report("environment").lines().find_map(|line| {
            let (variable, value) = line.split_once('=')?;
            (variable == name).then(|| value.to_owned())
        })
    }
}

/// Types `line` for the program as the board server does, without joining the session. The caller
/// keeps the connection until it has seen what the program made of the line.
#[must_use]
fn type_line(sandbox: &Sandbox, line: &str) -> Peer {
    let mut server = Peer::connect(sandbox, NAME, Role::Server);
    assert!(server.info().takes_deliveries);
    server.send(Message::Deliver {
        text: line.to_owned(),
    });
    server
}

#[test]
fn a_session_without_a_terminal_runs_until_its_program_exits_and_gives_its_exit_code() {
    let sandbox = Sandbox::new();
    let mut session = Session::start(&sandbox, &[], &[]);

    let info = Peer::connect(&sandbox, NAME, Role::Listing).info();
    assert_eq!(info.name, NAME);
    assert_eq!(info.kind, SessionKind::Claude);
    assert_eq!(info.size, SIZE);
    assert_eq!(info.size_owner, None);
    assert!(info.viewers.is_empty(), "{:?}", info.viewers);
    assert_eq!(kind_listed(&sandbox, NAME), "claude");
    assert_eq!(session.report("size"), "30 100\n");
    assert!(session.host.try_wait().is_none(), "it stays");

    let _server = type_line(&sandbox, "typed for it");

    assert_eq!(session.host.wait().code(), Some(7));
    assert_eq!(session.report("input"), "typed for it\n");
    assert!(!sandbox.socket_path(NAME).exists());
}

#[test]
fn a_session_without_a_terminal_is_told_of_a_terminal_whatever_the_launcher_inherited() {
    let sandbox = Sandbox::new();
    let session = Session::start(&sandbox, &[], &[("TERM", "dumb"), ("COLORTERM", "none")]);

    assert_eq!(session.variable("TERM").as_deref(), Some("xterm-256color"));
    assert_eq!(session.variable("COLORTERM").as_deref(), Some("truecolor"));
}

#[test]
fn a_session_in_a_terminal_keeps_the_terminal_variables_of_the_launcher() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READS_A_LINE);
    let reports = report_dir();
    let terminal = Terminal::new(SIZE);
    let mut command =
        sandbox.session_command(&terminal, launch_args(NAME, &[path_arg(reports.path())]));
    command.env("TERM", "dumb");
    let host = Running::spawn(command);
    wait_for_line(&reports.path().join("state"), "READY");
    let session = Session { host, reports };

    assert_eq!(session.variable("TERM").as_deref(), Some("dumb"));
    assert_eq!(session.variable("COLORTERM"), None);
}

#[test]
fn the_launcher_without_a_terminal_reads_and_writes_none_of_its_own_streams() {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READS_A_LINE);
    let reports = report_dir();
    let given = reports.path().join("given");
    let printed = reports.path().join("printed");
    fs::write(&given, "not for the program\n").expect("the input is written");
    let mut command = launcher(&sandbox, &[path_arg(reports.path())]);
    command
        .stdin(fs::File::open(&given).expect("the input opens"))
        .stdout(fs::File::create(&printed).expect("the output opens"));
    let mut host = Running::spawn(command);
    wait_for_line(&reports.path().join("state"), "READY");

    let _server = type_line(&sandbox, "for the program");

    assert_eq!(host.wait().code(), Some(7));
    let input = fs::read_to_string(reports.path().join("input")).expect("the program's input");
    assert_eq!(input, "for the program\n");
    assert_eq!(fs::read(&printed).expect("the output"), b"");
}

#[test]
fn a_viewer_that_attaches_later_sees_the_screen_and_owns_the_size() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let typed = reports.path().join("typed");
    sandbox.stand_in("claude", &screen_stand_in(&typed));
    let mut host = Running::spawn(launcher(&sandbox, &[]));
    wait_until(
        || Peer::try_connect(&sandbox, NAME, Role::Listing).is_ok(),
        PATIENCE,
        "the session host",
    );
    let mut watcher = Peer::connect(&sandbox, NAME, Role::Server);
    watcher.join();
    watcher.wait_for_output(SCREEN_DRAWN.as_bytes());
    watcher.close();

    let size = Size { cols: 90, rows: 25 };
    let terminal = Terminal::new(size);
    let _attached = sandbox.attach(&terminal, NAME);
    for (_, _, words) in SCREEN_WORDS {
        terminal.wait_for(words.as_bytes());
    }
    wait_until(
        || {
            let info = Peer::connect(&sandbox, NAME, Role::Listing).info();
            info.size == size && info.size_owner.is_some()
        },
        PATIENCE,
        "the viewer to own the size",
    );

    host.signal(Signal::TERM);
    assert_eq!(host.wait().code(), Some(143));
}

#[test]
fn a_program_without_a_terminal_that_asks_for_device_attributes_is_answered_once_a_query() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let answers = reports.path().join("answers");
    sandbox.stand_in("claude", &query_stand_in(&answers));
    let mut host = Running::spawn(launcher(&sandbox, &[]));
    let answer = format!("{ANSWER_PREFIX}{OWN_ANSWER_HEX}");
    wait_for_line(&answers, &answer);

    let _first = type_line(&sandbox, "again");
    wait_until(
        || fs::read_to_string(&answers).is_ok_and(|answers| answers.lines().count() == 2),
        PATIENCE,
        "the second answer",
    );
    // An answer too many would be read as the start of this line, and the program would stay.
    let _second = type_line(&sandbox, "quit");

    assert_eq!(host.wait().code(), Some(0));
    let answers = fs::read_to_string(&answers).expect("the answers");
    assert_eq!(answers, format!("{answer}\n{answer}\n"));
}

#[test]
fn launch_without_the_option_is_still_refused_where_there_is_no_terminal() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(launch_args(NAME, &[]))
        .output()
        .expect("the launcher runs");

    assert_refused(
        &output,
        "launch: needs a terminal on its standard input and output",
    );
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn launch_without_a_terminal_is_refused_inside_a_cage_as_any_launch_is() {
    let sandbox = Sandbox::new();

    let output = launcher(&sandbox, &[])
        .env("AGENT_CAGE", "1")
        .stderr(Stdio::piped())
        .output()
        .expect("the launcher runs");

    assert_refused(
        &output,
        "launch: this runs on the host, not inside a cage: a cage has its own runtime directory, so \
         its session could not be reached from the host; run it in a terminal on the host",
    );
    assert!(!sandbox.a_default_stand_in_ran());
}

#[test]
fn a_launch_without_a_terminal_that_fails_leaves_its_error_file() {
    let sandbox = Sandbox::new();
    let missing = sandbox.home().join("missing");

    let output = sandbox
        .command(["launch", "--no-terminal", "--host", "--name", NAME, "--cwd"])
        .arg(&missing)
        .output()
        .expect("the launcher runs");

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let name = NAME.parse().expect("a session name");
    let report = error_file::read(&sandbox.socket_directory(), &name)
        .expect("the error file is read")
        .expect("the launcher left an error file");
    let Outcome::Failed { reason } = report.outcome else {
        panic!("not a failure of the launcher: {:?}", report.outcome);
    };
    assert!(
        reason.starts_with(&format!(
            "cannot change to directory {}: ",
            missing.display()
        )),
        "{reason}"
    );
}

#[test]
fn the_option_behind_a_double_hyphen_reaches_the_program() {
    let sandbox = Sandbox::new();
    let session = Session::start(&sandbox, &["--no-terminal"], &[]);

    let arguments = session.report("arguments");
    assert_eq!(arguments.lines().last(), Some("--no-terminal"));
}
