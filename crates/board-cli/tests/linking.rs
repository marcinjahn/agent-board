//! A board server linking sessions to the controllable sessions they run in, end to end: real
//! session hosts running stand-in programs, a real board server, and the `register` hook as the
//! sessions run it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::path::PathBuf;

use board_session_host::Size;
use common::{Board, Output};
use pty::{PATIENCE, Running, Sandbox, Terminal, path_arg, report_dir, wait_until};
use serde_json::{Value, json};
use tempfile::TempDir;

const SIZE: Size = Size { cols: 80, rows: 24 };
const FIRST: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
const SECOND: &str = "2b9a6d10-5c3e-4f71-a8d2-6e4b0c9f1a35";
const THIRD: &str = "c0ffee00-1234-4abc-9def-0123456789ab";
const REPORTED_CWD: &str = "/home/user/code/api";

/// The program of every session host: it records its process id, its working directory and the
/// process id of a child it starts, and reports its session to the board server as Claude Code's
/// hook does when it is given a session id and a binary to do so with. It runs until it is told to
/// stop, or until its report directory is gone, so that a failed test leaves nothing behind.
const PROGRAM: &str = "#!/bin/sh\n\
    dir=$1\n\
    sid=$2\n\
    binary=$3\n\
    sleep 300 &\n\
    child=$!\n\
    pwd >\"$dir/cwd\"\n\
    echo \"$child\" >\"$dir/descendant\"\n\
    if [ -n \"$sid\" ]; then\n\
      printf '{\"session_id\": \"%s\", \"cwd\": \"%s\"}' \"$sid\" \"$(pwd)\" |\n\
        \"$binary\" register >\"$dir/stdout\" 2>\"$dir/stderr\"\n\
      echo \"$?\" >\"$dir/status\"\n\
    fi\n\
    echo \"$$\" >\"$dir/pid\"\n\
    while [ -d \"$dir\" ] && [ ! -e \"$dir/stop\" ]; do sleep 0.05; done\n\
    kill \"$child\"\n\
    exit 0\n";

#[derive(Clone, Copy)]
enum Location {
    Host,
    Cage,
}

impl Location {
    fn flag(self) -> &'static str {
        match self {
            Self::Host => "--host",
            Self::Cage => "--cage",
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Cage => "cage",
        }
    }
}

/// A board server that finds the session hosts of a sandbox, and the sandbox.
struct World {
    sandbox: Sandbox,
    board: Board,
}

fn world() -> World {
    let sandbox = Sandbox::new();
    for program in ["claude", "claude-cage"] {
        sandbox.stand_in(program, PROGRAM);
    }
    let runtime = sandbox.socket_dir();
    let runtime = runtime.parent().expect("the runtime directory");
    let board = Board::serving_with(&[("SESSION_BOARD_RUNTIME_DIR", path_arg(runtime))]);
    World { sandbox, board }
}

impl World {
    /// Starts a controllable session whose program only waits to be reported by the test.
    fn start(&self, name: &str, location: Location) -> Launched {
        self.launch(name, location, &[], false)
    }

    /// Starts a controllable session on the host whose program reports itself as `sid`, with the
    /// board's lifeline for it allowed or not, and waits until it has.
    fn start_reporting(&self, name: &str, sid: &str, lifeline: bool) -> Launched {
        let binary = self.board.entry();
        let launched = self.launch(name, Location::Host, &[sid, path_arg(&binary)], lifeline);
        launched.report("status");
        launched
    }

    fn launch(&self, name: &str, location: Location, args: &[&str], lifeline: bool) -> Launched {
        let reports = report_dir();
        let terminal = Terminal::new(SIZE);
        let mut launch = vec!["launch", "--name", name, location.flag(), "--"];
        launch.push(path_arg(reports.path()));
        launch.extend_from_slice(args);
        let mut command = self.sandbox.session_command(&terminal, launch);
        command
            .current_dir(reports.path())
            .env("SESSION_BOARD_STATE", self.board.state())
            .env("SESSION_BOARD_PORT", self.board.port.to_string());
        if !lifeline {
            command.env("SESSION_BOARD_LIFELINE", "off");
        }
        let launched = Launched {
            reports,
            _terminal: terminal,
            launcher: Running::spawn(command),
        };
        launched.report("pid");
        wait_until(
            || self.is_listed(name),
            PATIENCE,
            &format!("session {name} to be listed"),
        );
        launched
    }

