//! The session-host commands: `launch`, `list`, `attach`, `detach` and the internal
//! `pty-trampoline` and `terminal-guard`.
//!
//! They work on the control sockets in the runtime directory and never on a board server, so none
//! of them needs a [`Context`](crate::context::Context).

use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use board_session_host::attach::{self, AttachOptions};
use board_session_host::detach;
use board_session_host::error_file::{self, ErrorReport};
use board_session_host::host::{self, LaunchOptions};
use board_session_host::list::{self, Listed, ListedState};
use board_session_host::protocol::{SUPPORTED_VERSIONS, SessionLocation, ViewerKind};
use board_session_host::pty;
use board_session_host::socket_dir::{
    SessionName, SessionNaming, SocketDirectory, SocketDirectoryError,
};

use crate::cage;
use crate::commands::Failure;
use crate::procfs;

/// The exit status of a shell for a program that is not found.
const NOT_FOUND_EXIT: u8 = 127;
/// The exit status of a shell for a program that cannot be run.
const NOT_RUNNABLE_EXIT: u8 = 126;
const INIT_PID: u32 = 1;
/// Why `list`, `attach` and `detach` are refused inside a cage.
const CAGE_CANNOT_REACH_SESSIONS: &str = "a cage cannot reach the sessions' control sockets";
/// What `list` says when there is no session to list.
const NO_SESSIONS: &str = "no controllable sessions are running";
/// Separates the columns of the listing.
const COLUMN_GAP: &str = "  ";

