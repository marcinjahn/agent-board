//! The terminal guard: a process that puts the launching terminal in order again when the session
//! host is killed outright and cannot do it itself.
//!
//! The session host starts the binary as `terminal-guard` in a process group of its own, so that
//! the hang-up the kernel sends to the terminal's foreground process group when the session host
//! dies does not reach it. The guard's standard input is a pipe from the session host, its
//! standard output a pipe to it, and its standard error the launching terminal. It tells the
//! session host that it is ready by writing [`READY`], and then waits on its input: a [`RELEASED`]
//! byte means the session host restored the terminal itself, and end of file means it died.

use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use board_core::config::SESSION_KEY_VARIABLE;
use rustix::termios::Termios;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::time::timeout;

use crate::ledger::FIXED_RESET;
use crate::terminal;

/// The hidden subcommand of the binary that runs [`run_terminal_guard`].
const TERMINAL_GUARD_COMMAND: &str = "terminal-guard";

const READY: u8 = b'R';
const RELEASED: u8 = b'D';
/// How long the guard may take to start and read the terminal's settings.
const READY_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a released guard may take to exit.
const EXIT_TIMEOUT: Duration = Duration::from_secs(1);

const FAILED: u8 = 1;

/// The session host's end of a running terminal guard.
///
/// Dropping it without [`release`](Guard::release) closes the pipe, which the guard takes for the
/// death of the session host and restores the terminal.
#[derive(Debug)]
pub(super) struct Guard {
    child: Child,
    input: ChildStdin,
}

impl Guard {
    /// Starts `executable terminal-guard` on the terminal on `terminal` and waits until it is
    /// ready, which means it has read the terminal's settings.
    ///
    /// # Errors
    ///
    /// Fails when the guard cannot be started, ends, or does not report ready in time. It is
    /// released first.
    pub(super) async fn start(executable: &Path, terminal: BorrowedFd<'_>) -> io::Result<Self> {
        let mut command = Command::new(executable);
        command
            .arg(TERMINAL_GUARD_COMMAND)
            // A launch from within a session has that session's key, which is not the guard's.
            .env_remove(SESSION_KEY_VARIABLE)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(terminal.try_clone_to_owned()?));
        let mut child = tokio::process::Command::from(command).spawn()?;
        let (Some(input), Some(ready)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::Error::other("the terminal guard has no pipes"));
        };
        let guard = Self { child, input };
        match await_ready(ready).await {
            Ok(()) => Ok(guard),
            Err(error) => {
                guard.release().await;
                Err(error)
            }
        }
    }

    /// Tells the guard that the terminal has been restored, and waits briefly for it to exit.
    ///
    /// A guard that is already gone is not an error: it died with its terminal.
    pub(super) async fn release(self) {
        let Self {
            mut child,
            mut input,
        } = self;
        let _ = input.write_all(&[RELEASED]).await;
        drop(input);
        let _ = timeout(EXIT_TIMEOUT, child.wait()).await;
    }
}

async fn await_ready(mut ready: ChildStdout) -> io::Result<()> {
    let mut byte = [0];
    match timeout(READY_TIMEOUT, ready.read_exact(&mut byte)).await {
        Err(_) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "it did not get ready in time",
        )),
        Ok(Err(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
            Err(io::Error::other("it ended before it was ready"))
        }
        Ok(Err(error)) => Err(error),
        Ok(Ok(_)) if byte == [READY] => Ok(()),
        Ok(Ok(_)) => Err(io::Error::other("it did not say it was ready")),
    }
}

/// Runs in the guard process, on the standard streams the session host gave it, and returns the
/// exit code of the process.
///
/// It installs no signal handlers, never reads from the terminal and holds no descriptor besides
/// the three standard ones.
#[must_use]
pub fn run_terminal_guard() -> u8 {
    let mut terminal = io::stderr();
    let Ok(saved) = terminal::settings(terminal.as_fd()) else {
        return FAILED;
    };
    if announce_ready().is_err() {
        return FAILED;
    }
    watch(io::stdin().lock(), &saved, &mut terminal);
    0
}

