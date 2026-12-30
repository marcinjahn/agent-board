//! An opening of a window for a running session that is under way, and what it came to when its
//! placement failed.

use std::io;
use std::time::Duration;

use board_desktop::placement::PlacementError;
use board_session_host::opening_mark::{self, OpeningWord, Removal};
use board_session_host::socket_dir::SocketDirectory;

use super::attach_watch::AttachWatch;
use super::window_failure::{WindowFailure, why_not_found};
use super::window_outcome::WindowOutcome;

/// An opening whose mark was left. Unless it [succeeded](Self::succeeded), the mark is withdrawn
/// when this is dropped, so that a terminal which comes up later attaches to nothing.
pub(super) struct PendingOpening<'a> {
    sockets: &'a SocketDirectory,
    word: OpeningWord,
    is_settled: bool,
}

impl<'a> PendingOpening<'a> {
    pub fn begin(sockets: &'a SocketDirectory, word: OpeningWord) -> io::Result<Self> {
        opening_mark::leave(sockets, &word)?;
        Ok(Self {
            sockets,
            word,
            is_settled: false,
        })
    }

    /// Leaves the mark to the viewer: a placement sees the viewer from its start on, which is
    /// before it has taken the mark.
    pub fn succeeded(mut self) {
        self.is_settled = true;
    }

    /// Ends the opening, whose placement failed with `error` after it had `appear` to open.
    ///
    /// Where the mark is withdrawn, no window can come of the opening any more. Where the viewer
    /// has taken it, a window opened if the viewer still runs.
    pub fn failed(
        mut self,
        error: PlacementError,
        watch: &AttachWatch,
        appear: Duration,
    ) -> Result<WindowOutcome, WindowFailure> {
        self.is_settled = true;
        let may_have_attached = match opening_mark::remove(self.sockets, &self.word) {
            Ok(Removal::Removed) => false,
            Ok(Removal::NotThere) => true,
            Err(error) => {
                warn_not_withdrawn(&error);
                true
            }
        };
        if may_have_attached && watch.viewer_runs() {
            Ok(WindowOutcome::opened_somewhere(&why_not_found(
                error, appear,
            )))
        } else {
            Err(WindowFailure::of_placement(error, appear))
        }
    }
}

impl Drop for PendingOpening<'_> {
    fn drop(&mut self) {
        if self.is_settled {
            return;
        }
        if let Err(error) = opening_mark::remove(self.sockets, &self.word) {
            warn_not_withdrawn(&error);
        }
    }
}

fn warn_not_withdrawn(error: &io::Error) {
    tracing::warn!("cannot withdraw the mark of a window's opening that failed: {error}");
}
