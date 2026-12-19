//! Running a program to completion within a deadline.

use std::io::{self, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// How often a running program is checked for having ended.
const POLL: Duration = Duration::from_millis(10);

/// A program that ended within its deadline.
#[derive(Debug)]
pub struct Finished {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("cannot be started: {0}")]
    Spawn(#[source] io::Error),
    #[error("did not finish in time")]
    TimedOut,
    #[error("cannot be supervised: {0}")]
    Io(#[source] io::Error),
}

/// Runs `command` with no input and returns its exit status and everything it printed.
///
/// A program still running when `deadline` has passed is killed and reaped.
///
/// # Errors
///
/// Returns [`RunError::Spawn`] when the program cannot be started, [`RunError::TimedOut`] when
/// it does not finish within `deadline`, and [`RunError::Io`] when waiting for it or reading its
/// output fails.
pub fn run(mut command: Command, deadline: Duration) -> Result<Finished, RunError> {
    let started = Instant::now();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(RunError::Spawn)?;
    let finished = supervise(&mut child, started, deadline);
    if finished.is_err() {
        // Already gone or not: either way the child must not outlive its failure.
        drop(child.kill());
        drop(child.wait());
    }
    finished
}

fn supervise(
    child: &mut Child,
    started: Instant,
    deadline: Duration,
) -> Result<Finished, RunError> {
    // The pipes are read while the child runs, so that a reply larger than a pipe's buffer does
    // not block it.
    let stdout = drain(child.stdout.take()).map_err(RunError::Io)?;
    let stderr = drain(child.stderr.take()).map_err(RunError::Io)?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(RunError::Io)? {
            break status;
        }
        let remaining = deadline.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err(RunError::TimedOut);
        }
        thread::sleep(POLL.min(remaining));
    };
    // A descendant that outlives the child can keep a pipe open, so the readers are waited for
    // within the deadline as well.
    Ok(Finished {
        status,
        stdout: collect(&stdout, deadline.saturating_sub(started.elapsed()))?,
        stderr: collect(&stderr, deadline.saturating_sub(started.elapsed()))?,
    })
}

type Drained = Receiver<io::Result<Vec<u8>>>;

fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> io::Result<Drained> {
    let mut pipe = pipe.ok_or_else(|| io::Error::other("an output of the program is not piped"))?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut buffer = Vec::new();
        let result = pipe.read_to_end(&mut buffer).map(|_| buffer);
        // The receiver is gone when the deadline passed; nobody wants the output then.
        drop(sender.send(result));
    });
    Ok(receiver)
}

fn collect(drained: &Drained, wait: Duration) -> Result<Vec<u8>, RunError> {
    match drained.recv_timeout(wait) {
        Ok(output) => output.map_err(RunError::Io),
        Err(RecvTimeoutError::Timeout) => Err(RunError::TimedOut),
        Err(RecvTimeoutError::Disconnected) => Err(RunError::Io(io::Error::other(
            "the reader of the program's output stopped",
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn output_and_status_are_captured() {
        let finished = run(
            sh("echo out; echo err >&2; exit 3"),
            Duration::from_secs(10),
        )
        .expect("program finishes");

        assert_eq!(finished.status.code(), Some(3));
        assert_eq!(finished.stdout, b"out\n");
        assert_eq!(finished.stderr, b"err\n");
    }

    #[test]
    fn a_large_output_does_not_block_the_program() {
        let finished = run(
            sh("head -c 1048576 /dev/zero; head -c 1048576 /dev/zero >&2"),
            Duration::from_secs(10),
        )
        .expect("program finishes");

        assert!(finished.status.success());
        assert_eq!(finished.stdout.len(), 1 << 20);
        assert_eq!(finished.stderr.len(), 1 << 20);
    }

    #[test]
    fn the_program_gets_no_input() {
        let finished = run(sh("cat"), Duration::from_secs(10)).expect("program finishes");

        assert!(finished.status.success());
        assert_eq!(finished.stdout, b"");
    }

    #[test]
    fn a_program_past_its_deadline_is_killed() {
        let started = Instant::now();

        let result = run(sh("sleep 5"), Duration::from_millis(100));

        assert!(matches!(result, Err(RunError::TimedOut)));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_descendant_holding_the_output_open_is_not_waited_for_past_the_deadline() {
        let started = Instant::now();

        let result = run(sh("sleep 1 & echo done"), Duration::from_millis(200));

        assert!(matches!(result, Err(RunError::TimedOut)));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_missing_program_is_a_spawn_error() {
        let result = run(
            Command::new("/nonexistent/program"),
            Duration::from_secs(10),
        );

        assert!(matches!(result, Err(RunError::Spawn(_))));
    }
}
