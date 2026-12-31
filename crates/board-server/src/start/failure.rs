//! Why a session could not be started, in the words the page shows.

use std::time::Duration;

use board_desktop::placement::{PlacementError, SpawnFailure, WindowManagerFailure};
use board_desktop::transient_unit::UnitError;
use board_session_host::error_file::{ErrorReport, Outcome};
use board_session_host::protocol::NO_CAGE_PROGRAM;

///A start that failed after its request was found valid. Every one is answered with 503.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum StartFailure {
    #[error("the board server does not know where its launcher is")]
    NoLauncher,
    #[error("the board server has no control-socket directory")]
    NoControlSockets,
    #[error("{}", NO_CAGE_PROGRAM)]
    NoCageProgram,
    #[error("the control-socket directory cannot be used: {0}")]
    ControlSockets(String),
    #[error("every session name for this directory is taken")]
    NoName,
    #[error("no desktop session is reachable: {0}")]
    NoDesktop(String),
    #[error("{}", window_manager_words(.0))]
    WindowManager(WindowManagerFailure),
    #[error("the terminal's program {0} is not on the desktop's PATH")]
    NoTerminal(String),
    #[error("the window manager reports no output that has focus")]
    NoOutput,
    #[error("the output {0} has no empty workspace at its end")]
    NoEmptyWorkspace(String),
    #[error("the window manager did not move the focus to the new workspace on {0}")]
    NoFocus(String),
    #[error("the terminal could not be started: {}", spawn_detail(.0))]
    Spawn(SpawnFailure),
    #[error("the session's window did not appear within {} seconds", .0.as_secs_f64())]
    WindowTimeout(Duration),
    #[error("the session's control socket did not appear within {} seconds", .0.as_secs_f64())]
    SessionTimeout(Duration),
    /// The unit of a session without a window was not started.
    #[error("the session could not be started: {0}")]
    Unit(String),
    /// A session without a window did not come up.
    #[error("the session did not come up within {} seconds", .0.as_secs_f64())]
    UnitTimeout(Duration),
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

    /// The unit of a session without a window that failed, where `appear` is how long the session
    /// had to come up.
    pub fn of_unit(error: UnitError, appear: Duration) -> Self {
        match error {
            UnitError::NotStarted(detail) => Self::Unit(detail),
            UnitError::TimedOut => Self::UnitTimeout(appear),
            // As for a placement, the launcher's report explains the failure in its place.
            UnitError::Stopped => Self::Launcher("it stopped without a reason".to_owned()),
        }
    }
}

/// A failed request to the window manager, worded by what kind of failure it was.
fn window_manager_words(failure: &WindowManagerFailure) -> String {
    match failure {
        WindowManagerFailure::NotAnswering(detail) => {
            format!("the window manager does not answer: {detail}")
        }
        WindowManagerFailure::Unreachable(words) => {
            format!("the window manager cannot be reached: {words}")
        }
        WindowManagerFailure::Refused { request, words } => {
            format!("the window manager refused `{request}`: {words}")
        }
    }
}

pub(super) fn spawn_detail(failure: &SpawnFailure) -> String {
    match failure {
        SpawnFailure::WindowManager(failure) => window_manager_words(failure),
        SpawnFailure::Program(detail) => detail.clone(),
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

    fn not_answering() -> WindowManagerFailure {
        WindowManagerFailure::NotAnswering("umbriel's outputs are not a list".to_owned())
    }

    fn unreachable() -> WindowManagerFailure {
        WindowManagerFailure::Unreachable(
            "error: cannot connect to umbriel socket (is the compositor running?)".to_owned(),
        )
    }

    fn refused() -> WindowManagerFailure {
        WindowManagerFailure::Refused {
            request: "umbriel msg workspace-switch --index 3 --output DP-3".to_owned(),
            words: "error: unknown output: DP-3".to_owned(),
        }
    }

    #[test]
    fn every_kind_of_window_manager_failure_is_worded_as_its_kind() {
        let not_answering_words =
            "the window manager does not answer: umbriel's outputs are not a list";
        let unreachable_words = "the window manager cannot be reached: \
            error: cannot connect to umbriel socket (is the compositor running?)";
        let refused_words = "the window manager refused \
            `umbriel msg workspace-switch --index 3 --output DP-3`: error: unknown output: DP-3";
        let table = [
            (
                StartFailure::WindowManager(not_answering()),
                not_answering_words,
            ),
            (
                StartFailure::WindowManager(unreachable()),
                unreachable_words,
            ),
            (StartFailure::WindowManager(refused()), refused_words),
            (
                StartFailure::WindowManager(WindowManagerFailure::Unreachable(
                    "UMBRIEL_SOCKET is not set in the user manager's environment".to_owned(),
                )),
                "the window manager cannot be reached: \
                    UMBRIEL_SOCKET is not set in the user manager's environment",
            ),
            (
                StartFailure::WindowManager(WindowManagerFailure::Unreachable(
                    "umbriel is not on the desktop's PATH".to_owned(),
                )),
                "the window manager cannot be reached: umbriel is not on the desktop's PATH",
            ),
            (
                StartFailure::Spawn(SpawnFailure::WindowManager(not_answering())),
                "the terminal could not be started: \
                    the window manager does not answer: umbriel's outputs are not a list",
            ),
            (
                StartFailure::Spawn(SpawnFailure::WindowManager(unreachable())),
                "the terminal could not be started: the window manager cannot be reached: \
                    error: cannot connect to umbriel socket (is the compositor running?)",
            ),
            (
                StartFailure::Spawn(SpawnFailure::WindowManager(refused())),
                "the terminal could not be started: the window manager refused \
                    `umbriel msg workspace-switch --index 3 --output DP-3`: \
                    error: unknown output: DP-3",
            ),
            (
                StartFailure::Spawn(SpawnFailure::Program("systemd-run failed".to_owned())),
                "the terminal could not be started: systemd-run failed",
            ),
        ];

        for (failure, words) in table {
            assert_eq!(failure.to_string(), words);
            let not_answering = matches!(
                failure,
                StartFailure::WindowManager(WindowManagerFailure::NotAnswering(_))
                    | StartFailure::Spawn(SpawnFailure::WindowManager(
                        WindowManagerFailure::NotAnswering(_)
                    ))
            );
            assert_eq!(words.contains("does not answer"), not_answering, "{words}");
        }
    }

    #[test]
    fn every_placement_error_has_its_message() {
        assert_eq!(
            message(PlacementError::WindowManager(not_answering())),
            "the window manager does not answer: umbriel's outputs are not a list"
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
            message(PlacementError::Spawn(
                SpawnFailure::WindowManager(refused())
            )),
            "the terminal could not be started: the window manager refused \
                `umbriel msg workspace-switch --index 3 --output DP-3`: error: unknown output: DP-3"
        );
        assert_eq!(
            message(PlacementError::Spawn(SpawnFailure::Program(
                "systemd-run failed".to_owned()
            ))),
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
    fn no_failure_of_a_start_without_a_window_names_a_window() {
        let table = [
            (
                UnitError::NotStarted("Failed to connect to bus".to_owned()),
                "the session could not be started: Failed to connect to bus",
            ),
            (
                UnitError::TimedOut,
                "the session did not come up within 15 seconds",
            ),
            (
                UnitError::Stopped,
                "the launcher failed: it stopped without a reason",
            ),
        ];

        for (error, words) in table {
            let failure = StartFailure::of_unit(error, APPEAR).to_string();
            assert_eq!(failure, words);
            for word in ["window", "monitor", "terminal"] {
                assert!(!failure.contains(word), "{failure}");
            }
        }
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