    fn is_listed(&self, name: &str) -> bool {
        let listing = self
            .sandbox
            .command(["list"])
            .output()
            .expect("list runs")
            .stdout;
        String::from_utf8_lossy(&listing)
            .lines()
            .any(|line| line.split_whitespace().next() == Some(name))
    }

    /// Runs `register` from the test, as a session in a cage whose wrapper has the process id
    /// `host_pid` on the host does, and checks that it says nothing and succeeds.
    fn register(&self, sid: &str, host_pid: &str) {
        let input = json!({"session_id": sid, "cwd": REPORTED_CWD}).to_string();
        let output = self.board.sb_with(
            &["register"],
            &input,
            &[("AGENT_CAGE", "1"), ("AGENT_CAGE_HOST_PID", host_pid)],
        );
        assert_eq!(output, Output::of(0, ""));
    }

    /// The board file of the session, which the server wrote.
    fn board_file(&self, sid: &str) -> Value {
        let text = fs::read_to_string(self.board.board_file(sid)).expect("the board file");
        serde_json::from_str(&text).expect("a JSON board file")
    }

    fn registry_file(&self, sid: &str) -> PathBuf {
        self.board
            .state()
            .join("sessions")
            .join(format!("{sid}.json"))
    }

    fn assert_linked(
        &self,
        sid: &str,
        name: &str,
        program_pid: u32,
        location: Location,
        cwd: &str,
    ) {
        assert_eq!(
            self.board_file(sid)["link"],
            json!({
                "name": name,
                "programPid": program_pid,
                "location": location.text(),
                "cwd": cwd,
            })
        );
        let view = self.board.show(sid);
        assert_eq!(view["controllable"], true, "{view}");
        assert_eq!(view["location"], location.text(), "{view}");
        assert_eq!(view["cwd"], cwd, "{view}");
    }

    fn assert_not_linked(&self, sid: &str) {
        assert!(
            self.board_file(sid).get("link").is_none(),
            "{sid} holds a link"
        );
        let view = self.board.show(sid);
        assert_eq!(view["controllable"], false, "{view}");
        assert!(view.get("location").is_none(), "{view}");
        assert!(view.get("cwd").is_none(), "{view}");
    }
}

/// A controllable session started on a terminal of its own.
struct Launched {
    /// What the program wrote about itself, one file each.
    reports: TempDir,
    _terminal: Terminal,
    launcher: Running,
}

impl Launched {
    /// What the program wrote to the report `name`, once it has.
    fn report(&self, name: &str) -> String {
        let path = self.reports.path().join(name);
        let mut content = String::new();
        wait_until(
            || {
                content = fs::read_to_string(&path).unwrap_or_default();
                content.ends_with('\n')
            },
            PATIENCE,
            &format!("the program to write {name}"),
        );
        content.trim_end().to_owned()
    }

    fn pid_report(&self, name: &str) -> u32 {
        self.report(name).parse().expect("a process id")
    }

    /// The process id of the program the session host runs.
    fn program_pid(&self) -> u32 {
        self.pid_report("pid")
    }

    /// The process id of a child of the program.
    fn descendant_pid(&self) -> u32 {
        self.pid_report("descendant")
    }

    /// The working directory the program started in.
    fn cwd(&self) -> String {
        self.report("cwd")
    }

    /// Ends the program and waits for the launcher.
    fn end(mut self) {
        fs::write(self.reports.path().join("stop"), "").expect("the stop file");
        assert_eq!(self.launcher.wait().code(), Some(0));
    }
}

#[test]
fn a_host_session_that_reports_itself_is_linked() {
    let world = world();
    let session = world.start_reporting("api", FIRST, false);

    assert_eq!(session.report("status"), "0");
    for stream in ["stdout", "stderr"] {
        let written = fs::read(session.reports.path().join(stream)).expect("a stream");
        assert!(
            written.is_empty(),
            "register wrote to {stream}: {written:?}"
        );
    }
    world.assert_linked(
        FIRST,
        "api",
        session.program_pid(),
        Location::Host,
        &session.cwd(),
    );
    assert!(
        !world.registry_file(FIRST).exists(),
        "the link is not in the session registry"
    );
    session.end();
}

