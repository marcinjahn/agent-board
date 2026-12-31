//! The session-host commands: `launch`, `list`, `attach`, `detach`, `kill` and the internal
//! `launch-shell`, `pty-trampoline` and `terminal-guard`.
//!
//! They work on the control sockets in the runtime directory and never on a board server, so none
//! of them needs a [`Context`](crate::context::Context).

mod program;

use std::collections::HashSet;
use std::env;
use std::ffi::OsString;
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use board_core::procfs;
use board_desktop::user_manager::find_program_in;
use board_session_host::attach::{self, AttachOptions};
use board_session_host::client::{self, ClientError};
use board_session_host::detach;
use board_session_host::end::{
    self, EndError, EndTimings, Ended, EndedByForce, ForceError, ForceTimings, Podman,
};
use board_session_host::error_file::{self, ErrorReport};
use board_session_host::host::{self, LaunchOptions, ShellOptions};
use board_session_host::list::{self, ListError, Listed, ListedState};
use board_session_host::opening_mark::{self, OpeningWord, Removal};
use board_session_host::protocol::{NO_CAGE_PROGRAM, SessionLocation, ViewerKind};
use board_session_host::pty::{self, ProgramPid};
use board_session_host::socket_dir::{
    SessionName, SessionNaming, SocketDirectory, SocketDirectoryError,
};
use futures_util::future::join_all;

use crate::checkout::Checkout;
use crate::commands::{Failure, refuse_in_cage};
use crate::running_sessions::unavailable_reason;
use program::NoHookSet;

/// The exit status of a shell for a program that is not found.
const NOT_FOUND_EXIT: u8 = 127;
/// The exit status of a shell for a program that cannot be run.
const NOT_RUNNABLE_EXIT: u8 = 126;
/// Why `launch` and `launch-shell` are refused inside a cage.
const CAGE_SESSION_UNREACHABLE: &str =
    "a cage has its own runtime directory, so its session could not be reached from the host";
/// Why `list`, `attach`, `detach` and `kill` are refused inside a cage.
const CAGE_CANNOT_REACH_SESSIONS: &str = "a cage cannot reach the sessions' control sockets";
/// What `list` says when there is no session to list.
const NO_SESSIONS: &str = "no controllable sessions are running";
/// What `attach` says when the opening of a window it belongs to was given up.
const GIVEN_UP: &str = "the board gave up opening this window, so no session is attached in it";
/// Separates the columns of the listing.
const COLUMN_GAP: &str = "  ";

/// What `launch` was asked for, besides the session's name.
pub struct LaunchArguments {
    /// The directory the session runs in, or else the one the launcher runs in.
    pub cwd: Option<PathBuf>,
    /// Whether the session starts with no terminal in front of it, instead of in the launcher's.
    pub without_terminal: bool,
    pub record: Option<PathBuf>,
    /// The id of the resumed start this launcher belongs to, which its session host tells and the
    /// program is not given.
    pub resumed_start: Option<String>,
    /// Decides the program.
    pub location: SessionLocation,
    /// The arguments of the program.
    pub args: Vec<OsString>,
}

/// Runs a program as a controllable session, as `arguments` say. The session is named `name`, or
/// after its directory when it is not given. Returns the program's exit status.
///
/// A launcher given a name leaves its error in the error file of that name when it fails, and
/// removes the one an earlier launcher of the name left.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, for a name that is not valid, when the
/// directory cannot be entered, when the program cannot be given the hook set, and when the session
/// cannot be hosted.
pub fn run_launch(name: Option<&str>, arguments: LaunchArguments) -> Result<ExitCode, Failure> {
    refuse_in_cage("launch", CAGE_SESSION_UNREACHABLE)?;
    let socket_dir = socket_directory("launch")?;
    let name = name.map(|name| session_name("launch", name)).transpose()?;
    if let Some(name) = &name {
        let _ = error_file::remove(&socket_dir, name);
    }

    let hosted = host_session(&socket_dir, name.clone(), arguments);
    hosted.map(ExitCode::from).map_err(|error| {
        if let Some(name) = &name {
            leave_error(&socket_dir, &ErrorReport::failed(name, error.to_string()));
        }
        Failure::new(format!("launch: {error}"))
    })
}