/// Writes the readiness byte and closes standard output.
fn announce_ready() -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(&[READY])?;
    stdout.flush()?;
    // The standard library cannot close descriptor 1, so the pipe is replaced by the null device.
    rustix::stdio::dup2_stdout(File::open("/dev/null")?)?;
    Ok(())
}

/// Waits on `commands` and, unless the session host released the guard, puts `terminal` back to
/// the `saved` settings and writes the reset of every mode a program could have switched on.
///
/// Neither step has to succeed: once the session host is gone, the guard's process group is
/// orphaned and the kernel may refuse the settings, and the terminal may be gone as well.
fn watch(commands: impl Read, saved: &Termios, terminal: &mut (impl AsFd + Write)) {
    if released(commands) {
        return;
    }
    let _ = terminal::apply_settings(terminal.as_fd(), saved);
    let _ = terminal.write_all(FIXED_RESET);
}

/// Whether the session host sent [`RELEASED`], as opposed to closing the pipe or failing it.
fn released(commands: impl Read) -> bool {
    BufReader::new(commands)
        .bytes()
        .map_while(Result::ok)
        .any(|byte| byte == RELEASED)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;

    use rustix::fs::{Mode, OFlags};
    use rustix::io::Errno;
    use rustix::termios::LocalModes;

    use super::*;
    use crate::Size;
    use crate::pty::Pty;
    use crate::test_support;

    /// A pseudo-terminal pair: the guard's terminal is the slave and the test reads the master.
    struct TestTerminal {
        pty: Pty,
        slave: File,
        original: Termios,
    }

    impl TestTerminal {
        fn new() -> Self {
            let pty = Pty::open(Size { cols: 80, rows: 24 }).expect("a pty opens");
            let slave = File::from(
                rustix::fs::open(
                    pty.slave_path(),
                    OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .expect("the slave opens"),
            );
            let flags = rustix::fs::fcntl_getfl(pty.master()).expect("the master's flags");
            rustix::fs::fcntl_setfl(pty.master(), flags | OFlags::NONBLOCK)
                .expect("the master is made non-blocking");
            let original = terminal::settings(slave.as_fd()).expect("settings");
            Self {
                pty,
                slave,
                original,
            }
        }

        /// Puts the terminal in raw mode, as the session host does.
        fn make_raw(&self) -> Termios {
            let mut raw = self.original.clone();
            raw.make_raw();
            terminal::apply_settings(self.slave.as_fd(), &raw).expect("raw mode is set");
            raw
        }

        fn settings(&self) -> Termios {
            terminal::settings(self.slave.as_fd()).expect("settings")
        }

        /// Everything written to the terminal so far.
        fn shown(&self) -> Vec<u8> {
            let mut shown = Vec::new();
            let mut buffer = [0; 1024];
            loop {
                match rustix::io::read(self.pty.master(), &mut buffer) {
                    Ok(read) if read > 0 => shown.extend_from_slice(&buffer[..read]),
                    Err(Errno::AGAIN) | Ok(_) => return shown,
                    Err(error) => panic!("the master cannot be read: {error}"),
                }
            }
        }
    }

    fn pipe_with(bytes: &[u8]) -> io::PipeReader {
        let (reader, mut writer) = io::pipe().expect("a pipe opens");
        writer.write_all(bytes).expect("the pipe takes the bytes");
        reader
    }

    #[test]
    fn a_release_leaves_the_terminal_alone() {
        let mut terminal = TestTerminal::new();
        let raw = terminal.make_raw();

        watch(pipe_with(b"D"), &terminal.original, &mut terminal.slave);

        assert!(test_support::same_settings(&terminal.settings(), &raw));
        assert_eq!(terminal.shown(), b"");
    }

    #[test]
    fn the_end_of_the_input_restores_the_settings_and_writes_the_reset() {
        let mut terminal = TestTerminal::new();
        terminal.make_raw();

        watch(pipe_with(b""), &terminal.original, &mut terminal.slave);

        assert!(test_support::same_settings(
            &terminal.settings(),
            &terminal.original
        ));
        assert_eq!(terminal.shown(), FIXED_RESET);
    }

    #[test]
    fn bytes_other_than_a_release_do_not_release_the_guard() {
        let mut terminal = TestTerminal::new();
        terminal.make_raw();

        watch(pipe_with(b"xyz"), &terminal.original, &mut terminal.slave);

        assert_eq!(terminal.shown(), FIXED_RESET);
    }

    #[test]
    fn a_release_after_other_bytes_still_releases_the_guard() {
        let mut terminal = TestTerminal::new();
        terminal.make_raw();

        watch(pipe_with(b"xyD"), &terminal.original, &mut terminal.slave);

        assert_eq!(terminal.shown(), b"");
    }

    #[test]
    fn settings_that_cannot_be_applied_do_not_keep_the_reset_from_being_written() {
        let terminal = TestTerminal::new();
        let mut not_a_terminal = tempfile::NamedTempFile::new().expect("a file");
        let mut changed = terminal.original.clone();
        changed.local_modes.toggle(LocalModes::ECHO);

        watch(pipe_with(b""), &changed, not_a_terminal.as_file_mut());

        let written = fs::read(not_a_terminal.path()).expect("the file is read");
        assert_eq!(written, FIXED_RESET);
    }

    #[test]
    fn a_terminal_that_is_gone_is_not_an_error() {
        let TestTerminal {
            pty,
            mut slave,
            original,
        } = TestTerminal::new();
        drop(pty);

        watch(pipe_with(b""), &original, &mut slave);
    }

    /// A stand-in for the binary: runs `body` for `terminal-guard`.
    fn stand_in(dir: &tempfile::TempDir, body: &str) -> std::path::PathBuf {
        let path = dir.path().join("guard");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("a stand-in is written");
        fs::set_permissions(&path, Permissions::from_mode(0o755)).expect("it is runnable");
        path
    }

    #[tokio::test]
    async fn a_release_is_delivered_to_the_guard_and_the_guard_is_waited_for() {
        let dir = tempfile::tempdir().expect("a directory");
        let received = dir.path().join("received");
        let executable = stand_in(&dir, &format!("printf R\ncat > {}", received.display()));
        let terminal = File::open("/dev/null").expect("the null device");

        let guard = Guard::start(&executable, terminal.as_fd())
            .await
            .expect("the guard starts");
        guard.release().await;

        assert_eq!(fs::read(&received).expect("the guard wrote"), b"D");
    }

    #[tokio::test]
    async fn a_guard_that_ends_before_it_is_ready_fails_the_start() {
        let dir = tempfile::tempdir().expect("a directory");
        let executable = stand_in(&dir, "exit 1");
        let terminal = File::open("/dev/null").expect("the null device");

        let error = Guard::start(&executable, terminal.as_fd())
            .await
            .expect_err("no guard");

        assert_eq!(error.to_string(), "it ended before it was ready");
    }

    #[tokio::test]
    async fn a_guard_that_says_something_else_fails_the_start() {
        let dir = tempfile::tempdir().expect("a directory");
        let executable = stand_in(&dir, "printf X\ncat >/dev/null");
        let terminal = File::open("/dev/null").expect("the null device");

        let error = Guard::start(&executable, terminal.as_fd())
            .await
            .expect_err("no guard");

        assert_eq!(error.to_string(), "it did not say it was ready");
    }

    #[tokio::test]
    async fn a_guard_that_cannot_be_started_fails_the_start() {
        let terminal = File::open("/dev/null").expect("the null device");

        let error = Guard::start(Path::new("/nonexistent/agent-board"), terminal.as_fd())
            .await
            .expect_err("no guard");

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
