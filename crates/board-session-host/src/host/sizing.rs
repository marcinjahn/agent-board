//! The session size: which viewer decides it, and what a desktop viewer too small for it is shown.

mod notice;
mod typed;

use std::time::Duration;

use tokio::time::Instant;

pub(super) use notice::{Review, notice, review};
pub(super) use typed::{reports_focus_in, takes_size};

use super::viewers::{LAUNCHING, ViewerId};
use crate::Size;
use crate::protocol::ViewerKind;

/// How long the size waits for a browser viewer that owned it and whose connection ended, before a
/// desktop viewer takes it. The board server joins the session host again after a lost connection,
/// an overflowing page and its own restart, and the page reconnects after a restart within seconds
/// and takes the size again: without the wait, every such rejoin would change the size twice.
pub(super) const GONE_OWNER_WAIT: Duration = Duration::from_secs(5);

/// Which viewer, if any, owns the session size.
///
/// The size owner is also the responder: the one viewer that is sent the program's terminal
/// queries, so that the program gets exactly one set of answers. With no owner there is no
/// responder.
///
/// A browser viewer that owned the size and gave it up, or whose connection ended, leaves a
/// hand-over to a desktop viewer due: at once after giving it up, after [`GONE_OWNER_WAIT`] after
/// leaving. Any viewer taking the size cancels it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SizeOwner {
    owner: Option<ViewerId>,
    /// The desktop viewer that owned the size last, which may have left since.
    last_desktop: Option<ViewerId>,
    gone: Option<GoneBrowserOwner>,
}

/// When the size of a browser owner that is gone is handed to a desktop viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GoneBrowserOwner {
    /// It gave the size up: at once.
    GaveUp,
    /// It left, and the wait has not been timed yet: the next review times it from then.
    Left,
    /// It left, and the wait ends then.
    LeftUntil(Instant),
}