#[test]
fn a_cage_session_is_linked_from_the_pid_of_a_descendant_of_its_program() {
    let world = world();
    let session = world.start("api", Location::Cage);
    let program_pid = session.program_pid();
    let descendant_pid = session.descendant_pid();
    assert_ne!(descendant_pid, program_pid);

    world.register(FIRST, &descendant_pid.to_string());

    world.assert_linked(FIRST, "api", program_pid, Location::Cage, REPORTED_CWD);
    assert!(!world.registry_file(FIRST).exists());
    session.end();
}

#[test]
fn a_new_session_id_for_the_same_session_host_moves_the_link() {
    let world = world();
    let session = world.start("api", Location::Host);
    let program_pid = session.program_pid();
    let host_pid = program_pid.to_string();
    world.register(FIRST, &host_pid);

    world.register(SECOND, &host_pid);

    world.assert_not_linked(FIRST);
    world.assert_linked(SECOND, "api", program_pid, Location::Host, REPORTED_CWD);
    let linked = fs::read(world.board.board_file(SECOND)).expect("the board file");
    world.register(SECOND, &host_pid);
    assert_eq!(
        fs::read(world.board.board_file(SECOND)).expect("the board file"),
        linked
    );
    session.end();
}

#[test]
fn a_report_from_outside_every_session_host_changes_nothing_visible() {
    let world = world();
    let session = world.start("api", Location::Host);
    world.register(FIRST, &session.program_pid().to_string());
    world.board.session(SECOND, &json!({"title": "elsewhere"}));
    let before = [world.board.show(FIRST), world.board.show(SECOND)];

    world.register(THIRD, &std::process::id().to_string());

    assert!(!world.board.board_file(THIRD).exists());
    assert!(!world.registry_file(THIRD).exists());
    assert_eq!([world.board.show(FIRST), world.board.show(SECOND)], before);
    session.end();
}

#[test]
fn a_session_that_stops_running_under_its_session_host_is_unlinked() {
    let world = world();
    let session = world.start("api", Location::Host);
    world.register(FIRST, &session.program_pid().to_string());
    world.assert_linked(
        FIRST,
        "api",
        session.program_pid(),
        Location::Host,
        REPORTED_CWD,
    );

    world.register(FIRST, &std::process::id().to_string());

    world.assert_not_linked(FIRST);
    session.end();
}

#[test]
fn a_linked_session_with_no_items_is_live_until_its_program_ends() {
    let world = world();
    let session = world.start_reporting("api", FIRST, true);

    wait_until(
        || world.board.show(FIRST)["live"] == true,
        PATIENCE,
        "the linked session to be live",
    );
    let view = world.board.show(FIRST);
    assert_eq!(view["controllable"], true, "{view}");
    assert_eq!(view["items"], json!([]), "{view}");
    session.end();

    wait_until(
        || world.board.show(FIRST)["live"] == false,
        PATIENCE,
        "the session to stop being live",
    );
    assert_eq!(world.board.show(FIRST)["controllable"], true);
}

#[test]
fn links_survive_a_server_restart_and_new_ones_are_made_after_it() {
    let world = world();
    let first = world.start("api", Location::Host);
    let first_pid = first.program_pid();
    world.register(FIRST, &first_pid.to_string());
    world.board.stop_serving();
    let second = world.start("web", Location::Cage);
    let second_pid = second.program_pid();

    world.board.start_serving();

    world.assert_linked(FIRST, "api", first_pid, Location::Host, REPORTED_CWD);
    world.register(SECOND, &second_pid.to_string());
    world.assert_linked(SECOND, "web", second_pid, Location::Cage, REPORTED_CWD);
    world.register(THIRD, &first_pid.to_string());
    world.assert_not_linked(FIRST);
    world.assert_linked(THIRD, "api", first_pid, Location::Host, REPORTED_CWD);
    world.assert_linked(SECOND, "web", second_pid, Location::Cage, REPORTED_CWD);
    first.end();
    second.end();
}
