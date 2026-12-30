//! The session host: the launcher's process, which owns the session's pseudo-terminal.
//!
//! The launching terminal is passed through: no key is reserved and the session host sets no mode
//! of its own. It stays the first desktop viewer until it hangs up, and the session goes on without
//! it. Any number of desktop and browser viewers may join through the control socket, alongside the
//! launching terminal or without it. One viewer at a time owns the session size, and only that
//! viewer is sent the program's terminal queries.
//!
//! A shell is hosted without a launching terminal: it starts with no viewer and no size owner, and
//! the session host itself answers the one query a shell waits for while no viewer does. A shell
//! that is unused for long is ended, and every shell leaves a record of who attached to it and how
//! it ended.
//!
//! A Claude session may be started without a launching terminal as well. It starts like a shell, and
//! the session host answers that same query for it while no viewer is attached. In everything else
//! it is a Claude session like any other.

mod connection;
mod control_socket;
mod exit;
mod guard;
mod master;
mod message_box;
mod queries;
mod record_keeper;
mod session;
mod shell;
mod sizing;
mod viewer_queue;
mod viewers;

use std::ffi::{OsStr, OsString};
use std::io::{self, IsTerminal};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use board_core::config::SESSION_KEY_VARIABLE;
use rustix::termios::Termios;
use tokio::sync::mpsc;

use crate::Size;
use crate::error_file;
use crate::protocol::{SessionKind, SessionLocation};
use crate::pty::Pty;
use crate::recording::{Recorder, RecordingError};
use crate::secret::{SecretDigest, SessionKey};
use crate::socket_dir::{SessionName, SessionNaming, SocketDirectory};
use crate::terminal::{self, RawMode, TerminalLink};
use guard::Guard;
use master::Master;
use session::{Ending, Identity, LaunchingTerminal, Parts, Session, Signals};
use shell::ShellLimits;

pub use guard::run_terminal_guard;
pub use sizing::{OwnerReason, takes_size};

/// The `agent-board` command whose process is a session host.
pub const LAUNCH_COMMAND: &str = "launch";

/// The hidden command whose process is the session host of a shell.
pub const LAUNCH_SHELL_COMMAND: &str = "launch-shell";

/// The size of a session no terminal launched, until a viewer decides it.
const SIZE_WITHOUT_TERMINAL: Size = Size {
    cols: 100,
    rows: 30,
};

/// What tells a Claude session that no terminal launched which terminal it is on, in place of what
/// the launcher inherited: every viewer that may join later understands these sequences and colours.
const TERMINAL_VARIABLES: [(&str, &str); 2] =
    [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")];

/// Requests from connections waiting for the session's event loop.
const QUEUED_REQUESTS: usize = 64;

/// What the program of a session is given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgramSetup {
    pub args: Vec<OsString>,
    /// Whether the session takes the board server's [`Deliver`](crate::protocol::Message::Deliver)
    /// messages.
    pub takes_deliveries: bool,
}

/// Prepares what the program is given, once the session's name is claimed and so final. A
/// launching terminal belongs to the session host by then, so nothing may be printed.
pub type PrepareProgram = Box<dyn FnOnce(&SessionName) -> ProgramSetup>;

pub struct LaunchOptions {
    /// Where the session's name comes from. A session whose name was given leaves an error file
    /// when its program ends before a board server joined it.
    pub naming: SessionNaming,
    pub socket_dir: SocketDirectory,
    /// `claude` or `claude-cage`, or a stand-in in tests; resolved on PATH by the trampoline.
    pub program: OsString,
    pub prepare: PrepareProgram,
    /// The executable that dispatches `pty-trampoline` and `terminal-guard`:
    /// `std::env::current_exe()` in production.
    pub trampoline: PathBuf,
    pub record: Option<PathBuf>,
    pub location: SessionLocation,
    /// The directory the program is started in.
    pub directory: PathBuf,
    /// The launcher's own process id followed by its ancestors, nearest first.
    pub session_host_pids: Vec<u32>,
    /// The id of the resumed start this launcher belongs to. The session host tells it; the
    /// program is not given it.
    pub resumed_start: Option<String>,
    /// Whether the session starts without a launching terminal. The launcher's standard input and
    /// output are left alone then, whatever they are.
    pub without_terminal: bool,
}

