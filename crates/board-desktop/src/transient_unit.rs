//! Running a session's command line as a transient unit of the user manager, and waiting for the
//! session host it brings up.

use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Instant;

use crate::placement::{SessionWatch, Stopped, Timings};
use crate::process::{self, RunError};

/// Starts sessions with `systemd-run`, which has the user manager run the command line in a unit
/// of its own, with the environment the manager has now.
#[derive(Debug, Clone)]
pub struct TransientUnits {
    systemd_run: PathBuf,
    timings: Timings,
}

/// Why a unit's session did not come up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitError {
    /// `systemd-run` did not start the unit, with what it said.
    NotStarted(String),
    /// The watch said to stop waiting.
    Stopped,
    /// No session host answered in time.
    TimedOut,
}

impl TransientUnits {
    /// Units started with the program `systemd_run`, with the given waits.
    #[must_use]
    pub fn new(systemd_run: impl Into<PathBuf>, timings: Timings) -> Self {
        Self {
            systemd_run: systemd_run.into(),
            timings,
        }
    }

    /// Runs `command`, a line for the shell, in a unit and waits until `watch` finds the session
    /// host. `description` is what the user manager calls the unit, also in the journal, so it
    /// must name nothing of the command.
    ///
    /// # Errors
    ///
    /// Returns [`UnitError`] when the unit is not started, or its session host does not come up.
    pub fn start_session(
        &self,
        description: &str,
        command: &str,
        watch: &mut dyn SessionWatch,
    ) -> Result<(), UnitError> {
        self.run(description, command)
            .map_err(UnitError::NotStarted)?;
        let spawned = Instant::now();
        loop {
            match watch.window_ancestry() {
                Ok(Some(_)) => return Ok(()),
                Ok(None) => {}
                Err(Stopped) => return Err(UnitError::Stopped),
            }
            let remaining = self.timings.appear.saturating_sub(spawned.elapsed());
            if remaining.is_zero() {
                return Err(UnitError::TimedOut);
            }
            thread::sleep(self.timings.poll.min(remaining));
        }
    }

    fn run(&self, description: &str, command: &str) -> Result<(), String> {
        let mut systemd_run = Command::new(&self.systemd_run);
        systemd_run
            .args(["--user", "--collect", "--quiet"])
            // The user manager otherwise expands environment variables in the arguments of a
            // unit's command, whatever their quoting for the shell.
            .arg("--expand-environment=no")
            // Without one the unit is described by its command line, which the user manager
            // writes into the journal.
            .arg(format!("--description={description}"))
            .args(["--", "/bin/sh", "-c"])
            .arg(command);
        let finished =
            process::run(systemd_run, self.timings.request).map_err(|error| match error {
                RunError::TimedOut => format!(
                    "systemd-run did not answer within {} seconds",
                    self.timings.request.as_secs_f64()
                ),
                RunError::Spawn(_) | RunError::Io(_) => format!("systemd-run {error}"),
            })?;
        if finished.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&finished.stderr);
        let stderr = stderr.trim();
        Err(if stderr.is_empty() {
            format!("systemd-run failed: {}", finished.status)
        } else {
            stderr.to_owned()
        })
    }
}
