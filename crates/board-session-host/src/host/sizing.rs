//! The session size: which viewer decides it, and what a desktop viewer too small for it is shown.

mod notice;
mod typed;

use serde::{Deserialize, Serialize};

pub(super) use notice::{Review, notice, review};
pub(super) use typed::reports_focus_in;
pub use typed::takes_size;

use super::viewers::{LAUNCHING, ViewerId};
use crate::Size;
use crate::protocol::ViewerKind;

/// Which viewer, if any, owns the session size.
///
/// The size owner is also the responder: the one viewer that is sent the program's terminal
/// queries, so that the program gets exactly one set of answers. With no owner there is no
/// responder.
///
/// An owner that gives the size up or leaves, whatever its kind, leaves nobody owning it. The
/// session size stays as it is until another viewer takes it.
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
    pub(super) reason: OwnerReason,
}

/// Why the size owner changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerReason {
    /// A desktop viewer typed.
    Typed,
    /// A desktop viewer's terminal reported gaining the focus.
    FocusReport,
    /// A browser viewer asked for the size.
    PageAsked,
    /// A browser viewer typed or sent a message with no desktop viewer attached.
    BrowserInput,
    /// A desktop viewer joined while nobody owned the size.
    DesktopJoined,
    /// The browser owner gave the size up.
    GaveUp,
    /// The owner left or was let go.
    OwnerLeft,
    /// A desktop viewer was handed the size of a browser owner that gave it up or left. Only read,
    /// from recordings of older session hosts.
    HandedOver,
}

impl SizeOwner {
    /// The launching terminal owns the size of a session that has just started.
    pub(super) fn launched() -> Self {
        Self {
            owner: Some(LAUNCHING),
        }
    }

    /// Nobody owns the size of a session that started without a terminal.
    pub(super) fn unowned() -> Self {
        Self { owner: None }
    }

    pub(super) fn owner(self) -> Option<ViewerId> {
        self.owner
    }

    /// Viewer `id` takes the size, for `reason`: a desktop viewer by typing or by gaining the focus,
    /// a browser viewer by asking. The session takes `size`, the viewer's terminal size, when it is
    /// known.
    pub(super) fn take(&mut self, id: ViewerId, size: Option<Size>, reason: OwnerReason) -> Change {
        Change {
            handover: self.hand_to(id, reason),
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
            handover: self.hand_to(id, OwnerReason::BrowserInput),
            size: None,
        }
    }

    /// Desktop viewer `id` joined: it becomes the owner when nobody owns the size. Its terminal
    /// size is not known yet; the session takes it once the viewer reports it.
    #[must_use]
    pub(super) fn desktop_joined(&mut self, id: ViewerId) -> Option<Handover> {
        if self.owner.is_some() {
            return None;
        }
        self.hand_to(id, OwnerReason::DesktopJoined)
    }

    /// Browser viewer `id` gives the size up. When it owns the size, nobody owns it from then on;
    /// otherwise nothing changes.
    pub(super) fn browser_gave_up(&mut self, id: ViewerId) -> Change {
        Change {
            handover: self.leave_to_nobody(id, OwnerReason::GaveUp),
            size: None,
        }
    }

