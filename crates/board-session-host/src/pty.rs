//! The session's pseudo-terminal and the trampoline that puts the program on it.

use std::ffi::{OsStr, OsString};
use std::io;
use std::iter;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use board_core::forwarding;
use rustix::fs::{Mode, OFlags};
use rustix::pty::OpenptFlags;
use rustix::termios::{InputModes, Termios};

use crate::Size;
use crate::terminal;

/// The hidden subcommand of the binary that runs [`run_trampoline`].
pub const TRAMPOLINE_COMMAND: &str = "pty-trampoline";

/// The variable that gives the program, and everything it runs, the program's process id, which
/// tells the program a session host started from a process it runs.
///
/// Its name starts with `CLAUDE_` because agent-cage passes every such variable into the cage, so
/// `claude` inside a cage the session host started has it as well.
pub const PROGRAM_PID_VARIABLE: &str = "CLAUDE_AGENT_BOARD_PROGRAM_PID";

/// The option of [`TRAMPOLINE_COMMAND`] for a program that is not given its process id.
pub const WITHOUT_PROGRAM_PID_OPTION: &str = "--without-program-pid";

/// What the program finds in [`PROGRAM_PID_VARIABLE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramPid {
    /// Its own process id.
    Given,
    /// Nothing, also when the session host itself was given one: the program is no session of the
    /// board, and neither is anything it runs.
    Withheld,
}

/// [`PROGRAM_PID_VARIABLE`], and its old name for what still reads that one.
fn program_pid_names() -> impl Iterator<Item = String> {
    iter::once(PROGRAM_PID_VARIABLE.to_owned())
        .chain(forwarding::old_variable(PROGRAM_PID_VARIABLE))
}

/// The variables that give a program its process id `pid`.
fn program_pid_variables(pid: u32) -> Vec<(String, String)> {
    program_pid_names()
        .map(|variable| (variable, pid.to_string()))
        .collect()
}

/// The master side of a session's pseudo-terminal, and the path of its slave side.
///
/// The session host never opens the slave itself. Once every process that holds it has closed it,
/// reading the master fails with `EIO` or returns no bytes.
#[derive(Debug)]
pub struct Pty {
    master: OwnedFd,
    slave: PathBuf,
}

impl Pty {
    /// Opens a pseudo-terminal of the given size.
    ///
    /// # Errors
    ///
    /// Fails when the system cannot allocate a pseudo-terminal or set its size.
    pub fn open(size: Size) -> io::Result<Self> {
        let pty = Self::allocate()?;
        terminal::set_window_size(pty.master.as_fd(), size)?;
        Ok(pty)
    }

    /// Opens a pseudo-terminal of the given size whose settings start as `settings`, so that a
    /// program on it begins with the terminal the launcher was started in.
    ///
    /// # Errors
    ///
    /// Fails when the system cannot allocate a pseudo-terminal or apply the settings or the size.
    pub fn open_with_settings(size: Size, settings: &Termios) -> io::Result<Self> {
        Self::allocate()?.start_with(size, settings)
    }

    /// Opens a pseudo-terminal of the given size for a session that no terminal launched: with the
    /// kernel's default settings and `iutf8`, which makes erasing in a line typed at the program
    /// remove whole characters.
    ///
    /// # Errors
    ///
    /// Fails when the system cannot allocate a pseudo-terminal or apply the settings or the size.
    pub fn open_with_default_settings(size: Size) -> io::Result<Self> {
        let pty = Self::allocate()?;
        let mut settings = terminal::settings(pty.master.as_fd())?;
        settings.input_modes |= InputModes::IUTF8;
        pty.start_with(size, &settings)
    }

    fn start_with(self, size: Size, settings: &Termios) -> io::Result<Self> {
        // The settings are applied through the master, as the size is, and not through an
        // opened slave: once the last descriptor of a slave that was opened closes, reading the
        // master fails with `EIO` until the program opens the slave again.
        terminal::apply_settings(self.master.as_fd(), settings)?;
        terminal::set_window_size(self.master.as_fd(), size)?;
        Ok(self)
    }

    fn allocate() -> io::Result<Self> {
        let master =
            rustix::pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
        rustix::pty::grantpt(&master)?;
        rustix::pty::unlockpt(&master)?;
        let slave = PathBuf::from(OsStr::from_bytes(
            rustix::pty::ptsname(&master, Vec::new())?.to_bytes(),
        ));
        Ok(Self { master, slave })
    }

    #[must_use]
    pub fn master(&self) -> BorrowedFd<'_> {
        self.master.as_fd()
    }

    #[must_use]
    pub fn into_master(self) -> OwnedFd {
        self.master
    }

    #[must_use]
    pub fn slave_path(&self) -> &Path {
        &self.slave
    }

    /// `<trampoline> pty-trampoline <slave> -- <program> [args...]` with null standard streams, so
    /// that the trampoline never holds the launching terminal. The caller may add environment or a
    /// working directory and spawns it.
    ///
    /// It must not be made a process group leader: `setsid` fails for one.
    #[must_use]
    pub fn program_command(
        &self,
        trampoline: &Path,
        program: &OsStr,
        args: &[OsString],
    ) -> Command {
        self.trampoline_command(trampoline, &[], program, args)
    }

    /// Like [`program_command`](Self::program_command), for a program that is not given its
    /// process id: [`WITHOUT_PROGRAM_PID_OPTION`] precedes the slave.
    #[must_use]
    pub fn program_command_without_pid(
        &self,
        trampoline: &Path,
        program: &OsStr,
        args: &[OsString],
    ) -> Command {
        self.trampoline_command(trampoline, &[WITHOUT_PROGRAM_PID_OPTION], program, args)
    }

    fn trampoline_command(
        &self,
        trampoline: &Path,
        options: &[&str],
        program: &OsStr,
        args: &[OsString],
    ) -> Command {
        let mut command = Command::new(trampoline);
        command
            .arg(TRAMPOLINE_COMMAND)
            .args(options)
            .arg(&self.slave)
            .arg("--")
            .arg(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }
}

