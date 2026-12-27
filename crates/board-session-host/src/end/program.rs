//! Signalling the program of a session while it is still its session host's child.

use std::io;

use board_core::procfs;
use rustix::process::Signal;

use super::process::Process;
use crate::protocol::SessionKind;

/// The program of a session, held open so that its process id cannot be reused under us.
#[derive(Debug)]
pub struct Program {
    process: Process,
}

impl Program {
    /// Opens process `pid` when it is a direct child of `session_host_pid`. `Ok(None)` when it
    /// is gone or has another parent: its session is already ending.
    ///
    /// # Errors
    ///
    /// Any failure to open the process other than its being gone.
    pub fn of_session_host(pid: u32, session_host_pid: u32) -> io::Result<Option<Self>> {
        let Some(process) = Process::open(pid)? else {
            return Ok(None);
        };
        let is_child = procfs::parent(pid) == Some(session_host_pid);
        Ok(is_child.then_some(Self { process }))
    }

    /// Asks the program of a session of `kind` to end: a shell the way a closing terminal does,
    /// with SIGHUP, as interactive shells ignore SIGTERM; every other program with SIGTERM.
    /// SIGCONT follows, so that a stopped program receives it. `Ok(false)` when the program has
    /// gone meanwhile.
    ///
    /// # Errors
    ///
    /// As [`Self::signal`].
    pub fn ask_to_end(&self, kind: SessionKind) -> io::Result<bool> {
        let request = match kind {
            SessionKind::Shell => Signal::HUP,
            SessionKind::Claude | SessionKind::Unknown => Signal::TERM,
        };
        if !self.signal(request)? {
            return Ok(false);
        }
        self.signal(Signal::CONT)?;
        Ok(true)
    }

    /// Sends `signal`; `Ok(false)` when the program has gone meanwhile.
    ///
    /// # Errors
    ///
    /// Any failure to signal the process other than its being gone.
    pub fn signal(&self, signal: Signal) -> io::Result<bool> {
        self.process.signal(signal)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Child, Command, Stdio};

    use rustix::process::Pid;

    use super::*;

    fn sleeper() -> Child {
        Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep starts")
    }

    #[test]
    fn signals_a_direct_child() {
        let mut child = sleeper();

        let program = Program::of_session_host(child.id(), std::process::id())
            .expect("the child opens")
            .expect("the child is ours");
        let delivered = program.signal(Signal::TERM).expect("the signal is sent");
        let status = child.wait().expect("the child ends");

        assert!(delivered);
        assert_eq!(status.signal(), Some(Signal::TERM.as_raw()));
    }

    #[test]
    fn leaves_a_grandchild_alone() {
        let mut shell = Command::new("sh")
            .args(["-c", "sleep 30 & echo $!; wait"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("sh starts");
        let mut line = String::new();
        BufReader::new(shell.stdout.as_mut().expect("stdout is piped"))
            .read_line(&mut line)
            .expect("sh prints the grandchild's pid");
        let grandchild: u32 = line.trim().parse().expect("the pid is a number");

        let opened = Program::of_session_host(grandchild, std::process::id());
        let still_alive = procfs::parent(grandchild).is_some();
        let grandchild_pid =
            Pid::from_raw(i32::try_from(grandchild).expect("pid fits")).expect("pid is not 0");
        rustix::process::kill_process(grandchild_pid, Signal::KILL)
            .expect("the grandchild is killed");
        shell.kill().expect("sh is killed");
        shell.wait().expect("sh is reaped");

        assert!(opened.expect("the grandchild opens").is_none());
        assert!(still_alive);
    }

    #[test]
    fn ignores_a_child_that_was_reaped() {
        let mut child = sleeper();
        child.kill().expect("the child is killed");
        child.wait().expect("the child is reaped");

        let program = Program::of_session_host(child.id(), std::process::id())
            .expect("a missing process is no error");

        assert!(program.is_none());
    }

    #[test]
    fn reports_a_program_that_went_after_it_was_opened() {
        let mut child = sleeper();
        let program = Program::of_session_host(child.id(), std::process::id())
            .expect("the child opens")
            .expect("the child is ours");
        child.kill().expect("the child is killed");
        child.wait().expect("the child is reaped");

        let delivered = program
            .signal(Signal::TERM)
            .expect("a missing process is no error");

        assert!(!delivered);
    }

    #[test]
    fn ignores_pids_that_are_no_processes() {
        assert!(Program::of_session_host(0, 1).expect("no error").is_none());
        assert!(
            Program::of_session_host(u32::MAX, 1)
                .expect("no error")
                .is_none()
        );
    }
}