    /// Viewer `id` left or was let go. When it owned the size, nobody owns it from then on.
    #[must_use]
    pub(super) fn left(&mut self, id: ViewerId) -> Option<Handover> {
        self.leave_to_nobody(id, OwnerReason::OwnerLeft)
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

    fn hand_to(&mut self, to: ViewerId, reason: OwnerReason) -> Option<Handover> {
        let from = self.owner.replace(to);
        (from != Some(to)).then_some(Handover {
            from,
            to: Some(to),
            reason,
        })
    }

    fn leave_to_nobody(&mut self, owner: ViewerId, reason: OwnerReason) -> Option<Handover> {
        let from = self.owner.take_if(|id| *id == owner)?;
        Some(Handover {
            from: Some(from),
            to: None,
            reason,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: ViewerId = ViewerId(1);
    const BROWSER: ViewerId = ViewerId(2);
    const OTHER_DESKTOP: ViewerId = ViewerId(3);

    fn size(cols: u16, rows: u16) -> Size {
        Size { cols, rows }
    }

    fn owned_by(id: Option<ViewerId>) -> SizeOwner {
        SizeOwner { owner: id }
    }

    fn handover(from: Option<ViewerId>, to: Option<ViewerId>, reason: OwnerReason) -> Handover {
        Handover { from, to, reason }
    }

    #[test]
    fn the_launching_terminal_owns_the_size_at_start() {
        assert_eq!(SizeOwner::launched().owner(), Some(LAUNCHING));
    }

    #[test]
    fn taking_the_size_hands_it_over_at_the_takers_size_for_the_reason_given() {
        for reason in [OwnerReason::Typed, OwnerReason::FocusReport] {
            let cases = [
                (
                    Some(LAUNCHING),
                    Some(size(90, 30)),
                    Some(handover(Some(LAUNCHING), Some(DESKTOP), reason)),
                ),
                (
                    None,
                    Some(size(90, 30)),
                    Some(handover(None, Some(DESKTOP), reason)),
                ),
                (None, None, Some(handover(None, Some(DESKTOP), reason))),
                (Some(DESKTOP), Some(size(90, 30)), None),
            ];
            for (before, terminal, expected) in cases {
                let mut owner = owned_by(before);

                let change = owner.take(DESKTOP, terminal, reason);

                assert_eq!(
                    change,
                    Change {
                        handover: expected,
                        size: terminal
                    },
                    "{before:?} {reason:?}"
                );
                assert_eq!(owner.owner(), Some(DESKTOP));
            }
        }
    }

    #[test]
    fn a_browser_takes_the_size_it_asks_for() {
        let mut owner = SizeOwner::launched();

        let change = owner.take(BROWSER, Some(size(46, 30)), OwnerReason::PageAsked);

        assert_eq!(
            change,
            Change {
                handover: Some(handover(
                    Some(LAUNCHING),
                    Some(BROWSER),
                    OwnerReason::PageAsked
                )),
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
                Some(handover(
                    Some(DESKTOP),
                    Some(BROWSER),
                    OwnerReason::BrowserInput,
                )),
            ),
            (
                None,
                false,
                Some(BROWSER),
                Some(handover(None, Some(BROWSER), OwnerReason::BrowserInput)),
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

        let unowned_handover = unowned.desktop_joined(DESKTOP);
        let owned_handover = owned.desktop_joined(DESKTOP);

        assert_eq!(
            unowned_handover,
            Some(handover(None, Some(DESKTOP), OwnerReason::DesktopJoined))
        );
        assert_eq!(owned_handover, None);
        assert_eq!(unowned.owner(), Some(DESKTOP));
        assert_eq!(owned.owner(), Some(BROWSER));
    }

    #[test]
    fn the_owner_leaving_leaves_nobody_owning_the_size() {
        let mut owner = owned_by(Some(DESKTOP));

        assert_eq!(owner.left(OTHER_DESKTOP), None);
        assert_eq!(owner.owner(), Some(DESKTOP));
        assert_eq!(
            owner.left(DESKTOP),
            Some(handover(Some(DESKTOP), None, OwnerReason::OwnerLeft))
        );
        assert_eq!(owner.owner(), None);
    }

    #[test]
    fn a_browser_owner_giving_the_size_up_leaves_nobody_owning_it_and_the_size_as_it_is() {
        let mut owner = owned_by(Some(BROWSER));

        let change = owner.browser_gave_up(BROWSER);

        assert_eq!(
            change,
            Change {
                handover: Some(handover(Some(BROWSER), None, OwnerReason::GaveUp)),
                size: None,
            }
        );
        assert_eq!(owner.owner(), None);
    }

    #[test]
    fn a_browser_viewer_that_does_not_own_the_size_gives_nothing_up() {
        let mut owner = owned_by(Some(DESKTOP));

        let change = owner.browser_gave_up(BROWSER);

        assert_eq!(change, Change::default());
        assert_eq!(owner.owner(), Some(DESKTOP));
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