/// Runs in the trampoline process: makes `slave` the controlling terminal and the standard streams
/// of a new session, then replaces the process with `program`, resolved on `PATH`. The process
/// keeps its id, so the one given in [`PROGRAM_PID_VARIABLE`] is the program's.
///
/// Returns only on failure.
#[must_use]
pub fn run_trampoline(
    slave: &Path,
    program: &OsStr,
    args: &[OsString],
    program_pid: ProgramPid,
) -> io::Error {
    if let Err(error) = attach_slave(slave) {
        return error;
    }
    let mut command = Command::new(program);
    command.args(args);
    match program_pid {
        ProgramPid::Given => {
            command.envs(program_pid_variables(std::process::id()));
        }
        ProgramPid::Withheld => {
            for variable in program_pid_names() {
                command.env_remove(variable);
            }
        }
    }
    command.exec()
}

fn attach_slave(slave: &Path) -> io::Result<()> {
    rustix::process::setsid()?;
    // Without O_NOCTTY, opening a terminal makes it the controlling terminal of a session leader
    // that has none.
    let slave = rustix::fs::open(slave, OFlags::RDWR, Mode::empty())?;
    rustix::stdio::dup2_stdin(&slave)?;
    rustix::stdio::dup2_stdout(&slave)?;
    rustix::stdio::dup2_stderr(&slave)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;
    use rustix::termios::LocalModes;

    const SIZE: Size = Size { cols: 97, rows: 31 };

    #[test]
    fn opening_a_pty_sets_its_size_and_exposes_the_slave() {
        let pty = Pty::open(SIZE).expect("a pty opens");

        let size = terminal::window_size(pty.master()).expect("the master has a size");

        assert_eq!(size, SIZE);
        assert!(pty.slave_path().exists());
    }

    #[test]
    fn a_pty_opened_with_settings_starts_with_them() {
        let default = Pty::open(SIZE).expect("a pty opens");
        let mut settings = terminal::settings(open_slave(&default).as_fd()).expect("settings");
        settings.input_modes.toggle(InputModes::IUTF8);
        settings.local_modes.toggle(LocalModes::ECHO);

        let pty = Pty::open_with_settings(SIZE, &settings).expect("a pty opens");

        let slave = open_slave(&pty);
        let applied = terminal::settings(slave.as_fd()).expect("settings");
        assert!(test_support::same_settings(&applied, &settings));
        let untouched = terminal::settings(open_slave(&default).as_fd()).expect("settings");
        assert!(!test_support::same_settings(&applied, &untouched));
        assert_eq!(
            terminal::window_size(pty.master()).expect("a size"),
            SIZE,
            "the size is set as well"
        );
    }

    #[test]
    fn a_pty_with_default_settings_differs_from_the_kernels_only_in_reading_utf8() {
        let kernel = Pty::open(SIZE).expect("a pty opens");
        let mut expected = terminal::settings(open_slave(&kernel).as_fd()).expect("settings");
        assert!(!expected.input_modes.contains(InputModes::IUTF8));
        expected.input_modes |= InputModes::IUTF8;

        let pty = Pty::open_with_default_settings(SIZE).expect("a pty opens");

        let applied = terminal::settings(open_slave(&pty).as_fd()).expect("settings");
        assert!(test_support::same_settings(&applied, &expected));
        assert_eq!(terminal::window_size(pty.master()).expect("a size"), SIZE);
    }

    #[test]
    fn a_pty_opened_with_settings_is_not_hung_up_before_a_program_opens_the_slave() {
        let default = Pty::open(SIZE).expect("a pty opens");
        let settings = terminal::settings(open_slave(&default).as_fd()).expect("settings");
        let pty = Pty::open_with_settings(SIZE, &settings).expect("a pty opens");
        let flags = rustix::fs::fcntl_getfl(pty.master()).expect("the master's flags");
        rustix::fs::fcntl_setfl(pty.master(), flags | OFlags::NONBLOCK).expect("non-blocking");

        let read = rustix::io::read(pty.master(), &mut [0; 16]);

        assert_eq!(read, Err(rustix::io::Errno::AGAIN));
    }

    #[test]
    fn the_program_command_runs_the_trampoline_with_the_slave_and_the_program() {
        let pty = Pty::open(SIZE).expect("a pty opens");
        let args = [
            OsString::from("--flag"),
            OsString::from("--"),
            OsString::from("value"),
        ];

        let command =
            pty.program_command(Path::new("/opt/agent-board"), OsStr::new("claude"), &args);

        assert_eq!(command.get_program(), "/opt/agent-board");
        let arguments: Vec<&OsStr> = command.get_args().collect();
        assert_eq!(
            arguments,
            [
                OsStr::new(TRAMPOLINE_COMMAND),
                pty.slave_path().as_os_str(),
                OsStr::new("--"),
                OsStr::new("claude"),
                OsStr::new("--flag"),
                OsStr::new("--"),
                OsStr::new("value"),
            ]
        );
    }

    #[test]
    fn a_program_is_given_its_process_id_under_both_names() {
        assert_eq!(
            program_pid_variables(42),
            [
                ("CLAUDE_AGENT_BOARD_PROGRAM_PID", "42"),
                ("CLAUDE_SESSION_BOARD_PROGRAM_PID", "42"),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
        );
    }

    fn open_slave(pty: &Pty) -> OwnedFd {
        rustix::fs::open(
            pty.slave_path(),
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .expect("the slave opens")
    }
}