/// Runs the program of `location`, given `args`, as a controllable session, in the directory
/// `cwd` or else the one the launcher runs in. The session is named `name`, or after that
/// directory when it is not given. Returns the program's exit status.
///
/// A launcher given a name leaves its error in the error file of that name when it fails, and
/// removes the one an earlier launcher of the name left.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, for a name that is not valid, when the
/// directory cannot be entered, and when the session cannot be hosted.
pub fn run_launch(
    name: Option<&str>,
    cwd: Option<&Path>,
    record: Option<PathBuf>,
    location: SessionLocation,
    args: Vec<OsString>,
) -> Result<ExitCode, Failure> {
    refuse_in_cage(
        "launch",
        "a cage has its own runtime directory, so its session could not be reached from the host",
    )?;
    let socket_dir = socket_directory("launch")?;
    let name = name.map(|name| session_name("launch", name)).transpose()?;
    if let Some(name) = &name {
        let _ = error_file::remove(&socket_dir, name);
    }

    let hosted = host_session(&socket_dir, name.clone(), cwd, record, location, args);
    match hosted {
        Ok(code) => Ok(ExitCode::from(code)),
        Err(error) => {
            if let Some(name) = &name {
                leave_error(&socket_dir, &ErrorReport::failed(name, error.to_string()));
            }
            Err(Failure::new(format!("launch: {error}")))
        }
    }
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
    #[error("cannot find the session-board executable: {0}")]
    Executable(io::Error),
    #[error("cannot read the current directory: {0}")]
    CurrentDirectory(io::Error),
    #[error(transparent)]
    Host(#[from] host::LaunchError),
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
    cwd: Option<&Path>,
    record: Option<PathBuf>,
    location: SessionLocation,
    args: Vec<OsString>,
) -> Result<u8, LaunchFailure> {
    // A relative recording directory is relative to where the launcher was run.
    let record = record
        .map(|directory| {
            std::path::absolute(&directory)
                .map_err(|source| LaunchFailure::RecordingDirectory { directory, source })
        })
        .transpose()?;
    if let Some(directory) = cwd {
        env::set_current_dir(directory).map_err(|source| LaunchFailure::ChangeDirectory {
            directory: directory.to_owned(),
            source,
        })?;
    }
    let trampoline = env::current_exe().map_err(LaunchFailure::Executable)?;
    let directory = env::current_dir().map_err(LaunchFailure::CurrentDirectory)?;
    let naming = match name {
        Some(name) => SessionNaming::Given(name),
        None => SessionNaming::from_directory(&directory),
    };

    Ok(host::launch(LaunchOptions {
        naming,
        socket_dir: socket_dir.clone(),
        program: location.program().into(),
        args,
        trampoline,
        record,
        location,
        directory,
        session_host_pids: self_and_ancestors(std::process::id(), procfs::parent),
    })?)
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

    let listed = list::list(&socket_dir).map_err(|error| Failure::new(format!("list: {error}")))?;
    writeln!(io::stdout().lock(), "{}", listing(&listed))
        .map_err(|error| Failure::new(format!("list: cannot write the listing: {error}")))?;
    Ok(ExitCode::SUCCESS)
}

/// Joins session `name` as its desktop viewer, and returns the exit status of the viewer.
///
/// The terminal's input may still be read by a thread of the library afterwards, so the process
/// must exit without reading it.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, for a name that is not valid, and when the
/// session cannot be joined.
pub fn run_attach(name: &str) -> Result<ExitCode, Failure> {
    refuse_in_cage("attach", CAGE_CANNOT_REACH_SESSIONS)?;
    let socket_dir = socket_directory("attach")?;
    let name = session_name("attach", name)?;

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
) -> Result<ExitCode, Failure> {
    let mut words = program_and_args.into_iter();
    let program = words.next().unwrap_or_default();
    let args: Vec<OsString> = words.collect();
    let error = pty::run_trampoline(slave, &program, &args);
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

/// `pid` followed by its ancestors, nearest first, up to and including pid 1 or the first one
/// whose parent is unknown.
fn self_and_ancestors(pid: u32, parent: impl Fn(u32) -> Option<u32>) -> Vec<u32> {
    let mut pids = vec![pid];
    let mut current = pid;
    while current != INIT_PID {
        match parent(current) {
            Some(next) if next != 0 && !pids.contains(&next) => {
                pids.push(next);
                current = next;
            }
            _ => break,
        }
    }
    pids
}

fn trampoline_exit_code(error: &io::Error) -> u8 {
    if error.kind() == io::ErrorKind::NotFound {
        NOT_FOUND_EXIT
    } else {
        NOT_RUNNABLE_EXIT
    }
}

fn refuse_in_cage(command: &str, reason: &str) -> Result<(), Failure> {
    if cage::in_this_cage() {
        return Err(Failure::new(format!(
            "{command}: this runs on the host, not inside a cage: {reason}; run it in a terminal on \
             the host"
        )));
    }
    Ok(())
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

/// The listing: a header and a line per session with its columns padded to the widest entry, or
/// the statement that there is no session.
fn listing(listed: &[Listed]) -> String {
    if listed.is_empty() {
        return NO_SESSIONS.to_owned();
    }
    let header = ["NAME", "WHERE", "SIZE", "VIEWERS", "DIRECTORY"].map(str::to_owned);
    let rows: Vec<[String; 5]> = std::iter::once(header)
        .chain(listed.iter().map(row))
        .collect();
    let widths: [usize; 4] = std::array::from_fn(|column| {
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
                .chain(std::iter::once(row[4].clone()))
                .collect::<Vec<_>>()
                .join(COLUMN_GAP)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The cells of one session; a session that cannot be described says why in the last one.
fn row(listed: &Listed) -> [String; 5] {
    let name = listed.name.to_string();
    match &listed.state {
        ListedState::Running(info) => [
            name,
            info.location.to_string(),
            format!("{}x{}", info.size.cols, info.size.rows),
            viewers(info.viewers.iter().map(|viewer| viewer.kind)),
            info.directory.clone(),
        ],
        ListedState::Incompatible { versions } => {
            let reason = format!(
                "cannot be reached: started by a session-board that speaks protocol version{} {}; \
                 this one speaks {}",
                if versions.len() == 1 { "" } else { "s" },
                join(versions),
                join(SUPPORTED_VERSIONS),
            );
            unavailable(name, reason)
        }
        ListedState::NotAnswering => unavailable(name, "not answering".to_owned()),
        ListedState::Unreadable(reason) => unavailable(name, format!("cannot be read: {reason}")),
    }
}

fn unavailable(name: String, reason: String) -> [String; 5] {
    [name, "-".to_owned(), "-".to_owned(), "-".to_owned(), reason]
}

fn join(versions: &[u16]) -> String {
    versions
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ")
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
    use board_session_host::protocol::{SessionInfo, ViewerInfo};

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
NAME   WHERE  SIZE    VIEWERS               DIRECTORY
api    cage   113x53  1 desktop             /home/user/code/api
docs   host   98x53   2 desktop, 1 browser  /home/user/code/docs
old    -      -       -                     cannot be reached: started by a session-board that speaks protocol version 0; this one speaks 1
stuck  -      -       -                     not answering
odd    -      -       -                     cannot be read: it closed without describing the session";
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
            row[4],
            "cannot be reached: started by a session-board that speaks protocol versions 2, 3; \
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
    fn the_ancestors_are_listed_nearest_first_up_to_init() {
        let parents = |pid| match pid {
            4240 => Some(4100),
            4100 => Some(4099),
            4099 => Some(1),
            1 => Some(0),
            _ => None,
        };

        assert_eq!(self_and_ancestors(4240, parents), [4240, 4100, 4099, 1]);
    }

    #[test]
    fn the_ancestors_end_at_an_unknown_parent_or_a_loop() {
        assert_eq!(
            self_and_ancestors(30, |pid| (pid == 30).then_some(20)),
            [30, 20]
        );
        assert_eq!(
            self_and_ancestors(30, |pid| Some(if pid == 30 { 20 } else { 30 })),
            [30, 20]
        );
        assert_eq!(self_and_ancestors(30, |_| Some(0)), [30]);
    }

    #[test]
    fn the_own_ancestors_start_with_the_own_pid_and_its_parent() {
        let pids = self_and_ancestors(std::process::id(), procfs::parent);

        assert_eq!(pids.first(), Some(&std::process::id()));
        assert_eq!(pids.get(1), Some(&std::os::unix::process::parent_id()));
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
