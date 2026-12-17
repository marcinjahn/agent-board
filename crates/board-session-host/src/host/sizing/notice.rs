//! The notice a desktop viewer smaller than the session is shown instead of the program's output,
//! which a terminal that small would garble.

use crate::Size;
use crate::socket_dir::SessionName;

/// What a desktop viewer is to be given after its terminal size or the session size changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::host) enum Review {
    /// Nothing: it shows the session as before.
    Unchanged,
    /// The notice: the viewer is too small for the session.
    Notice,
    /// The session's current screen: the viewer was shown the notice and fits again.
    CatchUp,
}

/// Reviews a desktop viewer of terminal size `viewer`, `noticed` if it is shown the notice now,
/// against the session size `session`. A viewer that has not reported its size fits.
pub(in crate::host) fn review(noticed: bool, viewer: Option<Size>, session: Size) -> Review {
    let too_small =
        viewer.is_some_and(|viewer| viewer.cols < session.cols || viewer.rows < session.rows);
    match (noticed, too_small) {
        (_, true) => Review::Notice,
        (true, false) => Review::CatchUp,
        (false, false) => Review::Unchanged,
    }
}

/// The notice for a terminal of size `viewer` in session `name` of size `session`: it clears the
/// terminal and says how to make the session show there again.
pub(in crate::host) fn notice(viewer: Size, session: Size, name: &SessionName) -> Vec<u8> {
    format!(
        "\x1b[0m\x1b[H\x1b[2Jsession-board: this terminal is {}x{}, smaller than session {name} \
         at {}x{}.\r\nType here to give the session this terminal's size, or make the window \
         larger.",
        viewer.cols, viewer.rows, session.cols, session.rows
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: Size = Size {
        cols: 120,
        rows: 40,
    };

    fn size(cols: u16, rows: u16) -> Size {
        Size { cols, rows }
    }

    #[test]
    fn a_viewer_narrower_or_shorter_than_the_session_is_shown_the_notice() {
        for viewer in [size(119, 40), size(120, 39), size(80, 24)] {
            for noticed in [false, true] {
                assert_eq!(
                    review(noticed, Some(viewer), SESSION),
                    Review::Notice,
                    "{viewer:?} {noticed}"
                );
            }
        }
    }

    #[test]
    fn a_viewer_at_least_the_session_size_is_left_as_it_is() {
        for viewer in [Some(SESSION), Some(size(200, 60)), None] {
            assert_eq!(
                review(false, viewer, SESSION),
                Review::Unchanged,
                "{viewer:?}"
            );
        }
    }

    #[test]
    fn a_noticed_viewer_that_fits_again_is_caught_up() {
        for viewer in [Some(SESSION), Some(size(200, 60)), None] {
            assert_eq!(review(true, viewer, SESSION), Review::CatchUp, "{viewer:?}");
        }
    }

    #[test]
    fn the_notice_follows_size_changes_of_the_viewer_and_the_session() {
        let mut noticed = false;
        let mut steps = Vec::new();
        for (viewer, session) in [
            (size(80, 24), SESSION),
            (size(100, 30), SESSION),
            (size(100, 30), size(100, 30)),
            (size(100, 30), size(100, 31)),
            (size(130, 50), size(100, 31)),
        ] {
            let step = review(noticed, Some(viewer), session);
            noticed = step == Review::Notice;
            steps.push(step);
        }

        assert_eq!(
            steps,
            [
                Review::Notice,
                Review::Notice,
                Review::CatchUp,
                Review::Notice,
                Review::CatchUp,
            ]
        );
    }

    #[test]
    fn the_notice_clears_the_terminal_and_says_how_to_fit_the_session() {
        let name: SessionName = "api".parse().unwrap();

        let shown = notice(size(80, 24), size(113, 53), &name);

        assert_eq!(
            String::from_utf8(shown).unwrap(),
            "\x1b[0m\x1b[H\x1b[2Jsession-board: this terminal is 80x24, smaller than session api \
             at 113x53.\r\nType here to give the session this terminal's size, or make the window \
             larger."
        );
    }
}