/// Hosts the shell `program_and_args`, the program followed by its arguments, as session `name`,
/// in the directory `cwd` or else the one the launcher runs in. It stays in the foreground, needs
/// no terminal, and returns the program's exit status. The error file of the name is used as by
/// [`run_launch`].
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, for a name that is not valid, when the
/// directory cannot be entered and when the session cannot be hosted.
pub fn run_launch_shell(
    name: &str,
    cwd: Option<&Path>,
    program_and_args: Vec<OsString>,
) -> Result<ExitCode, Failure> {
    const COMMAND: &str = host::LAUNCH_SHELL_COMMAND;
    refuse_in_cage(COMMAND, CAGE_SESSION_UNREACHABLE)?;
    let socket_dir = socket_directory(COMMAND)?;
    let name = session_name(COMMAND, name)?;
    let _ = error_file::remove(&socket_dir, &name);

    let hosted = host_shell(&socket_dir, name.clone(), cwd, program_and_args);
    hosted.map(ExitCode::from).map_err(|error| {
        leave_error(&socket_dir, &ErrorReport::failed(&name, error.to_string()));
        Failure::new(format!("{COMMAND}: {error}"))
    })
}

/// Why a launch failed, worded as the launcher reports it and as its error file gives it.
#[derive(Debug, thiserror::Error)]
enum LaunchFailure {
    #[error("cannot change to directory {}: {source}", directory.display())]
    ChangeDirectory {
        directory: PathBuf,
        source: io::Error,
    },
    #[error("cannot find the recording directory {}: {source}", directory.display())]
    RecordingDirectory {
        directory: PathBuf,
        source: io::Error,
    },
    #[error("cannot find the agent-board executable: {0}; build it again with scripts/build")]
    Executable(io::Error),
    #[error(
        "the agent-board executable {} is gone; build it again with scripts/build",
        path.display()
    )]
    ExecutableGone { path: PathBuf },
    #[error("cannot read the current directory: {0}")]
    CurrentDirectory(io::Error),
    #[error(transparent)]
    HookSet(#[from] NoHookSet),
    #[error(transparent)]
    Host(#[from] host::LaunchError),
    #[error("{}; --host starts Claude Code on the host", NO_CAGE_PROGRAM)]
    NoCageProgram,
}

/// Refuses a location whose program the user installs separately and has not.
fn check_installed(location: SessionLocation) -> Result<(), LaunchFailure> {
    let installed = || {
        env::var_os("PATH").is_some_and(|path| find_program_in(&path, location.program()).is_some())
    };
    if location == SessionLocation::Cage && !installed() {
        return Err(LaunchFailure::NoCageProgram);
    }
    Ok(())
}

/// Leaves `report` for whoever asked for the session. A failure to is ignored: there is nobody to
/// tell, as standard error may be a closed terminal.
fn leave_error(socket_dir: &SocketDirectory, report: &ErrorReport) {
    let _ = socket_dir
        .ensure()
        .and_then(|()| error_file::write(socket_dir, report));
}

fn host_session(
    socket_dir: &SocketDirectory,
    name: Option<SessionName>,
    arguments: LaunchArguments,
) -> Result<u8, LaunchFailure> {
    let LaunchArguments {
        cwd,
        without_terminal,
        record,
        resumed_start,
        location,
        args,
    } = arguments;
    // A relative recording directory is relative to where the launcher was run.
    let record = record
        .map(|directory| {
            std::path::absolute(&directory)
                .map_err(|source| LaunchFailure::RecordingDirectory { directory, source })
        })
        .transpose()?;
    change_directory(cwd.as_deref())?;
    let trampoline = own_executable()?;
    let directory = env::current_dir().map_err(LaunchFailure::CurrentDirectory)?;
    let naming = match name {
        Some(name) => SessionNaming::Given(name),
        None => SessionNaming::from_directory(&directory),
    };

    let agent_board = Checkout::of_binary(&trampoline).agent_board();
    let prepare = program::prepare(location, &args, &directory, socket_dir, agent_board)?;
    check_installed(location)?;

    Ok(host::launch(LaunchOptions {
        naming,
        socket_dir: socket_dir.clone(),
        program: location.program().into(),
        prepare,
        trampoline,
        record,
        location,
        directory,
        session_host_pids: procfs::self_and_ancestors(std::process::id(), procfs::parent),
        resumed_start,
        without_terminal,
    })?)
}

fn host_shell(
    socket_dir: &SocketDirectory,
    name: SessionName,
    cwd: Option<&Path>,
    program_and_args: Vec<OsString>,
) -> Result<u8, LaunchFailure> {
    change_directory(cwd)?;
    let (program, args) = split_program(program_and_args);
    Ok(host::launch_shell(ShellOptions {
        name,
        socket_dir: socket_dir.clone(),
        program,
        args,
        trampoline: own_executable()?,
        directory: env::current_dir().map_err(LaunchFailure::CurrentDirectory)?,
        session_host_pids: procfs::self_and_ancestors(std::process::id(), procfs::parent),
    })?)
}

/// Enters the directory a session is to run in, when one is given.
fn change_directory(cwd: Option<&Path>) -> Result<(), LaunchFailure> {
    let Some(directory) = cwd else {
        return Ok(());
    };
    env::set_current_dir(directory).map_err(|source| LaunchFailure::ChangeDirectory {
        directory: directory.to_owned(),
        source,
    })
}

/// The program, the first of `program_and_args`, and its arguments. The command line always names a
/// program.
fn split_program(program_and_args: Vec<OsString>) -> (OsString, Vec<OsString>) {
    let mut words = program_and_args.into_iter();
    (words.next().unwrap_or_default(), words.collect())
}

/// The path of the running binary, by which the session host and the session's hooks run it again.
fn own_executable() -> Result<PathBuf, LaunchFailure> {
    let path = env::current_exe().map_err(LaunchFailure::Executable)?;
    // The kernel still gives a path for a binary that was removed or replaced since it was started.
    if path.is_file() {
        Ok(path)
    } else {
        Err(LaunchFailure::ExecutableGone { path })
    }
}

/// Prints the running controllable sessions, or says that there are none.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, when the directory of the control sockets
/// cannot be read, and when the listing cannot be written.
pub fn run_list() -> Result<ExitCode, Failure> {
    refuse_in_cage("list", CAGE_CANNOT_REACH_SESSIONS)?;
    let socket_dir = socket_directory("list")?;

    let listed = client::run(list::list(&socket_dir))
        .map_err(|error: ListError| Failure::new(format!("list: {error}")))?;
    writeln!(io::stdout().lock(), "{}", listing(&listed))
        .map_err(|error| Failure::new(format!("list: cannot write the listing: {error}")))?;
    Ok(ExitCode::SUCCESS)
}

/// Joins session `name` as its desktop viewer, and returns the exit status of the viewer.
///
/// With `opening`, the word of the opening of a window that this belongs to, it joins only when it
/// can take the mark of that opening. Where there is none, the board gave the window up: this says
/// so and succeeds, so that the terminal closes.
///
/// The terminal's input may still be read by a thread of the library afterwards, so the process
/// must exit without reading it.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, for a name or a word that is not valid, when
/// the mark cannot be taken for another reason than that there is none, and when the session cannot
/// be joined.
pub fn run_attach(name: &str, opening: Option<&str>) -> Result<ExitCode, Failure> {
    refuse_in_cage("attach", CAGE_CANNOT_REACH_SESSIONS)?;
    let socket_dir = socket_directory("attach")?;
    let name = session_name("attach", name)?;
    let opening = opening
        .map(str::parse::<OpeningWord>)
        .transpose()
        .map_err(|error| Failure::new(format!("attach: {error}")))?;

    if let Some(word) = opening {
        let taken = opening_mark::remove(&socket_dir, &word).map_err(|error| {
            Failure::new(format!("attach: cannot take the opening mark: {error}"))
        })?;
        if taken == Removal::NotThere {
            writeln!(io::stdout().lock(), "{GIVEN_UP}").map_err(|error| {
                Failure::new(format!("attach: cannot write the result: {error}"))
            })?;
            return Ok(ExitCode::SUCCESS);
        }
    }

    let code = attach::attach(AttachOptions { socket_dir, name })
        .map_err(|error| Failure::new(format!("attach: {error}")))?;
    Ok(ExitCode::from(code))
}

/// Makes session `name` let go of its desktop viewers, and says how many it let go.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, for a name that is not valid, and when the
/// session cannot be asked.
pub fn run_detach(name: &str) -> Result<ExitCode, Failure> {
    refuse_in_cage("detach", CAGE_CANNOT_REACH_SESSIONS)?;
    let socket_dir = socket_directory("detach")?;
    let name = session_name("detach", name)?;

    let let_go = detach::detach(&socket_dir, &name)
        .map_err(|error| Failure::new(format!("detach: {error}")))?;
    writeln!(io::stdout().lock(), "{}", detached(&name, let_go))
        .map_err(|error| Failure::new(format!("detach: cannot write the result: {error}")))?;
    Ok(ExitCode::SUCCESS)
}

/// Ends the sessions called `names`, or with `all` every session whose control socket is there now,
/// all at the same time, and says how each fared once every one has. The status is 0 when every
/// session ended. With `force`, a session that cannot be ended in the ordinary way because of its
/// session host has that ended instead.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, when the directory of the control sockets
/// cannot be read, when a session cannot be ended or a name is not valid (after the others have
/// been dealt with, having said so), and when the result cannot be written.
pub fn run_kill(names: &[String], all: bool, force: bool) -> Result<ExitCode, Failure> {
    refuse_in_cage("kill", CAGE_CANNOT_REACH_SESSIONS)?;
    let socket_dir = socket_directory("kill")?;
    let podman = Podman::find(env::var_os("PATH").as_deref());
    let killer = Killer {
        dir: &socket_dir,
        timings: EndTimings::default(),
        force: force.then(ForceTimings::default),
        podman: podman.as_ref(),
    };

    let outcomes = if all {
        let sessions = socket_dir.sessions().map_err(|error| {
            Failure::new(format!(
                "kill: cannot read the control socket directory: {error}"
            ))
        })?;
        client::run(async { Ok(killer.end_all(sessions).await) })
    } else {
        client::run(async { Ok(killer.end_named(names).await) })
    }
    .map_err(|error: ClientError| Failure::new(format!("kill: {error}")))?;

    if all && outcomes.is_empty() {
        writeln!(io::stdout().lock(), "{NO_SESSIONS}")
            .map_err(|error| Failure::new(format!("kill: cannot write the result: {error}")))?;
        return Ok(ExitCode::SUCCESS);
    }
    let mut stdout = io::stdout().lock();
    let mut failed = false;
    for outcome in &outcomes {
        match outcome {
            Ok((name, how)) => writeln!(stdout, "{}", killed(name, *how, killer.timings.grace))
                .map_err(|error| Failure::new(format!("kill: cannot write the result: {error}")))?,
            Err(reason) => {
                failed = true;
                let _ = writeln!(io::stderr(), "{}", kill_failure(reason));
            }
        }
    }
    if failed {
        Err(Failure::silent(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

/// How one session asked to end fared: its name and how it ended, or what went wrong.
type Outcome = Result<(SessionName, EndedByForce), String>;

/// A session that was not ended.
struct NotEnded {
    name: SessionName,
    error: ForceError,
}

impl NotEnded {
    fn was_not_there(&self) -> bool {
        matches!(self.error, ForceError::Ending(EndError::UnknownName { .. }))
    }
}

impl fmt::Display for NotEnded {
    /// The error, and where only `--force` would have helped, that it does.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { name, error } = self;
        write!(formatter, "{error}")?;
        match error {
            ForceError::Ending(ending) if ending.needs_force() => {
                write!(formatter, "; 'agent-board kill --force {name}' ends it")
            }
            _ => Ok(()),
        }
    }
}

/// Ends sessions of one control socket directory.
struct Killer<'a> {
    dir: &'a SocketDirectory,
    timings: EndTimings,
    /// Set when a session host that stands in the way may be ended itself.
    force: Option<ForceTimings>,
    podman: Option<&'a Podman>,
}

impl Killer<'_> {
    async fn end(&self, name: SessionName) -> Result<(SessionName, EndedByForce), NotEnded> {
        let ended = match self.force {
            Some(force) => {
                end::end_session_by_force(self.dir, &name, self.timings, force, self.podman).await
            }
            None => end::end_session(self.dir, &name, self.timings, self.podman)
                .await
                .map(EndedByForce::Ordinarily)
                .map_err(ForceError::from),
        };
        match ended {
            Ok(ended) => Ok((name, ended)),
            Err(error) => Err(NotEnded { name, error }),
        }
    }

    /// Ends the sessions of `names`, each once, and returns the outcomes in the order of the
    /// names. A name that is not valid is an outcome like any other.
    async fn end_named(&self, names: &[String]) -> Vec<Outcome> {
        let mut seen = HashSet::new();
        let endings =
            names
                .iter()
                .filter(|name| seen.insert(name.as_str()))
                .map(|name| async move {
                    match name.parse() {
                        Ok(name) => self.end(name).await.map_err(|failed| failed.to_string()),
                        Err(error) => Err(error.to_string()),
                    }
                });
        join_all(endings).await
    }

    /// Ends `sessions`, and returns the outcomes in their order, without those of sessions that
    /// were not there to end: a leftover socket, or a session that went in the meantime.
    async fn end_all(&self, sessions: Vec<SessionName>) -> Vec<Outcome> {
        join_all(sessions.into_iter().map(|name| self.end(name)))
            .await
            .into_iter()
            .filter(|result| !result.as_ref().is_err_and(NotEnded::was_not_there))
            .map(|result| result.map_err(|failed| failed.to_string()))
            .collect()
    }
}

/// Runs the program, the first of `program_and_args`, with the rest as its arguments and `slave`
/// as its terminal. It only returns a failure: the message is meant for the pseudo-terminal, which
/// is where the trampoline's standard error is.
///
/// # Errors
///
/// Always: exit status 127 when the program is not found and 126 otherwise.
pub fn run_pty_trampoline(
    slave: &Path,
    program_and_args: Vec<OsString>,
    program_pid: ProgramPid,
) -> Result<ExitCode, Failure> {
    let (program, args) = split_program(program_and_args);
    let error = pty::run_trampoline(slave, &program, &args, program_pid);
    Err(Failure::with_code(
        format!("cannot start {}: {error}", program.display()),
        trampoline_exit_code(&error),
    ))
}

/// Runs the terminal guard of a session host until the session host releases it or dies, and
/// returns its exit status.
pub fn run_terminal_guard() -> ExitCode {
    ExitCode::from(host::run_terminal_guard())
}

fn trampoline_exit_code(error: &io::Error) -> u8 {
    if error.kind() == io::ErrorKind::NotFound {
        NOT_FOUND_EXIT
    } else {
        NOT_RUNNABLE_EXIT
    }
}

fn socket_directory(command: &str) -> Result<SocketDirectory, Failure> {
    SocketDirectory::from_lookup(|name| env::var_os(name)).map_err(|error| match error {
        SocketDirectoryError::NoRuntimeDirectory => Failure::new(format!(
            "{command}: $XDG_RUNTIME_DIR is not set, and the sessions' control sockets live there"
        )),
    })
}

fn session_name(command: &str, name: &str) -> Result<SessionName, Failure> {
    name.parse()
        .map_err(|error| Failure::new(format!("{command}: {error}")))
}

/// What `detach` says once session `name` has let go of `desktop_viewers` desktop viewers.
fn detached(name: &SessionName, desktop_viewers: u32) -> String {
    let let_go = match desktop_viewers {
        0 => "it had no desktop viewer".to_owned(),
        1 => "1 desktop viewer let go".to_owned(),
        count => format!("{count} desktop viewers let go"),
    };
    format!("session {name} carries on; {let_go}")
}

/// What `kill` says once session `name` has ended the way `how` says, where `grace` is how long
/// the program was given to end by itself.
fn killed(name: &SessionName, how: EndedByForce, grace: Duration) -> String {
    match how {
        EndedByForce::Ordinarily(Ended::Politely | Ended::AlreadyEnding) => {
            format!("session {name} ended")
        }
        EndedByForce::Ordinarily(Ended::ByForce) => format!(
            "session {name} ended; it was killed after {} seconds",
            grace.as_secs()
        ),
        EndedByForce::SessionHostEnded => format!(
            "session {name} ended by force; its program lost its terminal and normally ends with \
             it, but a cage session's container may still run"
        ),
    }
}

/// What `kill` says on standard error of a session that did not end, or a name that is no session.
fn kill_failure(reason: &str) -> String {
    format!("agent-board: kill: {reason}")
}

/// The listing: a header and a line per session with its columns padded to the widest entry, or
/// the statement that there is no session.
fn listing(listed: &[Listed]) -> String {
    if listed.is_empty() {
        return NO_SESSIONS.to_owned();
    }
    let header = ["NAME", "KIND", "WHERE", "SIZE", "VIEWERS", "DIRECTORY"].map(str::to_owned);
    let rows: Vec<[String; 6]> = std::iter::once(header)
        .chain(listed.iter().map(row))
        .collect();
    let widths: [usize; 5] = std::array::from_fn(|column| {
        rows.iter()
            .map(|row| row[column].chars().count())
            .max()
            .unwrap_or_default()
    });
    rows.iter()
        .map(|row| {
            let padded = row
                .iter()
                .zip(widths)
                .map(|(cell, width)| format!("{cell:<width$}"));
            padded
                .chain(std::iter::once(row[5].clone()))
                .collect::<Vec<_>>()
                .join(COLUMN_GAP)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The cells of one session; a session that cannot be described says why in the last one.
fn row(listed: &Listed) -> [String; 6] {
    let name = listed.name.to_string();
    match &listed.state {
        ListedState::Running(info) => [
            name,
            info.kind.to_string(),
            info.location.to_string(),
            format!("{}x{}", info.size.cols, info.size.rows),
            viewers(info.viewers.iter().map(|viewer| viewer.kind)),
            info.directory.clone(),
        ],
        state => unavailable(name, unavailable_reason(state).unwrap_or_default()),
    }
}

fn unavailable(name: String, reason: String) -> [String; 6] {
    let [kind, location, size, viewers] = std::array::from_fn(|_| "-".to_owned());
    [name, kind, location, size, viewers, reason]
}

/// `none`, or the number of desktop viewers and of browser viewers that there are.
fn viewers(kinds: impl Iterator<Item = ViewerKind>) -> String {
    let (desktop, browser) = kinds.fold((0, 0), |(desktop, browser), kind| match kind {
        ViewerKind::Desktop => (desktop + 1, browser),
        ViewerKind::Browser => (desktop, browser + 1),
    });
    let counts: Vec<String> = [(desktop, "desktop"), (browser, "browser")]
        .into_iter()
        .filter(|&(count, _)| count > 0)
        .map(|(count, kind)| format!("{count} {kind}"))
        .collect();
    if counts.is_empty() {
        "none".to_owned()
    } else {
        counts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use board_session_host::Size;
    use board_session_host::protocol::{SessionInfo, SessionKind, ViewerInfo};

    use super::*;

    fn name(value: &str) -> SessionName {
        value.parse().expect("a session name")
    }

    fn running(
        session: &str,
        location: SessionLocation,
        size: Size,
        kinds: &[ViewerKind],
        directory: &str,
    ) -> Listed {
        Listed {
            name: name(session),
            state: ListedState::Running(SessionInfo {
                name: session.to_owned(),
                kind: SessionKind::Claude,
                location,
                directory: directory.to_owned(),
                program_pid: 4242,
                session_host_pids: vec![4240],
                size,
                viewers: kinds
                    .iter()
                    .zip(0..)
                    .map(|(&kind, id)| ViewerInfo {
                        id,
                        kind,
                        launching: id == 0,
                    })
                    .collect(),
                size_owner: Some(0),
                takes_deliveries: false,
                resumed_start: None,
            }),
        }
    }

    fn unlisted(session: &str, state: ListedState) -> Listed {
        Listed {
            name: name(session),
            state,
        }
    }

    #[test]
    fn no_sessions_are_said_so() {
        assert_eq!(listing(&[]), "no controllable sessions are running");
    }

    #[test]
    fn sessions_are_listed_in_columns_padded_to_the_widest_entry() {
        let listed = [
            running(
                "api",
                SessionLocation::Cage,
                Size {
                    cols: 113,
                    rows: 53,
                },
                &[ViewerKind::Desktop],
                "/home/user/code/api",
            ),
            running(
                "docs",
                SessionLocation::Host,
                Size { cols: 98, rows: 53 },
                &[
                    ViewerKind::Desktop,
                    ViewerKind::Desktop,
                    ViewerKind::Browser,
                ],
                "/home/user/code/docs",
            ),
            unlisted("old", ListedState::Incompatible { versions: vec![0] }),
            unlisted("stuck", ListedState::NotAnswering),
            unlisted(
                "odd",
                ListedState::Unreadable("it closed without describing the session".to_owned()),
            ),
        ];

        let expected = "\
NAME   KIND    WHERE  SIZE    VIEWERS               DIRECTORY
api    claude  cage   113x53  1 desktop             /home/user/code/api
docs   claude  host   98x53   2 desktop, 1 browser  /home/user/code/docs
old    -       -      -       -                     cannot be reached: started by an agent-board that speaks protocol version 0; this one speaks 1
stuck  -       -      -       -                     not answering
odd    -       -      -       -                     cannot be read: it closed without describing the session";
        assert_eq!(listing(&listed), expected);
    }

    #[test]
    fn a_session_host_that_offers_several_versions_says_so() {
        let row = row(&unlisted(
            "new",
            ListedState::Incompatible {
                versions: vec![2, 3],
            },
        ));

        assert_eq!(
            row[5],
            "cannot be reached: started by an agent-board that speaks protocol versions 2, 3; \
             this one speaks 1"
        );
    }

    #[test]
    fn viewers_are_counted_by_kind() {
        use ViewerKind::{Browser, Desktop};

        assert_eq!(viewers([].into_iter()), "none");
        assert_eq!(viewers([Desktop].into_iter()), "1 desktop");
        assert_eq!(viewers([Browser, Browser].into_iter()), "2 browser");
        assert_eq!(
            viewers([Browser, Desktop, Desktop].into_iter()),
            "2 desktop, 1 browser"
        );
    }

    #[test]
    fn a_detach_says_how_many_desktop_viewers_were_let_go() {
        let work = name("work");

        assert_eq!(
            detached(&work, 0),
            "session work carries on; it had no desktop viewer"
        );
        assert_eq!(
            detached(&work, 1),
            "session work carries on; 1 desktop viewer let go"
        );
        assert_eq!(
            detached(&work, 2),
            "session work carries on; 2 desktop viewers let go"
        );
    }

    #[test]
    fn a_session_that_ended_on_its_own_or_politely_is_said_to_have_ended() {
        let work = name("work");
        let grace = Duration::from_secs(10);

        for how in [Ended::Politely, Ended::AlreadyEnding] {
            assert_eq!(
                killed(&work, EndedByForce::Ordinarily(how), grace),
                "session work ended",
                "{how:?}"
            );
        }
    }

    #[test]
    fn a_session_that_was_killed_says_after_how_many_seconds() {
        let work = name("work");

        assert_eq!(
            killed(
                &work,
                EndedByForce::Ordinarily(Ended::ByForce),
                Duration::from_secs(10)
            ),
            "session work ended; it was killed after 10 seconds"
        );
        assert_eq!(
            killed(
                &work,
                EndedByForce::Ordinarily(Ended::ByForce),
                Duration::from_millis(2500)
            ),
            "session work ended; it was killed after 2 seconds"
        );
    }

    #[test]
    fn a_session_whose_session_host_was_ended_says_what_nobody_checked() {
        assert_eq!(
            killed(
                &name("work"),
                EndedByForce::SessionHostEnded,
                Duration::from_secs(10)
            ),
            "session work ended by force; its program lost its terminal and normally ends with \
             it, but a cage session's container may still run"
        );
    }

    #[test]
    fn only_an_ordinary_ending_that_needs_force_names_it() {
        let work = name("work");
        let said = |error: ForceError| {
            NotEnded {
                name: work.clone(),
                error,
            }
            .to_string()
        };

        assert_eq!(
            said(EndError::StillThere { name: work.clone() }.into()),
            "session work has not ended: its control socket is still there; \
             'agent-board kill --force work' ends it"
        );
        assert_eq!(
            said(EndError::UnknownName { name: work.clone() }.into()),
            "there is no session named work"
        );
        assert_eq!(
            said(ForceError::NotSignalled {
                ending: EndError::NotAnswering { name: work.clone() },
                found: "no process holds its name".to_owned(),
            }),
            "nothing answers on the control socket of session work; no process was signalled: \
             no process holds its name"
        );
    }

    #[test]
    fn a_failure_of_kill_is_said_with_the_program_and_the_command() {
        assert_eq!(
            kill_failure("there is no session named api"),
            "agent-board: kill: there is no session named api"
        );
    }

    #[test]
    fn a_program_that_is_not_found_exits_127_and_any_other_failure_126() {
        let not_found = io::Error::from(io::ErrorKind::NotFound);
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);

        assert_eq!(trampoline_exit_code(&not_found), 127);
        assert_eq!(trampoline_exit_code(&denied), 126);
    }

    #[test]
    fn an_invalid_session_name_is_reported_with_its_command_and_reason() {
        let failure = session_name("attach", "a/b").expect_err("not a name");

        assert_eq!(
            failure.message(),
            Some("attach: a session name may only hold letters, digits, '.', '_' and '-'")
        );
    }
}
