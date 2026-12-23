//! Sessions that are linked to the board: real session hosts running stand-in programs, and a real
//! board server that finds them in the sandbox's runtime directory.
//!
//! This module uses `common`, so a test file that has `mod pty;` has `mod common;` too.

use std::cell::Cell;
use std::path::Path;
use std::process::Command;

use board_session_host::Size;
use serde_json::Value;

use super::{PATIENCE, Running, Sandbox, Terminal, path_arg, wait_until};
use crate::common::Board;

/// The size of the terminal a session is launched on.
pub const LAUNCH_SIZE: Size = Size { cols: 80, rows: 24 };
/// The stand-in program that does what a test asks, after the session is reported to the board.
const BEHAVIOUR: &str = "stand-in-program";
/// What `claude` does in a launched session: it reports the session as Claude Code's hook does,
/// given the session id and the binary to report with, and then becomes the program of the test
/// with the rest of its arguments. A launch with the hook set puts its settings first.
const REPORTING_CLAUDE: &str = "#!/bin/sh\n\
    [ \"$1\" = --settings ] && shift 2\n\
    sid=$1\n\
    binary=$2\n\
    shift 2\n\
    printf '{\"session_id\": \"%s\", \"cwd\": \"%s\"}' \"$sid\" \"$(pwd)\" |\n\
      \"$binary\" register >/dev/null 2>&1\n\
    exec stand-in-program \"$@\"\n";
/// What `claude-cage` does in a launched session: the same, as Claude Code's hook reports it inside
/// a cage whose wrapper the stand-in is. The report runs in a process tree of its own, so no
/// `claude` above the test run is taken for the session's.
const REPORTING_CAGE: &str = "#!/bin/sh\n\
    sid=$1\n\
    binary=$2\n\
    shift 2\n\
    printf '{\"session_id\": \"%s\", \"cwd\": \"%s\"}' \"$sid\" \"$(pwd)\" |\n\
      CLAUDE_PID=$$ AGENT_CAGE=1 AGENT_CAGE_HOST_PID=$$ setsid -f \"$binary\" register >/dev/null 2>&1\n\
    exec stand-in-program \"$@\"\n";

/// Where a session's program runs.
#[derive(Clone, Copy)]
pub enum Location {
    Host,
    Cage,
}

impl Location {
    pub fn flag(self) -> &'static str {
        match self {
            Self::Host => "--host",
            Self::Cage => "--cage",
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Cage => "cage",
        }
    }
}

/// The binary of `sandbox` run with `args` on `terminal`, reporting to `board`.
pub(super) fn command_on_board(
    sandbox: &Sandbox,
    board: &Board,
    terminal: &Terminal,
    args: Vec<&str>,
) -> Command {
    let mut command = sandbox.session_command(terminal, args);
    command
        .env("SESSION_BOARD_STATE", board.state())
        .env("SESSION_BOARD_PORT", board.port.to_string());
    command
}

/// A board server that finds the session hosts of a sandbox, and the sandbox.
pub struct LinkedWorld {
    pub sandbox: Sandbox,
    pub board: Board,
    launched: Cell<u32>,
}

/// A session launched by [`LinkedWorld::launch`], on a terminal of its own.
pub struct LinkedSession {
    pub sid: String,
    pub name: String,
    /// The terminal the session was launched on, which stays attached to it.
    pub terminal: Terminal,
    pub launcher: Running,
}

impl LinkedWorld {
    pub fn new() -> Self {
        Self::with_env(&[])
    }

    /// A world whose board server and every run of the binary have `env` on top of the board's
    /// defaults. The server's `PATH` is the sandbox's, so a `podman` it finds is the sandbox's
    /// stand-in, unless `env` gives a `PATH` of its own.
    pub fn with_env(env: &[(&str, &str)]) -> Self {
        let sandbox = Sandbox::new();
        let runtime = sandbox.socket_dir();
        let runtime = runtime.parent().expect("the runtime directory");
        let path = sandbox.search_path();
        let mut board_env = vec![
            ("SESSION_BOARD_RUNTIME_DIR", path_arg(runtime)),
            ("PATH", path.to_str().expect("a UTF-8 path")),
        ];
        board_env.extend_from_slice(env);
        let board = Board::serving_with(&board_env);
        Self {
            sandbox,
            board,
            launched: Cell::new(0),
        }
    }

    /// Launches a session `name` that runs `program` with `args`, after it has reported itself
    /// to the board under a session id of its own, and returns once the board shows the session
    /// controllable and live.
    pub fn launch(&self, name: &str, program: &str, args: &[&str]) -> LinkedSession {
        self.launch_at(Location::Host, name, program, args)
    }

    /// Like [`launch`](Self::launch), for a session in a cage.
    pub fn launch_in_cage(&self, name: &str, program: &str, args: &[&str]) -> LinkedSession {
        self.launch_at(Location::Cage, name, program, args)
    }

    fn launch_at(
        &self,
        location: Location,
        name: &str,
        program: &str,
        args: &[&str],
    ) -> LinkedSession {
        match location {
            Location::Host => self.sandbox.stand_in("claude", REPORTING_CLAUDE),
            Location::Cage => self.sandbox.stand_in("claude-cage", REPORTING_CAGE),
        }
        self.sandbox.stand_in(BEHAVIOUR, program);
        let sid = self.next_sid();
        let binary = self.board.entry();
        let mut program_args = vec![sid.as_str(), path_arg(&binary)];
        program_args.extend_from_slice(args);
        let (terminal, launcher) =
            self.start(name, location, self.board.home(), &program_args, true);
        wait_until(
            || self.is_controllable_and_live(&sid),
            PATIENCE,
            &format!("session {name} to be controllable and live"),
        );
        LinkedSession {
            sid,
            name: name.to_owned(),
            terminal,
            launcher,
        }
    }

    /// Runs `launch` for session `name` on a new terminal, in `directory` and with `program_args`
    /// for the program, and returns once the session is listed. The board's lifeline for the
    /// session is allowed or not.
    pub fn start(
        &self,
        name: &str,
        location: Location,
        directory: &Path,
        program_args: &[&str],
        lifeline: bool,
    ) -> (Terminal, Running) {
        let terminal = Terminal::new(LAUNCH_SIZE);
        let mut launch = vec!["launch", "--name", name, location.flag(), "--"];
        launch.extend_from_slice(program_args);
        let mut command = command_on_board(&self.sandbox, &self.board, &terminal, launch);
        command.current_dir(directory);
        if !lifeline {
            command.env("SESSION_BOARD_LIFELINE", "off");
        }
        let launcher = Running::spawn(command);
        wait_until(
            || self.is_listed(name),
            PATIENCE,
            &format!("session {name} to be listed"),
        );
        (terminal, launcher)
    }

    /// Whether the board has a session `sid` that is linked to a session host and live; a session
    /// the board knows nothing of yet is not.
    pub fn is_controllable_and_live(&self, sid: &str) -> bool {
        let shown = self.board.sb(&["show", sid]);
        shown.success()
            && serde_json::from_str::<Value>(&shown.stdout)
                .is_ok_and(|view| view["controllable"] == true && view["live"] == true)
    }

    pub fn is_listed(&self, name: &str) -> bool {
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

    fn next_sid(&self) -> String {
        let number = self.launched.get() + 1;
        self.launched.set(number);
        format!("{number:08x}-5c3e-4f71-a8d2-6e4b0c9f1a35")
    }
}
