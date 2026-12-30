//! Sessions that are linked to the board: real session hosts running stand-in programs, and a real
//! board server that finds them in the sandbox's runtime directory.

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
        .env("AGENT_BOARD_STATE", board.state())
        .env("AGENT_BOARD_PORT", board.port.to_string());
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
            ("AGENT_BOARD_RUNTIME_DIR", path_arg(runtime)),
            ("PATH", path.to_str().expect("a UTF-8 path")),
        ];
        board_env.extend_from_slice(env);
        let board = Board::serving_with(&board_env);
        sandbox.run_binary(board.checkout().join(".bin/agent-board"));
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
        self.launch_at(Location::Host, None, name, program, args)
    }

    /// Like [`launch`](Self::launch), with the session recorded in the directory `recording`.
    pub fn launch_recorded(
        &self,
        recording: &Path,
        name: &str,
        program: &str,
        args: &[&str],
    ) -> LinkedSession {
        self.launch_at(Location::Host, Some(recording), name, program, args)
    }

    /// Like [`launch`](Self::launch), for a session in a cage.
    pub fn launch_in_cage(&self, name: &str, program: &str, args: &[&str]) -> LinkedSession {
        self.launch_at(Location::Cage, None, name, program, args)
    }

    fn launch_at(
        &self,
        location: Location,
        recording: Option<&Path>,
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
        self.sandbox.stand_in(BEHAVIOUR, program);
        let mut options = vec![location.flag()];
        if let Some(recording) = recording {
            options.extend(["--record", path_arg(recording)]);
        }
        let (terminal, launcher) =
            self.start_with(name, &options, self.board.home(), &program_args);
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
    /// for the program, and returns once the session is listed.
    pub fn start(
        &self,
        name: &str,
        location: Location,
        directory: &Path,
        program_args: &[&str],
    ) -> (Terminal, Running) {
        self.start_with(name, &[location.flag()], directory, program_args)
    }

    /// Like [`start`](Self::start), with the options `options` for `launch`.
    fn start_with(
        &self,
        name: &str,
        options: &[&str],
        directory: &Path,
        program_args: &[&str],
    ) -> (Terminal, Running) {
        let terminal = Terminal::new(LAUNCH_SIZE);
        let launch = [&["launch", "--name", name], options, &["--"], program_args].concat();
        let mut command = command_on_board(&self.sandbox, &self.board, &terminal, launch);
        command.current_dir(directory);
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
        let shown = self.board.sb(&["show", "--session", sid]);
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
