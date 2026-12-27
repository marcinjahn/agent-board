//! What the session host was asked to confirm on one connection, and for whom.
//!
//! The replies come in the order of the requests and do not say which one they answer, so all
//! requests are counted here, whatever they are for.
//!
//! One is a page's release of the prompt. The session host reads each connection by itself, so what
//! a page sent before its release can still be unread there when a delivery on another connection is
//! handled. The release therefore takes effect only once the session host has confirmed that it
//! handled everything before it.

use std::collections::VecDeque;

/// What a request to confirm was sent for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// The page gave the prompt back.
    Release,
    /// To see how far the session host has come with the input.
    Mark,
    /// To see what a size request came to. The arbiter of the size gave it this number.
    Size(u64),
}

/// What follows from a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reply {
    /// The page's release of the prompt takes effect now.
    ReleasesPrompt,
    /// The arbiter of the size gets the confirmation it gave this number.
    ConfirmsSize(u64),
    /// The session host got on; nothing else.
    Nothing,
}

/// The confirmations asked for on one connection to a session host.
#[derive(Debug, Default)]
pub(super) struct Confirmations {
    /// The requests to confirm that have no reply yet.
    unanswered: VecDeque<Asked>,
    /// Whether the page's latest word about the prompt is a release that has not taken effect.
    release_awaited: bool,
}

impl Confirmations {
    /// The page holds the prompt again: no earlier release takes effect any more.
    pub(super) fn withdraw_release(&mut self) {
        self.release_awaited = false;
    }

    /// The session host is about to be asked to confirm what the page sent before its release.
    pub(super) fn ask_for_release(&mut self) {
        self.unanswered.push_back(Asked::Release);
        self.release_awaited = true;
    }

    /// The session host is about to be asked to confirm the input so far, which says nothing about
    /// the prompt.
    pub(super) fn mark(&mut self) {
        self.unanswered.push_back(Asked::Mark);
    }

    /// The session host is about to be asked for the confirmation the arbiter of the size gave
    /// `number`.
    pub(super) fn ask_for_size(&mut self, number: u64) {
        self.unanswered.push_back(Asked::Size(number));
    }

    /// The session host replied.
    pub(super) fn answered(&mut self) -> Reply {
        match self.unanswered.pop_front() {
            Some(Asked::Release)
                if !self.unanswered.contains(&Asked::Release)
                    && std::mem::take(&mut self.release_awaited) =>
            {
                Reply::ReleasesPrompt
            }
            Some(Asked::Size(number)) => Reply::ConfirmsSize(number),
            Some(Asked::Release | Asked::Mark) | None => Reply::Nothing,
        }
    }

    pub(super) fn release_awaited(&self) -> bool {
        self.release_awaited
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
        let mut asked = Confirmations::default();
        asked.ask_for_release();
        assert!(asked.release_awaited());

        assert_eq!(asked.answered(), Reply::ReleasesPrompt);

        assert!(!asked.release_awaited());
        assert_eq!(asked.answered(), Reply::Nothing);
    }

    #[test]
    fn a_withdrawn_release_takes_no_effect() {
        let mut asked = Confirmations::default();
        asked.ask_for_release();
        asked.withdraw_release();

        assert!(!asked.release_awaited());
        assert_eq!(asked.answered(), Reply::Nothing);
    }

    #[test]
    fn the_reply_to_a_withdrawn_release_does_not_count_for_a_later_one() {
        let mut asked = Confirmations::default();
        asked.ask_for_release();
        asked.withdraw_release();
        asked.ask_for_release();

        assert_eq!(asked.answered(), Reply::Nothing);
        assert_eq!(asked.answered(), Reply::ReleasesPrompt);
    }

    #[test]
    fn the_reply_to_a_progress_mark_does_not_count_for_a_release() {
        let mut asked = Confirmations::default();
        asked.mark();
        asked.ask_for_release();
        asked.mark();
        assert_eq!(asked.unanswered_marks(), 2);

        assert_eq!(asked.answered(), Reply::Nothing);
        assert!(asked.release_awaited());
        assert_eq!(asked.answered(), Reply::ReleasesPrompt);

        assert_eq!(asked.unanswered_marks(), 1);
        assert_eq!(asked.answered(), Reply::Nothing);
    }

    #[test]
    fn each_reply_ends_only_what_it_was_asked_for() {
        let mut asked = Confirmations::default();
        asked.ask_for_size(1);
        asked.ask_for_release();
        asked.mark();
        asked.ask_for_size(2);

        assert_eq!(asked.answered(), Reply::ConfirmsSize(1));
        assert!(asked.release_awaited());
        assert_eq!(asked.answered(), Reply::ReleasesPrompt);
        assert_eq!(asked.answered(), Reply::Nothing);
        assert_eq!(asked.answered(), Reply::ConfirmsSize(2));
        assert_eq!(asked.answered(), Reply::Nothing);
    }
}
