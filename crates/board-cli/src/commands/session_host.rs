//! The session-host commands: `launch`, `attach`, `resize` and the internal `pty-trampoline`.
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
use board_session_host::protocol::SizeChange;
use board_session_host::pty;
use board_session_host::resize;
use board_session_host::socket_dir::{SessionName, SocketDirectory, SocketDirectoryError};

use crate::commands::Failure;

/// The exit status of a shell for a program that is not found.
const NOT_FOUND_EXIT: u8 = 127;
/// The exit status of a shell for a program that cannot be run.
const NOT_RUNNABLE_EXIT: u8 = 126;

/// Where a controllable session runs, which decides the program it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionLocation {
    Host,
    Cage,
}

impl SessionLocation {
    fn parse(value: &OsStr) -> Result<Self, Failure> {
        match value.to_str() {
            Some("host") => Ok(Self::Host),
            Some("cage") => Ok(Self::Cage),
            _ => Err(Failure::new(format!(
                "launch: the session location is host or cage, not {}",
                value.display()
            ))),
        }
    }

    fn program(self) -> &'static str {
        match self {
            Self::Host => "claude",
            Self::Cage => "claude-cage",
        }
    }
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
    let location = SessionLocation::parse(&words.next().unwrap_or_default())?;
    let args = words.collect();
    let trampoline = env::current_exe().map_err(|error| {
        Failure::new(format!(
            "launch: cannot find the session-board executable: {error}"
        ))
    })?;

    let code = host::launch(LaunchOptions {
        name,
        socket_dir,
        program: location.program().into(),
        args,
        trampoline,
        record,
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

/// Changes the size of session `name` and prints the session size as `<cols>x<rows>`.
///
/// # Errors
///
/// Fails inside a cage, without a runtime directory, for a name that is not valid, and when the
/// session host cannot be asked.
pub fn run_resize(name: &str, change: SizeChange) -> Result<ExitCode, Failure> {
    refuse_in_cage(
        "resize",
        "a cage cannot reach the sessions' control sockets",
    )?;
    let socket_dir = socket_directory("resize")?;
    let name = session_name("resize", name)?;

    let size = resize::resize(&socket_dir, &name, change)
        .map_err(|error| Failure::new(format!("resize: {error}")))?;
    println!("{}x{}", size.cols, size.rows);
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

fn trampoline_exit_code(error: &io::Error) -> u8 {
    if error.kind() == io::ErrorKind::NotFound {
        NOT_FOUND_EXIT
    } else {
        NOT_RUNNABLE_EXIT
    }
}

/// Whether `lookup` says the process runs inside an agent cage.
fn in_cage(lookup: impl Fn(&str) -> Option<OsString>) -> bool {
    lookup("AGENT_CAGE").is_some_and(|value| !value.is_empty())
}

fn refuse_in_cage(command: &str, reason: &str) -> Result<(), Failure> {
    if in_cage(|name| env::var_os(name)) {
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

    fn lookup_of(value: Option<&'static str>) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            assert_eq!(name, "AGENT_CAGE");
            value.map(OsString::from)
        }
    }

    #[test]
    fn a_set_agent_cage_variable_means_a_cage() {
        assert!(in_cage(lookup_of(Some("1"))));
    }

    #[test]
    fn an_empty_or_unset_agent_cage_variable_means_the_host() {
        assert!(!in_cage(lookup_of(Some(""))));
        assert!(!in_cage(lookup_of(None)));
    }

    #[test]
    fn the_host_location_runs_claude_and_the_cage_location_runs_claude_cage() {
        let host = SessionLocation::parse(OsStr::new("host")).expect("a location");
        let cage = SessionLocation::parse(OsStr::new("cage")).expect("a location");

        assert_eq!(host.program(), "claude");
        assert_eq!(cage.program(), "claude-cage");
    }

    #[test]
    fn any_other_location_is_refused() {
        for value in ["", "Host", "cage ", "claude", "-x"] {
            let failure = SessionLocation::parse(OsStr::new(value)).expect_err("not a location");

            assert_eq!(
                failure.message(),
                Some(format!("launch: the session location is host or cage, not {value}").as_str())
            );
            assert_eq!(failure.code(), 1);
        }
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