/// What a shell is started with. It is no session of the board: it gets no session key, no process
/// id in its environment, no hooks and no typed deliveries.
pub struct ShellOptions {
    pub name: SessionName,
    pub socket_dir: SocketDirectory,
    pub program: OsString,
    pub args: Vec<OsString>,
    /// As in [`LaunchOptions`].
    pub trampoline: PathBuf,
    /// The directory the program is started in.
    pub directory: PathBuf,
    /// The launcher's own process id followed by its ancestors, nearest first.
    pub session_host_pids: Vec<u32>,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("needs a terminal on its standard input and output")]
    NotATerminal,
    #[error("a session named {0} is already running")]
    NameInUse(SessionName),
    #[error("no free session name for this directory; give one with --name")]
    NoFreeName,
    #[error("cannot prepare the control socket directory {path}: {source}")]
    SocketDirectory { path: PathBuf, source: io::Error },
    #[error("cannot listen on {path}: {source}")]
    Socket { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Recording(#[from] RecordingError),
    #[error("cannot start the session: {0}")]
    Start(io::Error),
    #[error("cannot start the terminal guard: {0}")]
    Guard(io::Error),
    #[error("the terminal: {0}")]
    Terminal(io::Error),
    #[error("the session host failed: {0}")]
    Internal(io::Error),
}

/// The standard input and output of the terminal a session is launched from.
#[derive(Clone, Copy)]
struct LaunchingStreams<'fd> {
    input: BorrowedFd<'fd>,
    output: BorrowedFd<'fd>,
}

/// Runs a Claude session to its end and returns the exit code the launcher must exit with.
///
/// The process stays in the foreground, of the launching terminal when there is one. Nothing is
/// printed: a failure is returned, because standard error may be a terminal that hung up.
///
/// # Errors
///
/// Returns [`LaunchError`] when the session cannot start, every change made so far undone, and
/// [`LaunchError::Internal`] when the session host fails after it started, once the session has
/// been shut down.
pub fn launch(options: LaunchOptions) -> Result<u8, LaunchError> {
    if options.without_terminal {
        return run_to_the_end(options, SessionKind::Claude, None);
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    if !stdin.is_terminal() || !stdout.is_terminal() {
        return Err(LaunchError::NotATerminal);
    }
    let terminal = LaunchingStreams {
        input: stdin.as_fd(),
        output: stdout.as_fd(),
    };
    run_to_the_end(options, SessionKind::Claude, Some(terminal))
}

/// Runs a shell to its end, in the foreground and without a terminal, and returns the exit code the
/// launcher must exit with. Nothing is printed.
///
/// # Errors
///
/// As [`launch`], but for the terminal, which is not needed.
pub fn launch_shell(options: ShellOptions) -> Result<u8, LaunchError> {
    let args = options.args;
    let options = LaunchOptions {
        naming: SessionNaming::Given(options.name),
        socket_dir: options.socket_dir,
        program: options.program,
        prepare: Box::new(|_| ProgramSetup {
            args,
            takes_deliveries: false,
        }),
        trampoline: options.trampoline,
        record: None,
        location: SessionLocation::Host,
        directory: options.directory,
        session_host_pids: options.session_host_pids,
        resumed_start: None,
        without_terminal: true,
    };
    run_to_the_end(options, SessionKind::Shell, None)
}

fn run_to_the_end(
    options: LaunchOptions,
    kind: SessionKind,
    terminal: Option<LaunchingStreams<'_>>,
) -> Result<u8, LaunchError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(LaunchError::Internal)?;
    let result = runtime.block_on(run(options, kind, terminal));
    runtime.shutdown_background();
    result
}

/// Starts the session and runs it. Each step's guard undoes it when a later step fails: the
/// terminal settings are restored and the socket file removed on drop.
///
/// The terminal guard is released once the terminal has been restored, however the session ended.
async fn run(
    options: LaunchOptions,
    kind: SessionKind,
    terminal: Option<LaunchingStreams<'_>>,
) -> Result<u8, LaunchError> {
    let (size, settings) = size_and_settings(terminal).map_err(LaunchError::Terminal)?;
    let control_socket::Bound {
        file: socket_file,
        listener,
        name,
    } = control_socket::bind(&options.socket_dir, &options.naming)?;
    let recorder = options
        .record
        .as_deref()
        .map(|dir| Recorder::create(dir, size))
        .transpose()?;
    let pty = match &settings {
        Some(settings) => Pty::open_with_settings(size, settings),
        None => Pty::open_with_default_settings(size),
    }
    .map_err(LaunchError::Start)?;
    let setup = (options.prepare)(&name);
    let (command, session_key) = program_command(
        kind,
        terminal.is_some(),
        &pty,
        &options.trampoline,
        &options.program,
        &setup.args,
    )?;
    let master = Arc::new(Master::new(pty.into_master()).map_err(LaunchError::Start)?);
    let signals = Signals::install().map_err(LaunchError::Internal)?;
    let guard = match terminal {
        Some(LaunchingStreams { output, .. }) => Some(
            Guard::start(&options.trampoline, output)
                .await
                .map_err(LaunchError::Guard)?,
        ),
        None => None,
    };
    let result = async {
        let launching = terminal
            .map(take_over)
            .transpose()
            .map_err(LaunchError::Terminal)?;
        let child = tokio::process::Command::from(command)
            .spawn()
            .map_err(LaunchError::Start)?;
        let program_pid = child
            .id()
            .ok_or_else(|| LaunchError::Start(io::Error::other("the program has no process id")))?;

        let input = master::spawn_input_writer(Arc::clone(&master));
        let (requests, requests_queue) = mpsc::channel(QUEUED_REQUESTS);
        let accepting = tokio::spawn(connection::accept_connections(
            listener,
            session_key,
            requests,
        ));
        let session = Session::new(Parts {
            identity: Identity {
                name: name.clone(),
                kind,
                location: options.location,
                directory: options.directory,
                program_pid,
                session_host_pids: options.session_host_pids,
                takes_deliveries: setup.takes_deliveries,
                resumed_start: options.resumed_start,
            },
            launching,
            master,
            input,
            requests: requests_queue,
            child,
            signals,
            recorder,
            size,
            shell_limits: ShellLimits::default(),
            record_path: options.socket_dir.record_path(&name),
        });

        let finished = session.run().await;
        accepting.abort();
        if matches!(options.naming, SessionNaming::Given(_))
            && let Some(report) = finished.report(&name)
        {
            // Nobody is left to tell when this fails: standard error may be a closed terminal.
            let _ = error_file::write(&options.socket_dir, &report);
        }
        drop(socket_file);
        match finished.ending {
            Ending::Exited(code) | Ending::Signalled(code) => Ok(code),
            Ending::Failed(error) => Err(LaunchError::Internal(error)),
        }
    }
    .await;
    if let Some(guard) = guard {
        guard.release().await;
    }
    result
}

