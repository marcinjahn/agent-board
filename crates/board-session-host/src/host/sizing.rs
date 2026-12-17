//! The session size: which viewer decides it, what a desktop viewer too small for it is shown, and
//! the nudge that makes the program redraw.

mod notice;
mod typed;

pub(super) use notice::{Review, notice, review};
pub(super) use typed::takes_size;

use super::viewers::{LAUNCHING, ViewerId};
use crate::Size;
use crate::protocol::ViewerKind;

/// A size one column off `size`, which makes the program redraw when it is applied and `size` is
/// applied again: narrower, or wider for a session one column wide.
pub(super) fn nudge(size: Size) -> Size {
    let cols = if size.cols > 1 {
        size.cols - 1
    } else {
        size.cols + 1
    };
    Size { cols, ..size }
}

/// Which viewer, if any, owns the session size.
///
/// The size owner is also the responder: the one viewer that is sent the program's terminal
/// queries, so that the program gets exactly one set of answers. With no owner there is no
/// responder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SizeOwner {
    owner: Option<ViewerId>,
}

/// What an event did to the size owner and the session size.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub(super) struct Change {
    /// The owner before and after, when it changed.
    pub(super) handover: Option<Handover>,
    /// The size the session takes, when it follows the owner's terminal.
    pub(super) size: Option<Size>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Handover {
    pub(super) from: Option<ViewerId>,
    pub(super) to: Option<ViewerId>,
}

impl SizeOwner {
    /// The launching terminal owns the size of a session that has just started.
    pub(super) fn launched() -> Self {
        Self {
            owner: Some(LAUNCHING),
        }
    }

    pub(super) fn owner(self) -> Option<ViewerId> {
        self.owner
    }

    /// Viewer `id` takes the size: a desktop viewer by typing, a browser viewer by asking. The
    /// session takes `size`, the viewer's terminal size, when it is known.
    pub(super) fn take(&mut self, id: ViewerId, size: Option<Size>) -> Change {
        Change {
            handover: self.hand_to(Some(id)),
            size,
        }
    }

    /// Browser viewer `id` typed or sent a message: it becomes the owner, the session size staying
    /// as it is, unless a desktop viewer is attached.
    pub(super) fn browser_input(&mut self, id: ViewerId, desktop_attached: bool) -> Change {
        if desktop_attached {
            return Change::default();
        }
        Change {
            handover: self.hand_to(Some(id)),
            size: None,
        }
    }

    /// Desktop viewer `id` joined: it becomes the owner when nobody owns the size. Its terminal
    /// size is not known yet; the session takes it once the viewer reports it.
    pub(super) fn desktop_joined(&mut self, id: ViewerId) {
        if self.owner.is_none() {
            self.owner = Some(id);
        }
    }

    /// Viewer `id` left or was let go. Nobody owns the size until a viewer takes it, and the
    /// session size stays as it is.
    pub(super) fn left(&mut self, id: ViewerId) {
        if self.owner == Some(id) {
            self.owner = None;
        }
    }

    /// The terminal of viewer `id`, of `kind`, is now `size`. Only the owner's desktop terminal
    /// changes the session size.
    pub(super) fn resized(self, id: ViewerId, kind: ViewerKind, size: Size) -> Change {
        let follows = self.owner == Some(id) && kind == ViewerKind::Desktop;
        Change {
            handover: None,
            size: follows.then_some(size),
        }
    }

