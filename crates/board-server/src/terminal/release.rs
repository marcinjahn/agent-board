//! When a page's release of the prompt takes effect.
//!
//! The session host reads each connection by itself, so what a page sent before its release can
//! still be unread there when a delivery on another connection is handled. The release therefore
//! takes effect only once the session host has confirmed that it handled everything before it.

/// The releases asked for on one connection to a session host.
#[derive(Debug, Default)]
pub(super) struct PendingRelease {
    /// How many requests to confirm have no reply yet. The replies come in the order of the
    /// requests and do not say which one they answer.
    unanswered: usize,
    /// Whether the page's latest word about the prompt is a release that has not taken effect.
    awaited: bool,
}

impl PendingRelease {
    /// The page holds the prompt again: no earlier release takes effect any more.
    pub(super) fn withdraw(&mut self) {
        self.awaited = false;
    }

    /// The session host is about to be asked to confirm what the page sent before its release.
    pub(super) fn ask(&mut self) {
        self.unanswered += 1;
        self.awaited = true;
    }

    /// The session host replied. Returns whether the release takes effect now.
    pub(super) fn answered(&mut self) -> bool {
        self.unanswered = self.unanswered.saturating_sub(1);
        self.unanswered == 0 && std::mem::take(&mut self.awaited)
    }

    pub(super) fn is_awaited(&self) -> bool {
        self.awaited
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_takes_effect_with_its_reply_and_only_once() {
        let mut release = PendingRelease::default();
        release.ask();
        assert!(release.is_awaited());

        assert!(release.answered());

        assert!(!release.is_awaited());
        assert!(!release.answered());
    }

    #[test]
    fn a_withdrawn_release_takes_no_effect() {
        let mut release = PendingRelease::default();
        release.ask();
        release.withdraw();

        assert!(!release.is_awaited());
        assert!(!release.answered());
    }

    #[test]
    fn the_reply_to_a_withdrawn_release_does_not_count_for_a_later_one() {
        let mut release = PendingRelease::default();
        release.ask();
        release.withdraw();
        release.ask();

        assert!(!release.answered());
        assert!(release.answered());
    }
}
