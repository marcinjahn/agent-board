//! The session-host commands: `launch`, `attach` and the internal `pty-trampoline` and `terminal-guard`.
//!
//! They work on the control sockets in the runtime directory and never on a board server, so none
//! of them needs a [`Context`](crate::context::Context).

use std::env;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use board_session_host::attach::{self, AttachOptions};
use board_session_host::host::{self, LaunchOptions};
use board_session_host::protocol::SessionLocation;
use board_session_host::pty;
use board_session_host::socket_dir::{SessionName, SocketDirectory, SocketDirectoryError};

use crate::cage;
use crate::commands::Failure;
use crate::procfs;

/// The exit status of a shell for a program that is not found.
const NOT_FOUND_EXIT: u8 = 127;
/// The exit status of a shell for a program that cannot be run.
const NOT_RUNNABLE_EXIT: u8 = 126;
const INIT_PID: u32 = 1;

fn session_location(value: &OsStr) -> Result<SessionLocation, Failure> {
    value
        .to_str()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| {
            Failure::new(format!(
                "launch: the session location is host or cage, not {}",
                value.display()
            ))
        })
}

/// Runs the program of the session location, the first of `location_and_args`, as a controllable
/// session named `name`, which is the launcher's process ID when it is not given. The rest of
/// `location_and_args` is what the program is given. Returns the program's exit status.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, for a name or a session location that is not
/// valid, and when the session cannot be hosted.
pub fn run_launch(
    name: Option<&str>,
    record: Option<PathBuf>,
    location_and_args: Vec<OsString>,
) -> Result<ExitCode, Failure> {
    refuse_in_cage(
        "launch",
        "a cage has its own runtime directory, so its sessions could not be reached",
    )?;
    let socket_dir = socket_directory("launch")?;
    let name = session_name(
        "launch",
        &name.map_or_else(|| std::process::id().to_string(), str::to_owned),
    )?;
    let mut words = location_and_args.into_iter();
    let location = session_location(&words.next().unwrap_or_default())?;
    let args = words.collect();
    let trampoline = env::current_exe().map_err(|error| {
        Failure::new(format!(
            "launch: cannot find the session-board executable: {error}"
        ))
    })?;
    let directory = env::current_dir().map_err(|error| {
        Failure::new(format!(
            "launch: cannot read the current directory: {error}"
        ))
    })?;

    let code = host::launch(LaunchOptions {
        name,
        socket_dir,
        program: location.program().into(),
        args,
        trampoline,
        record,
        location,
        directory,
        session_host_pids: self_and_ancestors(std::process::id(), procfs::parent),
    })
    .map_err(|error| Failure::new(format!("launch: {error}")))?;
    Ok(ExitCode::from(code))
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
    refuse_in_cage(
        "attach",
        "a cage cannot reach the sessions' control sockets",
    )?;
    let socket_dir = socket_directory("attach")?;
    let name = session_name("attach", name)?;

    let code = attach::attach(AttachOptions { socket_dir, name })
        .map_err(|error| Failure::new(format!("attach: {error}")))?;
    Ok(ExitCode::from(code))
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
            "{command} runs on the host, not inside a cage: {reason}; run it in a terminal on the \
             host"
        )));
    }
    Ok(())
}

fn socket_directory(command: &str) -> Result<SocketDirectory, Failure> {
    SocketDirectory::from_lookup(|name| env::var_os(name)).map_err(|error| match error {
        SocketDirectoryError::NoRuntimeDirectory => Failure::new(format!(
            "{command} needs $XDG_RUNTIME_DIR for the sessions' control sockets, and it is not set"
        )),
    })
}

fn session_name(command: &str, name: &str) -> Result<SessionName, Failure> {
    name.parse()
        .map_err(|error| Failure::new(format!("{command}: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_location_runs_claude_and_the_cage_location_runs_claude_cage() {
        let host = session_location(OsStr::new("host")).expect("a location");
        let cage = session_location(OsStr::new("cage")).expect("a location");

        assert_eq!(host.program(), "claude");
        assert_eq!(cage.program(), "claude-cage");
    }

    #[test]
    fn any_other_location_is_refused() {
        for value in ["", "Host", "cage ", "claude", "-x"] {
            let failure = session_location(OsStr::new(value)).expect_err("not a location");

            assert_eq!(
                failure.message(),
                Some(format!("launch: the session location is host or cage, not {value}").as_str())
            );
            assert_eq!(failure.code(), 1);
        }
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