    fn hand_to(&mut self, to: Option<ViewerId>) -> Option<Handover> {
        let from = std::mem::replace(&mut self.owner, to);
        (from != to).then_some(Handover { from, to })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Size = Size {
        cols: 120,
        rows: 40,
    };
    const DESKTOP: ViewerId = ViewerId(1);
    const BROWSER: ViewerId = ViewerId(2);
    const OTHER_DESKTOP: ViewerId = ViewerId(3);

    fn size(cols: u16, rows: u16) -> Size {
        Size { cols, rows }
    }

    fn owned_by(id: Option<ViewerId>) -> SizeOwner {
        SizeOwner { owner: id }
    }

    fn handover(from: Option<ViewerId>, to: Option<ViewerId>) -> Handover {
        Handover { from, to }
    }

    #[test]
    fn the_nudge_is_one_column_narrower() {
        let target = nudge(START);

        assert_eq!(target, size(119, 40));
    }

    #[test]
    fn the_nudge_of_a_one_column_session_is_one_column_wider() {
        let target = nudge(size(1, 40));

        assert_eq!(target, size(2, 40));
    }

    #[test]
    fn the_launching_terminal_owns_the_size_at_start() {
        assert_eq!(SizeOwner::launched().owner(), Some(LAUNCHING));
    }

    #[test]
    fn taking_the_size_hands_it_over_at_the_takers_size() {
        let cases = [
            (
                Some(LAUNCHING),
                Some(size(90, 30)),
                Some(handover(Some(LAUNCHING), Some(DESKTOP))),
            ),
            (
                None,
                Some(size(90, 30)),
                Some(handover(None, Some(DESKTOP))),
            ),
            (None, None, Some(handover(None, Some(DESKTOP)))),
            (Some(DESKTOP), Some(size(90, 30)), None),
        ];
        for (before, terminal, expected) in cases {
            let mut owner = owned_by(before);

            let change = owner.take(DESKTOP, terminal);

            assert_eq!(
                change,
                Change {
                    handover: expected,
                    size: terminal
                },
                "{before:?}"
            );
            assert_eq!(owner.owner(), Some(DESKTOP));
        }
    }

    #[test]
    fn a_browser_takes_the_size_it_asks_for() {
        let mut owner = SizeOwner::launched();

        let change = owner.take(BROWSER, Some(size(46, 30)));

        assert_eq!(
            change,
            Change {
                handover: Some(handover(Some(LAUNCHING), Some(BROWSER))),
                size: Some(size(46, 30)),
            }
        );
        assert_eq!(owner.owner(), Some(BROWSER));
    }

    #[test]
    fn browser_input_takes_the_size_only_without_a_desktop_viewer_and_never_resizes() {
        let cases = [
            (Some(DESKTOP), true, Some(DESKTOP), None),
            (None, true, None, None),
            (
                Some(DESKTOP),
                false,
                Some(BROWSER),
                Some(handover(Some(DESKTOP), Some(BROWSER))),
            ),
            (
                None,
                false,
                Some(BROWSER),
                Some(handover(None, Some(BROWSER))),
            ),
            (Some(BROWSER), false, Some(BROWSER), None),
        ];
        for (before, desktop_attached, after, expected) in cases {
            let mut owner = owned_by(before);

            let change = owner.browser_input(BROWSER, desktop_attached);

            assert_eq!(
                change,
                Change {
                    handover: expected,
                    size: None
                },
                "{before:?} {desktop_attached}"
            );
            assert_eq!(owner.owner(), after, "{before:?} {desktop_attached}");
        }
    }

    #[test]
    fn a_joining_desktop_viewer_owns_the_size_only_when_nobody_does() {
        let mut unowned = owned_by(None);
        let mut owned = owned_by(Some(BROWSER));

        unowned.desktop_joined(DESKTOP);
        owned.desktop_joined(DESKTOP);

        assert_eq!(unowned.owner(), Some(DESKTOP));
        assert_eq!(owned.owner(), Some(BROWSER));
    }

    #[test]
    fn the_owner_leaving_leaves_nobody_owning_the_size() {
        let mut owner = owned_by(Some(DESKTOP));

        owner.left(OTHER_DESKTOP);
        assert_eq!(owner.owner(), Some(DESKTOP));
        owner.left(DESKTOP);
        assert_eq!(owner.owner(), None);
    }

    #[test]
    fn only_the_owners_desktop_terminal_resizes_the_session() {
        let cases = [
            (
                Some(DESKTOP),
                DESKTOP,
                ViewerKind::Desktop,
                Some(size(90, 30)),
            ),
            (Some(DESKTOP), OTHER_DESKTOP, ViewerKind::Desktop, None),
            (Some(BROWSER), BROWSER, ViewerKind::Browser, None),
            (None, DESKTOP, ViewerKind::Desktop, None),
        ];
        for (before, id, kind, expected) in cases {
            let owner = owned_by(before);

            let change = owner.resized(id, kind, size(90, 30));

            assert_eq!(
                change,
                Change {
                    handover: None,
                    size: expected
                },
                "{before:?} {id:?}"
            );
            assert_eq!(owner.owner(), before);
        }
    }
}
