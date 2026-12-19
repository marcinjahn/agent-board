//! Why a session could not be started, in the words the page shows.

use std::time::Duration;

use board_desktop::placement::PlacementError;
use board_session_host::error_file::{ErrorReport, Outcome};

/// A start that failed after its request was found valid. Every one is answered with 503.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum StartFailure {
    #[error("the board server does not know where its launcher is")]
    NoLauncher,
    #[error("the board server has no control-socket directory")]
    NoControlSockets,
    #[error("the control-socket directory cannot be used: {0}")]
    ControlSockets(String),
    #[error("every session name for this directory is taken")]
    NoName,
    #[error("no desktop session is reachable: {0}")]
    NoDesktop(String),
    #[error("the window manager does not answer: {0}")]
    WindowManager(String),
    #[error("the terminal's program {0} is not on the desktop's PATH")]
    NoTerminal(String),
    #[error("the window manager reports no output that has focus")]
    NoOutput,
    #[error("the output {0} has no empty workspace at its end")]
    NoEmptyWorkspace(String),
    #[error("the window manager did not move the focus to the new workspace on {0}")]
    NoFocus(String),
    #[error("the terminal could not be started: {0}")]
    Spawn(String),
    #[error("the session's window did not appear within {} seconds", .0.as_secs_f64())]
    WindowTimeout(Duration),
    #[error("the session's control socket did not appear within {} seconds", .0.as_secs_f64())]
    SessionTimeout(Duration),
    #[error("the launcher failed: {0}")]
    Launcher(String),
    #[error("the session ended at once with exit status {exit_code}")]
    Ended { exit_code: u8, output: String },
}

impl StartFailure {
    /// What the session printed before it ended, which explains the failure.
    pub fn output(&self) -> Option<&str> {
        match self {
            Self::Ended { output, .. } => Some(output),
            _ => None,
        }
    }

    /// A placement that failed, where `appear` is how long the session had to come up.
    pub fn of_placement(error: PlacementError, appear: Duration) -> Self {
        match error {
            PlacementError::WindowManager(detail) => Self::WindowManager(detail),
            PlacementError::NoOutput => Self::NoOutput,
            PlacementError::NoEmptyWorkspace { output } => Self::NoEmptyWorkspace(output),
            PlacementError::NoFocus { output } => Self::NoFocus(output),
            PlacementError::Spawn(detail) => Self::Spawn(detail),
            PlacementError::WindowTimeout => Self::WindowTimeout(appear),
            PlacementError::SessionTimeout => Self::SessionTimeout(appear),
            // The watch stops only with the launcher's report, which explains the failure in
            // its place.
            error @ PlacementError::Stopped => Self::Launcher(error.to_string()),
        }
    }
}

impl From<ErrorReport> for StartFailure {
    fn from(report: ErrorReport) -> Self {
        match report.outcome {
            Outcome::Failed { reason } => Self::Launcher(reason),
            Outcome::Ended { exit_code, output } => Self::Ended { exit_code, output },
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::*;
    use crate::error::Error;

    const APPEAR: Duration = Duration::from_secs(15);

    fn message(error: PlacementError) -> String {
        StartFailure::of_placement(error, APPEAR).to_string()
    }

    #[test]
    fn every_placement_error_has_its_message() {
        assert_eq!(
            message(PlacementError::WindowManager(
                "umbriel msg spawn failed: no".to_owned()
            )),
            "the window manager does not answer: umbriel msg spawn failed: no"
        );
        assert_eq!(
            message(PlacementError::NoOutput),
            "the window manager reports no output that has focus"
        );
        assert_eq!(
            message(PlacementError::NoEmptyWorkspace {
                output: "DP-3".to_owned()
            }),
            "the output DP-3 has no empty workspace at its end"
        );
        assert_eq!(
            message(PlacementError::NoFocus {
                output: "eDP-1".to_owned()
            }),
            "the window manager did not move the focus to the new workspace on eDP-1"
        );
        assert_eq!(
            message(PlacementError::Spawn("systemd-run failed".to_owned())),
            "the terminal could not be started: systemd-run failed"
        );
        assert_eq!(
            message(PlacementError::WindowTimeout),
            "the session's window did not appear within 15 seconds"
        );
        assert_eq!(
            message(PlacementError::SessionTimeout),
            "the session's control socket did not appear within 15 seconds"
        );
    }

    #[test]
    fn the_timeouts_name_the_wait_in_use() {
        let failure =
            StartFailure::of_placement(PlacementError::WindowTimeout, Duration::from_millis(1500));

        assert_eq!(
            failure.to_string(),
            "the session's window did not appear within 1.5 seconds"
        );
    }

    #[test]
    fn a_failed_launcher_gives_its_reason() {
        let name = "work".parse().unwrap();
        let failure = StartFailure::from(ErrorReport::failed(&name, "claude-cage is not on PATH"));

        assert_eq!(
            failure.to_string(),
            "the launcher failed: claude-cage is not on PATH"
        );
        assert_eq!(failure.output(), None);
    }

    #[test]
    fn a_session_that_ended_gives_its_status_and_output() {
        let name = "work".parse().unwrap();
        for exit_code in [0, 2] {
            let failure =
                StartFailure::from(ErrorReport::ended(&name, exit_code, b"no such flag\r\n"));

            assert_eq!(
                failure.to_string(),
                format!("the session ended at once with exit status {exit_code}")
            );
            assert_eq!(failure.output(), Some("no such flag\n"));
        }
    }

    #[test]
    fn a_failed_start_is_unavailable_with_its_output() {
        let ended = Error::from(StartFailure::Ended {
            exit_code: 1,
            output: "boom".to_owned(),
        });
        let refused = Error::from(StartFailure::NoLauncher);

        assert_eq!(
            ended.reply(),
            Some((
                StatusCode::SERVICE_UNAVAILABLE,
                "the session ended at once with exit status 1".to_owned()
            ))
        );
        assert_eq!(ended.output(), Some("boom"));
        assert_eq!(
            refused.reply(),
            Some((
                StatusCode::SERVICE_UNAVAILABLE,
                "the board server does not know where its launcher is".to_owned()
            ))
        );
        assert_eq!(refused.output(), None);
    }
}
