//! The session host: the launcher's process, which owns the session's pseudo-terminal.
//!
//! The launching terminal is passed through: bytes go both ways unaltered, no key is reserved and
//! the session host sets no mode of its own. It stays the first desktop viewer until it hangs up,
//! and the session goes on without it. Any number of desktop and browser viewers may join through
//! the control socket, alongside the launching terminal or without it.

mod connection;
mod control_socket;
mod exit;
mod guard;
mod master;
mod message_box;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the session does not filter its viewers' output yet"
    )
)]
mod queries;
mod session;
mod sizing;
mod viewer_queue;
mod viewers;

use std::ffi::OsString;
use std::io::{self, IsTerminal};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::mpsc;

use crate::protocol::SessionLocation;
use crate::pty::Pty;
use crate::recording::{Recorder, RecordingError};
use crate::socket_dir::{SessionName, SocketDirectory};
use crate::terminal::{self, RawMode, TerminalLink};
use connection::Endpoints;
use guard::Guard;
use master::Master;
use session::{Ending, Identity, Parts, Session, Signals};

pub use guard::run_terminal_guard;

/// Requests from connections waiting for the session's event loop.
const QUEUED_REQUESTS: usize = 64;

pub struct LaunchOptions {
    pub name: SessionName,
    pub socket_dir: SocketDirectory,
    /// `claude` or `claude-cage`, or a stand-in in tests; resolved on PATH by the trampoline.
    pub program: OsString,
    pub args: Vec<OsString>,
    /// The executable that dispatches `pty-trampoline` and `terminal-guard`:
    /// `std::env::current_exe()` in production.
    pub trampoline: PathBuf,
    pub record: Option<PathBuf>,
    pub location: SessionLocation,
    /// The directory the program is started in.
    pub directory: PathBuf,
    /// The launcher's own process id followed by its ancestors, nearest first.
    pub session_host_pids: Vec<u32>,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("launch needs a terminal on its standard input and output")]
    NotATerminal,
    #[error("a session named {0} is already running")]
    NameInUse(SessionName),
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

/// Runs the session to its end and returns the exit code the launcher must exit with.
///
/// The process stays in the foreground of the launching terminal. Nothing is printed: a failure
/// is returned, because standard error may be a terminal that hung up.
///
/// # Errors
///
/// Returns [`LaunchError`] when the session cannot start, every change made so far undone, and
/// [`LaunchError::Internal`] when the session host fails after it started, once the session has
/// been shut down.
pub fn launch(options: LaunchOptions) -> Result<u8, LaunchError> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    if !stdin.is_terminal() || !stdout.is_terminal() {
        return Err(LaunchError::NotATerminal);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(LaunchError::Internal)?;
    let result = runtime.block_on(run(options, stdin.as_fd(), stdout.as_fd()));
    runtime.shutdown_background();
    result
}

/// Starts the session and runs it. Each step's guard undoes it when a later step fails: the
/// terminal settings are restored and the socket file removed on drop.
///
/// The terminal guard is released once the terminal has been restored, however the session ended.
async fn run(
    options: LaunchOptions,
    stdin: BorrowedFd<'_>,
    stdout: BorrowedFd<'_>,
) -> Result<u8, LaunchError> {
    let size = terminal::window_size(stdin).map_err(LaunchError::Terminal)?;
    let settings = terminal::settings(stdin).map_err(LaunchError::Terminal)?;
    let (socket_file, listener) = control_socket::bind(&options.socket_dir, &options.name)?;
    let recorder = options
        .record
        .as_deref()
        .map(|dir| Recorder::create(dir, size))
        .transpose()?;
    let pty = Pty::open_with_settings(size, &settings).map_err(LaunchError::Start)?;
    let command = pty.program_command(&options.trampoline, &options.program, &options.args);
    let master = Arc::new(Master::new(pty.into_master()).map_err(LaunchError::Start)?);
    let signals = Signals::install().map_err(LaunchError::Internal)?;
    let guard = Guard::start(&options.trampoline, stdout)
        .await
        .map_err(LaunchError::Guard)?;
    let result = async {
        let raw_mode = RawMode::enter(stdin).map_err(LaunchError::Terminal)?;
        let link = TerminalLink::new(stdin, stdout).map_err(LaunchError::Terminal)?;
        let child = tokio::process::Command::from(command)
            .spawn()
            .map_err(LaunchError::Start)?;
        let program_pid = child
            .id()
            .ok_or_else(|| LaunchError::Start(io::Error::other("the program has no process id")))?;

        let input = master::spawn_input_writer(Arc::clone(&master));
        let (requests, requests_queue) = mpsc::channel(QUEUED_REQUESTS);
        let endpoints = Endpoints {
            requests,
            input: input.clone(),
        };
        let accepting = tokio::spawn(connection::accept_connections(listener, endpoints));
        let session = Session::new(Parts {
            identity: Identity {
                name: options.name,
                location: options.location,
                directory: options.directory,
                program_pid,
                session_host_pids: options.session_host_pids,
            },
            terminal: stdin,
            raw_mode,
            link,
            master,
            input,
            requests: requests_queue,
            child,
            signals,
            recorder,
            size,
        });

        let ending = session.run().await;
        accepting.abort();
        drop(socket_file);
        match ending {
            Ending::Exited(code) | Ending::Signalled(code) => Ok(code),
            Ending::Failed(error) => Err(LaunchError::Internal(error)),
        }
    }
    .await;
    guard.release().await;
    result
}