/// What a review of a gone browser owner calls for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GoneOwnerReview {
    /// Nothing is due, or nothing more: no desktop viewer is attached to take the size.
    Nothing,
    /// The desktop viewer is to take the size now.
    HandTo(ViewerId),
    /// A hand-over is due then; review again at that time.
    WakeAt(Instant),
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
            last_desktop: Some(LAUNCHING),
            gone: None,
        }
    }

    pub(super) fn owner(self) -> Option<ViewerId> {
        self.owner
    }

    /// Viewer `id`, of `kind`, takes the size: a desktop viewer by typing, a browser viewer by
    /// asking. The session takes `size`, the viewer's terminal size, when it is known.
    pub(super) fn take(&mut self, id: ViewerId, kind: ViewerKind, size: Option<Size>) -> Change {
        Change {
            handover: self.hand_to(id, kind),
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
            handover: self.hand_to(id, ViewerKind::Browser),
            size: None,
        }
    }

    /// Desktop viewer `id` joined: it becomes the owner when nobody owns the size. Its terminal
    /// size is not known yet; the session takes it once the viewer reports it.
    pub(super) fn desktop_joined(&mut self, id: ViewerId) {
        if self.owner.is_none() {
            let _ = self.hand_to(id, ViewerKind::Desktop);
        }
    }

    /// Browser viewer `id` gives the size up. When it owns the size, nobody owns it from then on,
    /// and a desktop viewer is to take it at once; otherwise nothing changes.
    pub(super) fn browser_gave_up(&mut self, id: ViewerId) -> Change {
        if self.owner != Some(id) {
            return Change::default();
        }
        self.owner = None;
        self.gone = Some(GoneBrowserOwner::GaveUp);
        Change {
            handover: Some(Handover {
                from: Some(id),
                to: None,
            }),
            size: None,
        }
    }

    /// Viewer `id`, of `kind`, left or was let go. Nobody owns the size until a viewer takes it,
    /// and the session size stays as it is; a browser owner's size is handed to a desktop viewer
    /// after [`GONE_OWNER_WAIT`], unless a viewer takes it first.
    pub(super) fn left(&mut self, id: ViewerId, kind: ViewerKind) {
        if self.owner != Some(id) {
            return;
        }
        self.owner = None;
        if kind == ViewerKind::Browser {
            self.gone = Some(GoneBrowserOwner::Left);
        }
    }

    /// Whether a gone browser owner's size is to be handed over at `now`, and to which of the
    /// attached `desktop_viewers`: the desktop viewer that owned the size last, else the launching
    /// terminal, else the first of them. A hand-over that is due is settled by this review, whether
    /// or not a desktop viewer is attached to take the size.
    pub(super) fn review_gone_owner(
        &mut self,
        now: Instant,
        desktop_viewers: &[ViewerId],
    ) -> GoneOwnerReview {
        let due = match self.gone {
            None => return GoneOwnerReview::Nothing,
            Some(GoneBrowserOwner::GaveUp) => now,
            Some(GoneBrowserOwner::Left) => now + GONE_OWNER_WAIT,
            Some(GoneBrowserOwner::LeftUntil(due)) => due,
        };
        if due > now {
            self.gone = Some(GoneBrowserOwner::LeftUntil(due));
            return GoneOwnerReview::WakeAt(due);
        }
        self.gone = None;
        let attached = |id: &ViewerId| desktop_viewers.contains(id);
        self.last_desktop
            .filter(attached)
            .or_else(|| Some(LAUNCHING).filter(attached))
            .or_else(|| desktop_viewers.first().copied())
            .map_or(GoneOwnerReview::Nothing, GoneOwnerReview::HandTo)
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

    fn hand_to(&mut self, to: ViewerId, kind: ViewerKind) -> Option<Handover> {
        self.gone = None;
        if kind == ViewerKind::Desktop {
            self.last_desktop = Some(to);
        }
        let from = self.owner.replace(to);
        (from != Some(to)).then_some(Handover { from, to: Some(to) })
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
        SizeOwner {
            owner: id,
            last_desktop: None,
            gone: None,
        }
    }

    fn handover(from: Option<ViewerId>, to: Option<ViewerId>) -> Handover {
        Handover { from, to }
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

            let change = owner.take(DESKTOP, ViewerKind::Desktop, terminal);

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

        let change = owner.take(BROWSER, ViewerKind::Browser, Some(size(46, 30)));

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

        owner.left(OTHER_DESKTOP, ViewerKind::Desktop);
        assert_eq!(owner.owner(), Some(DESKTOP));
        owner.left(DESKTOP, ViewerKind::Desktop);
        assert_eq!(owner.owner(), None);
    }

    /// The launching terminal and desktop viewer `DESKTOP` are attached, and `DESKTOP` owned the
    /// size before a browser viewer took it.
    fn browser_owner_after_desktop() -> SizeOwner {
        let mut owner = SizeOwner::launched();
        let _ = owner.take(DESKTOP, ViewerKind::Desktop, None);
        let _ = owner.take(BROWSER, ViewerKind::Browser, Some(size(46, 30)));
        owner
    }

    #[test]
    fn a_browser_owner_giving_the_size_up_hands_it_over_at_once() {
        let mut owner = browser_owner_after_desktop();
        let now = Instant::now();

        let change = owner.browser_gave_up(BROWSER);

        assert_eq!(
            change,
            Change {
                handover: Some(handover(Some(BROWSER), None)),
                size: None,
            }
        );
        assert_eq!(owner.owner(), None);
        assert_eq!(
            owner.review_gone_owner(now, &[LAUNCHING, DESKTOP]),
            GoneOwnerReview::HandTo(DESKTOP)
        );
        assert_eq!(
            owner.review_gone_owner(now, &[LAUNCHING, DESKTOP]),
            GoneOwnerReview::Nothing
        );
    }

    #[test]
    fn a_browser_viewer_that_does_not_own_the_size_gives_nothing_up() {
        let mut owner = owned_by(Some(DESKTOP));

        let change = owner.browser_gave_up(BROWSER);

        assert_eq!(change, Change::default());
        assert_eq!(owner.owner(), Some(DESKTOP));
        assert_eq!(
            owner.review_gone_owner(Instant::now(), &[DESKTOP]),
            GoneOwnerReview::Nothing
        );
    }

    #[test]
    fn a_browser_owner_leaving_hands_the_size_over_after_the_wait() {
        let mut owner = browser_owner_after_desktop();
        let left = Instant::now();

        owner.left(BROWSER, ViewerKind::Browser);

        assert_eq!(owner.owner(), None);
        let due = left + GONE_OWNER_WAIT;
        assert_eq!(
            owner.review_gone_owner(left, &[DESKTOP]),
            GoneOwnerReview::WakeAt(due)
        );
        assert_eq!(
            owner.review_gone_owner(due - Duration::from_millis(1), &[DESKTOP]),
            GoneOwnerReview::WakeAt(due)
        );
        assert_eq!(
            owner.review_gone_owner(due, &[DESKTOP]),
            GoneOwnerReview::HandTo(DESKTOP)
        );
        assert_eq!(
            owner.review_gone_owner(due, &[DESKTOP]),
            GoneOwnerReview::Nothing
        );
    }

    #[test]
    fn a_desktop_owner_leaving_hands_nothing_over() {
        let mut owner = owned_by(Some(DESKTOP));

        owner.left(DESKTOP, ViewerKind::Desktop);

        assert_eq!(owner.owner(), None);
        assert_eq!(
            owner.review_gone_owner(Instant::now(), &[LAUNCHING, OTHER_DESKTOP]),
            GoneOwnerReview::Nothing
        );
    }

    #[test]
    fn a_viewer_taking_the_size_within_the_wait_cancels_the_hand_over() {
        let takes: [fn(&mut SizeOwner); 4] = [
            |owner| {
                let _ = owner.take(BROWSER, ViewerKind::Browser, Some(size(46, 30)));
            },
            |owner| {
                let _ = owner.take(OTHER_DESKTOP, ViewerKind::Desktop, None);
            },
            |owner| owner.desktop_joined(OTHER_DESKTOP),
            |owner| {
                let _ = owner.browser_input(BROWSER, false);
            },
        ];
        for (index, take) in takes.into_iter().enumerate() {
            let mut owner = browser_owner_after_desktop();
            let left = Instant::now();
            owner.left(BROWSER, ViewerKind::Browser);
            let _ = owner.review_gone_owner(left, &[DESKTOP]);

            take(&mut owner);

            assert_eq!(
                owner.review_gone_owner(left + GONE_OWNER_WAIT, &[DESKTOP, OTHER_DESKTOP]),
                GoneOwnerReview::Nothing,
                "take {index}"
            );
        }
    }

    #[test]
    fn a_new_browser_owner_giving_the_size_up_hands_it_over_at_once_within_the_wait() {
        let mut owner = browser_owner_after_desktop();
        let left = Instant::now();
        owner.left(BROWSER, ViewerKind::Browser);
        let _ = owner.review_gone_owner(left, &[DESKTOP]);
        let other_browser = ViewerId(4);
        let _ = owner.take(other_browser, ViewerKind::Browser, Some(size(46, 30)));

        let _ = owner.browser_gave_up(other_browser);

        assert_eq!(
            owner.review_gone_owner(left, &[DESKTOP]),
            GoneOwnerReview::HandTo(DESKTOP)
        );
    }

    #[test]
    fn the_size_goes_to_the_last_desktop_owner_else_the_launching_terminal_else_the_first() {
        let cases = [
            (
                Some(OTHER_DESKTOP),
                vec![LAUNCHING, DESKTOP, OTHER_DESKTOP],
                GoneOwnerReview::HandTo(OTHER_DESKTOP),
            ),
            (
                Some(OTHER_DESKTOP),
                vec![DESKTOP, LAUNCHING],
                GoneOwnerReview::HandTo(LAUNCHING),
            ),
            (
                None,
                vec![DESKTOP, LAUNCHING],
                GoneOwnerReview::HandTo(LAUNCHING),
            ),
            (
                Some(OTHER_DESKTOP),
                vec![DESKTOP],
                GoneOwnerReview::HandTo(DESKTOP),
            ),
            (Some(OTHER_DESKTOP), vec![], GoneOwnerReview::Nothing),
        ];
        for (last_desktop, attached, expected) in cases {
            let mut owner = SizeOwner {
                owner: Some(BROWSER),
                last_desktop,
                gone: None,
            };
            let _ = owner.browser_gave_up(BROWSER);

            let hand_over = owner.review_gone_owner(Instant::now(), &attached);

            assert_eq!(hand_over, expected, "{last_desktop:?} {attached:?}");
            assert_eq!(owner.owner(), None);
        }
    }

    #[test]
    fn the_desktop_viewer_that_owned_the_size_last_is_the_one_that_took_it_last() {
        let mut owner = SizeOwner::launched();
        assert_eq!(owner.last_desktop, Some(LAUNCHING));

        let _ = owner.take(DESKTOP, ViewerKind::Desktop, None);
        let _ = owner.take(BROWSER, ViewerKind::Browser, None);
        assert_eq!(owner.last_desktop, Some(DESKTOP));
        owner.left(BROWSER, ViewerKind::Browser);
        owner.desktop_joined(OTHER_DESKTOP);
        assert_eq!(owner.last_desktop, Some(OTHER_DESKTOP));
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
