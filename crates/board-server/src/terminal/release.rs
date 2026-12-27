//! When a page's release of the prompt takes effect.
//!
//! The session host reads each connection by itself, so what a page sent before its release can
//! still be unread there when a delivery on another connection is handled. The release therefore
//! takes effect only once the session host has confirmed that it handled everything before it.

use std::collections::VecDeque;

/// What a request to confirm was sent for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// The page gave the prompt back.
    Release,
    /// To see how far the session host has come with the input.
    Mark,
}

/// The confirmations asked for on one connection to a session host.
#[derive(Debug, Default)]
pub(super) struct PendingRelease {
    /// The requests to confirm that have no reply yet. The replies come in the order of the
    /// requests and do not say which one they answer.
    unanswered: VecDeque<Asked>,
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
        self.unanswered.push_back(Asked::Release);
        self.awaited = true;
    }

    /// The session host is about to be asked to confirm the input so far, which says nothing about
    /// the prompt.
    pub(super) fn mark(&mut self) {
        self.unanswered.push_back(Asked::Mark);
    }

    /// The session host replied. Returns whether the release takes effect now.
    pub(super) fn answered(&mut self) -> bool {
        self.unanswered.pop_front() == Some(Asked::Release)
            && !self.unanswered.contains(&Asked::Release)
            && std::mem::take(&mut self.awaited)
    }

    pub(super) fn is_awaited(&self) -> bool {
        self.awaited
    }

    pub(super) fn unanswered_marks(&self) -> usize {
        self.unanswered
            .iter()
            .filter(|asked| **asked == Asked::Mark)
            .count()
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

    #[test]
    fn the_reply_to_a_progress_mark_does_not_count_for_a_release() {
        let mut release = PendingRelease::default();
        release.mark();
        release.ask();
        release.mark();
        assert_eq!(release.unanswered_marks(), 2);

        assert!(!release.answered());
        assert!(release.is_awaited());
        assert!(release.answered());

        assert_eq!(release.unanswered_marks(), 1);
        assert!(!release.answered());
    }
}
