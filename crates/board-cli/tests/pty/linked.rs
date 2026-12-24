//! Sessions that are linked to the board: real session hosts running stand-in programs, and a real
//! board server that finds them in the sandbox's runtime directory.
//!
//! This module uses `common`, so a test file that has `mod pty;` has `mod common;` too.

use std::cell::Cell;
use std::path::Path;
use std::process::Command;

use board_session_host::Size;
use serde_json::Value;

use super::{PATIENCE, Running, START_SESSION, Sandbox, Terminal, path_arg, wait_until};
use crate::common::Board;

/// The size of the terminal a session is launched on.
pub const LAUNCH_SIZE: Size = Size { cols: 80, rows: 24 };
/// The stand-in program that does what a test asks, after the session is reported to the board.
const BEHAVIOUR: &str = "stand-in-program";
/// What `claude` does in a session without the hook set: it reports the session with `register`,
/// given the session id and the binary to report with, and then becomes the program of the test
/// with the rest of its arguments.
const REGISTERING_CLAUDE: &str = "#!/bin/sh\n\
    sid=$1\n\
    binary=$2\n\
    shift 2\n\
    printf '{\"session_id\": \"%s\", \"cwd\": \"%s\"}' \"$sid\" \"$(pwd -P)\" |\n\
      \"$binary\" register >/dev/null 2>&1\n\
    exec stand-in-program \"$@\"\n";

/// What a launched program does: it starts the session whose id is its first argument with
/// `start`, one of the functions of [`START_SESSION`], and then becomes the program of the test
/// with the rest of its arguments.
fn starting_program(start: &str) -> String {
    format!(
        "#!/bin/sh\n\
         {START_SESSION}\
         {start} \"$1\"\n\
         shift\n\
         exec stand-in-program \"$@\"\n"
    )
}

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
    /// stand-in, unless `env` gives a `PATH` of its own. Sessions are launched from the board's
    /// checkout, which is the one their hook commands name.
    pub fn with_env(env: &[(&str, &str)]) -> Self {
        let mut sandbox = Sandbox::new();
        let runtime = sandbox.socket_dir();
        let runtime = runtime.parent().expect("the runtime directory");
        let path = sandbox.search_path();
        let mut board_env = vec![
            ("SESSION_BOARD_RUNTIME_DIR", path_arg(runtime)),
            ("PATH", path.to_str().expect("a UTF-8 path")),
        ];
        board_env.extend_from_slice(env);
        let board = Board::serving_with(&board_env);
        sandbox.run_binary(board.checkout().join(".bin/session-board"));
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
        let (stand_in, start) = match location {
            Location::Host => ("claude", "start_session"),
            Location::Cage => ("claude-cage", "start_session_in_cage"),
        };
        self.sandbox.stand_in(stand_in, &starting_program(start));
        let sid = self.next_sid();
        let program_args = [&[sid.as_str()], args].concat();
        self.launch_linked(location, name, program, sid.clone(), &program_args)
    }

    /// Like [`launch`](Self::launch), in a world whose setting turns the hook set off: the session
    /// is reported with `register`.
    pub fn launch_without_hook_set(
        &self,
        name: &str,
        program: &str,
        args: &[&str],
    ) -> LinkedSession {
        self.sandbox.stand_in_as_given("claude", REGISTERING_CLAUDE);
        let sid = self.next_sid();
        let binary = self.board.entry();
        let program_args = [&[sid.as_str(), path_arg(&binary)], args].concat();
        self.launch_linked(Location::Host, name, program, sid.clone(), &program_args)
    }

    /// Launches the session `name`, whose stand-in reports it as `sid` and becomes `program`.
    fn launch_linked(
        &self,
        location: Location,
        name: &str,
        program: &str,
        sid: String,
        program_args: &[&str],
    ) -> LinkedSession {
        self.sandbox.stand_in(BEHAVIOUR, program);
        let (terminal, launcher) =
            self.start(name, location, self.board.home(), program_args, true);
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