/// The size the session starts with, and the settings its pseudo-terminal takes over from the
/// launching terminal, if there is one.
fn size_and_settings(
    terminal: Option<LaunchingStreams<'_>>,
) -> io::Result<(Size, Option<Termios>)> {
    match terminal {
        Some(LaunchingStreams { input, .. }) => Ok((
            terminal::window_size(input)?,
            Some(terminal::settings(input)?),
        )),
        None => Ok((SIZE_WITHOUT_TERMINAL, None)),
    }
}

/// The command that starts the program, and the digest of the session key it is given. A shell is
/// given none, also when the session host itself inherited one. A Claude session is told which
/// terminal it is on when it was not `launched_in_a_terminal`, whose variables it would inherit.
fn program_command(
    kind: SessionKind,
    launched_in_a_terminal: bool,
    pty: &Pty,
    trampoline: &Path,
    program: &OsStr,
    args: &[OsString],
) -> Result<(Command, Option<SecretDigest>), LaunchError> {
    if kind == SessionKind::Shell {
        let mut command = pty.program_command_without_pid(trampoline, program, args);
        command.env_remove(SESSION_KEY_VARIABLE);
        return Ok((command, None));
    }
    let session_key = SessionKey::random().map_err(|error| LaunchError::Start(error.into()))?;
    let mut command = pty.program_command(trampoline, program, args);
    command.env(SESSION_KEY_VARIABLE, session_key.expose());
    if !launched_in_a_terminal {
        command.envs(TERMINAL_VARIABLES);
    }
    Ok((command, Some(session_key.digest())))
}

/// Switches the launching terminal to raw mode and starts serving it.
fn take_over(terminal: LaunchingStreams<'_>) -> io::Result<LaunchingTerminal<'_>> {
    let LaunchingStreams { input, output } = terminal;
    Ok(LaunchingTerminal {
        input,
        raw_mode: RawMode::enter(input)?,
        link: TerminalLink::new(input, output)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the program's command sets of `TERM` and `COLORTERM`, in this order.
    fn terminal_variables(kind: SessionKind, launched_in_a_terminal: bool) -> [Option<String>; 2] {
        let pty = Pty::open_with_default_settings(SIZE_WITHOUT_TERMINAL).unwrap();
        let (command, _) = program_command(
            kind,
            launched_in_a_terminal,
            &pty,
            Path::new("/opt/agent-board"),
            OsStr::new("claude"),
            &[],
        )
        .unwrap();
        ["TERM", "COLORTERM"].map(|name| {
            command
                .get_envs()
                .find(|(variable, _)| *variable == name)
                .map(|(_, value)| value.unwrap().to_str().unwrap().to_owned())
        })
    }

    #[test]
    fn a_claude_session_without_a_launching_terminal_is_told_which_terminal_it_is_on() {
        assert_eq!(
            terminal_variables(SessionKind::Claude, false),
            [
                Some("xterm-256color".to_owned()),
                Some("truecolor".to_owned())
            ]
        );
    }

    #[test]
    fn a_shell_and_a_session_launched_in_a_terminal_keep_the_terminal_variables_they_inherit() {
        assert_eq!(terminal_variables(SessionKind::Claude, true), [None, None]);
        assert_eq!(terminal_variables(SessionKind::Shell, false), [None, None]);
    }
}
