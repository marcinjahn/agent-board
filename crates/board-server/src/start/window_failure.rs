//! Why no window could be opened for a session that runs, in the words the page shows.

use std::io;
use std::time::Duration;

use board_desktop::placement::PlacementError;

use super::failure::{StartFailure, spawn_detail};

/// A window for a running session that did not open. The session itself is untouched by it, so none
/// of the words are those of a session that did not come up.
#[derive(Debug, thiserror::Error)]
pub(crate) enum WindowFailure {
    /// What a window needs is missing, which the start information words the same.
    #[error(transparent)]
    Unprepared(#[from] StartFailure),
    #[error("the window did not open: no random word for it could be made: {0}")]
    Word(getrandom::Error),
    #[error("the window did not open: its opening mark could not be left: {0}")]
    Mark(io::Error),
    /// The placement failed before the window or the viewer in it was waited for.
    #[error("the window did not open: {0}")]
    Placement(StartFailure),
    #[error("the window did not open within {} seconds", .0.as_secs_f64())]
    WindowTimeout(Duration),
    #[error(
        "the window did not open: no terminal attached to the session within {} seconds",
        .0.as_secs_f64()
    )]
    ViewerTimeout(Duration),
}

impl WindowFailure {
    /// A placement that failed, where `appear` is how long the window had to open.
    pub fn of_placement(error: PlacementError, appear: Duration) -> Self {
        match error {
            PlacementError::WindowTimeout => Self::WindowTimeout(appear),
            // The watch for a viewer never stops the wait by itself, so a wait that stopped is one
            // that found no viewer.
            PlacementError::SessionTimeout | PlacementError::Stopped => Self::ViewerTimeout(appear),
            error => Self::Placement(StartFailure::of_placement(error, appear)),
        }
    }
}

/// Why the board cannot tell where a window is whose terminal is attached, though the placement
/// failed with `error`. The words of a [`WindowFailure`] would deny the window.
pub(super) fn why_not_found(error: PlacementError, appear: Duration) -> String {
    match error {
        PlacementError::WindowTimeout => format!(
            "its window was not found within {} seconds",
            appear.as_secs_f64()
        ),
        PlacementError::SessionTimeout | PlacementError::Stopped => {
            "its terminal attached only as the wait ended".to_owned()
        }
        PlacementError::Spawn(failure) => format!(
            "the request to start it was not answered properly: {}",
            spawn_detail(&failure)
        ),
        error => StartFailure::of_placement(error, appear).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use board_desktop::placement::{SpawnFailure, WindowManagerFailure};

    use super::*;

    const APPEAR: Duration = Duration::from_secs(15);

    #[test]
    fn every_failure_is_one_of_the_window_and_not_of_the_session() {
        let output = || "DP-3".to_owned();
        let table = [
            (
                PlacementError::WindowManager(WindowManagerFailure::NotAnswering(
                    "umbriel's outputs are not a list".to_owned(),
                )),
                "the window did not open: the window manager does not answer: \
                    umbriel's outputs are not a list",
            ),
            (
                PlacementError::NoOutput,
                "the window did not open: the window manager reports no output that has focus",
            ),
            (
                PlacementError::NoEmptyWorkspace { output: output() },
                "the window did not open: the output DP-3 has no empty workspace at its end",
            ),
            (
                PlacementError::NoFocus { output: output() },
                "the window did not open: the window manager did not move the focus to the new \
                    workspace on DP-3",
            ),
            (
                PlacementError::Spawn(SpawnFailure::Program("systemd-run failed".to_owned())),
                "the window did not open: the terminal could not be started: systemd-run failed",
            ),
            (
                PlacementError::WindowTimeout,
                "the window did not open within 15 seconds",
            ),
            (
                PlacementError::SessionTimeout,
                "the window did not open: no terminal attached to the session within 15 seconds",
            ),
            (
                PlacementError::Stopped,
                "the window did not open: no terminal attached to the session within 15 seconds",
            ),
        ];

        for (error, words) in table {
            assert_eq!(
                WindowFailure::of_placement(error, APPEAR).to_string(),
                words
            );
        }
    }

    #[test]
    fn what_a_window_needs_is_missed_in_the_words_of_the_start_information() {
        let missing = StartFailure::NoTerminal("term".to_owned());

        assert_eq!(
            WindowFailure::from(missing.clone()).to_string(),
            missing.to_string()
        );
    }
}
