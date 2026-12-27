//! What waits to be written to one session host connection, in the order the page sent it, with
//! the page's turns at the prompt in between.
//!
//! Input and messages are only ever appended. At most one size request waits: a newer one
//! replaces it and goes to the end, so only the latest size request is passed on, and never
//! ahead of input the page sent before it.

use std::collections::VecDeque;

use board_session_host::Size;
use board_session_host::protocol::Message;

/// The most bytes of input and messages that may wait before the page is no longer read.
pub(super) const OUTBOX_LIMIT_BYTES: usize = 1024 * 1024;
/// The most inputs and messages that may wait before the page is no longer read. How long a session
/// host takes for them follows their number more than their size.
pub(super) const OUTBOX_LIMIT_COUNT: usize = 512;

/// What the page asks the session size to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SizeRequest {
    /// Take the size, at the size the page's terminal fits.
    Take(Size),
    /// Give the size up.
    Release,
}

impl From<SizeRequest> for Message {
    fn from(request: SizeRequest) -> Self {
        match request {
            SizeRequest::Take(size) => Self::TakeSize(size),
            SizeRequest::Release => Self::ReleaseSize,
        }
    }
}

/// What the session host is asked about the size at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SizeAsk {
    pub request: SizeRequest,
    /// The number of a request to confirm that goes ahead of `request`.
    pub probe: Option<u64>,
    /// The number of the request to confirm that follows it. Without one it is the page's own
    /// request, which is passed on as it is.
    pub confirmation: Option<u64>,
}

impl From<SizeRequest> for SizeAsk {
    fn from(request: SizeRequest) -> Self {
        Self {
            request,
            probe: None,
            confirmation: None,
        }
    }
}

/// What the page asks about its turn at the prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TurnRequest {
    /// Hold the prompt, or hold it anew.
    Hold,
    Release,
}

/// What the writer does next.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum HostStep {
    Write(Message),
    Size(SizeAsk),
    Turn(TurnRequest),
}

#[derive(Debug, Default)]
pub(super) struct Outbox {
    waiting: VecDeque<Waiting>,
    /// The bytes of input and messages in `waiting`.
    bytes: usize,
    /// How many inputs and messages are in `waiting`.
    typed: usize,
    /// Where in `waiting` the size request is, when one waits.
    size_at: Option<usize>,
}

#[derive(Debug)]
enum Waiting {
    Input(Vec<u8>),
    Message(String),
    Size(SizeAsk),
    Turn(TurnRequest),
}

impl Outbox {
    pub(super) fn push_input(&mut self, bytes: Vec<u8>) {
        self.bytes += bytes.len();
        self.typed += 1;
        self.waiting.push_back(Waiting::Input(bytes));
    }

    pub(super) fn push_message(&mut self, text: String) {
        self.bytes += text.len();
        self.typed += 1;
        self.waiting.push_back(Waiting::Message(text));
    }

    /// Appends `ask`, dropping the size request that still waits, if any, with its confirmation.
    pub(super) fn push_size(&mut self, ask: impl Into<SizeAsk>) {
        self.take_size();
        self.size_at = Some(self.waiting.len());
        self.waiting.push_back(Waiting::Size(ask.into()));
    }

    /// Takes the size request that still waits out, leaving everything else in order.
    pub(super) fn take_size(&mut self) -> Option<SizeAsk> {
        let at = self.size_at.take()?;
        match self.waiting.remove(at) {
            Some(Waiting::Size(ask)) => Some(ask),
            other => unreachable!("the outbox lost track of its size request: {other:?}"),
        }
    }

    /// Drops a request to take the size that still waits; one to give it up stays.
    pub(super) fn drop_waiting_take(&mut self) {
        self.drop_waiting_size(|ask| matches!(ask.request, SizeRequest::Take(_)));
    }

    /// Drops a size request that still waits and is to be confirmed; the page's own stays.
    pub(super) fn drop_waiting_ask(&mut self) {
        self.drop_waiting_size(|ask| ask.confirmation.is_some());
    }

    fn drop_waiting_size(&mut self, drops: impl FnOnce(&SizeAsk) -> bool) {
        if let Some(at) = self.size_at
            && let Waiting::Size(ask) = &self.waiting[at]
            && drops(ask)
        {
            self.take_size();
        }
    }

    /// Appends `request`, unless it repeats the one it would directly follow.
    pub(super) fn push_turn(&mut self, request: TurnRequest) {
        if !matches!(self.waiting.back(), Some(Waiting::Turn(last)) if *last == request) {
            self.waiting.push_back(Waiting::Turn(request));
        }
    }

    /// Puts a release of the prompt ahead of everything that waits.
    pub(super) fn push_release_first(&mut self) {
        self.waiting.push_front(Waiting::Turn(TurnRequest::Release));
        self.size_at = self.size_at.map(|at| at + 1);
    }

    /// Whether a request to hold the prompt waits.
    pub(super) fn holds(&self) -> bool {
        self.waiting
            .iter()
            .any(|waiting| matches!(waiting, Waiting::Turn(TurnRequest::Hold)))
    }

    /// Drops everything but the size request and the latest request about the prompt. Returns how
    /// many inputs and messages were dropped.
    pub(super) fn keep_latest_requests(&mut self) -> usize {
        let dropped = self.typed;
        let size = self.take_size();
        let turn = self.last_turn();
        *self = Self::default();
        if let Some(ask) = size {
            self.push_size(ask);
        }
        if let Some(request) = turn {
            self.push_turn(request);
        }
        dropped
    }

    /// The latest request about the prompt that still waits.
    fn last_turn(&self) -> Option<TurnRequest> {
        self.waiting.iter().rev().find_map(|waiting| match waiting {
            Waiting::Turn(request) => Some(*request),
            Waiting::Input(_) | Waiting::Message(_) | Waiting::Size(_) => None,
        })
    }

    /// Whether the next step is to hold the prompt.
    pub(super) fn holds_next(&self) -> bool {
        matches!(self.waiting.front(), Some(Waiting::Turn(TurnRequest::Hold)))
    }

    /// Takes out what is to be done next.
    pub(super) fn pop(&mut self) -> Option<HostStep> {
        let next = self.waiting.pop_front()?;
        self.size_at = self.size_at.and_then(|at| at.checked_sub(1));
        Some(match next {
            Waiting::Input(bytes) => {
                self.bytes -= bytes.len();
                self.typed -= 1;
                HostStep::Write(Message::Input(bytes))
            }
            Waiting::Message(text) => {
                self.bytes -= text.len();
                self.typed -= 1;
                HostStep::Write(Message::Message { text })
            }
            Waiting::Size(SizeAsk {
                request,
                probe: None,
                confirmation: None,
            }) => HostStep::Write(request.into()),
            Waiting::Size(ask) => HostStep::Size(ask),
            Waiting::Turn(request) => HostStep::Turn(request),
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// How many inputs and messages wait.
    pub(super) fn typed(&self) -> usize {
        self.typed
    }

    /// Whether more input and messages wait than the page may send before it is read again.
    pub(super) fn is_full(&self) -> bool {
        self.bytes > OUTBOX_LIMIT_BYTES || self.typed > OUTBOX_LIMIT_COUNT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: Size = Size { cols: 80, rows: 24 };
    const LARGE: Size = Size {
        cols: 200,
        rows: 60,
    };

    fn steps(outbox: &mut Outbox) -> Vec<HostStep> {
        std::iter::from_fn(|| outbox.pop()).collect()
    }

    fn drained(outbox: &mut Outbox) -> Vec<Message> {
        steps(outbox)
            .into_iter()
            .map(|step| match step {
                HostStep::Write(message) => message,
                other => panic!("no message: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn turns_at_the_prompt_keep_their_place_among_the_input() {
        let mut outbox = Outbox::default();
        outbox.push_size(SizeRequest::Take(SMALL));
        outbox.push_turn(TurnRequest::Hold);
        outbox.push_input(b"path".to_vec());
        outbox.push_size(SizeRequest::Release);
        outbox.push_turn(TurnRequest::Release);

        assert_eq!(
            steps(&mut outbox),
            [
                HostStep::Turn(TurnRequest::Hold),
                HostStep::Write(Message::Input(b"path".to_vec())),
                HostStep::Write(Message::ReleaseSize),
                HostStep::Turn(TurnRequest::Release),
            ]
        );
    }

    #[test]
    fn a_repeated_hold_that_still_waits_is_kept_once() {
        let mut outbox = Outbox::default();
        outbox.push_turn(TurnRequest::Hold);
        outbox.push_turn(TurnRequest::Hold);
        assert!(outbox.holds_next());
        assert_eq!(outbox.last_turn(), Some(TurnRequest::Hold));

        outbox.push_turn(TurnRequest::Release);

        assert_eq!(outbox.last_turn(), Some(TurnRequest::Release));
        assert_eq!(
            steps(&mut outbox),
            [
                HostStep::Turn(TurnRequest::Hold),
                HostStep::Turn(TurnRequest::Release)
            ]
        );
        assert_eq!(outbox.last_turn(), None);
        assert!(!outbox.holds_next());
    }

    #[test]
    fn a_release_put_first_leaves_the_rest_in_order() {
        let mut outbox = Outbox::default();
        outbox.push_input(b"x".to_vec());
        outbox.push_size(SizeRequest::Take(SMALL));
        assert!(!outbox.holds());
        outbox.push_turn(TurnRequest::Hold);
        assert!(outbox.holds());

        outbox.push_release_first();
        outbox.push_size(SizeRequest::Release);

        assert_eq!(
            steps(&mut outbox),
            [
                HostStep::Turn(TurnRequest::Release),
                HostStep::Write(Message::Input(b"x".to_vec())),
                HostStep::Turn(TurnRequest::Hold),
                HostStep::Write(Message::ReleaseSize),
            ]
        );
    }

    #[test]
    fn the_latest_requests_are_kept_when_input_and_messages_are_dropped() {
        let mut outbox = Outbox::default();
        outbox.push_turn(TurnRequest::Hold);
        outbox.push_input(vec![b'x'; OUTBOX_LIMIT_BYTES]);
        outbox.push_turn(TurnRequest::Release);
        outbox.push_message("hello".into());
        outbox.push_size(SizeRequest::Take(SMALL));
        assert!(outbox.is_full());

        assert_eq!(outbox.keep_latest_requests(), 2);

        assert!(!outbox.is_full());
        assert_eq!(outbox.typed(), 0);
        assert_eq!(
            steps(&mut outbox),
            [
                HostStep::Write(Message::TakeSize(SMALL)),
                HostStep::Turn(TurnRequest::Release),
            ]
        );
    }

    #[test]
    fn input_and_messages_are_written_in_the_order_they_were_pushed() {
        let mut outbox = Outbox::default();
        outbox.push_input(b"a".to_vec());
        outbox.push_message("hello".into());
        outbox.push_input(b"b".to_vec());

        assert_eq!(
            drained(&mut outbox),
            [
                Message::Input(b"a".to_vec()),
                Message::Message {
                    text: "hello".into()
                },
                Message::Input(b"b".to_vec()),
            ]
        );
        assert!(outbox.is_empty());
    }

    #[test]
    fn a_second_size_request_replaces_the_first_and_goes_to_the_end() {
        let mut outbox = Outbox::default();
        outbox.push_size(SizeRequest::Take(SMALL));
        outbox.push_input(b"x".to_vec());
        outbox.push_size(SizeRequest::Take(LARGE));
        outbox.push_input(b"y".to_vec());

        assert_eq!(
            drained(&mut outbox),
            [
                Message::Input(b"x".to_vec()),
                Message::TakeSize(LARGE),
                Message::Input(b"y".to_vec()),
            ]
        );
    }

    #[test]
    fn a_release_after_a_fit_is_not_overtaken_by_it() {
        let mut outbox = Outbox::default();
        outbox.push_input(b"before".to_vec());
        outbox.push_size(SizeRequest::Take(SMALL));
        outbox.push_size(SizeRequest::Release);

        assert_eq!(
            drained(&mut outbox),
            [Message::Input(b"before".to_vec()), Message::ReleaseSize]
        );
    }

    #[test]
    fn a_size_request_pushed_after_the_last_was_written_waits_again() {
        let mut outbox = Outbox::default();
        outbox.push_size(SizeRequest::Take(SMALL));
        outbox.push_input(b"x".to_vec());
        assert_eq!(
            outbox.pop(),
            Some(HostStep::Write(Message::TakeSize(SMALL)))
        );

        outbox.push_size(SizeRequest::Release);

        assert_eq!(
            drained(&mut outbox),
            [Message::Input(b"x".to_vec()), Message::ReleaseSize]
        );
    }

    #[test]
    fn the_outbox_is_full_only_above_the_limit() {
        let mut outbox = Outbox::default();
        outbox.push_input(vec![b'x'; OUTBOX_LIMIT_BYTES - 5]);
        outbox.push_message("hello".into());
        outbox.push_size(SizeRequest::Take(SMALL));
        assert!(!outbox.is_full());

        outbox.push_input(b"!".to_vec());
        assert!(outbox.is_full());

        outbox.pop();
        assert!(!outbox.is_full());
    }

    #[test]
    fn the_outbox_is_full_above_the_limit_by_count_of_inputs_and_messages() {
        let mut outbox = Outbox::default();
        for _ in 1..OUTBOX_LIMIT_COUNT {
            outbox.push_input(b"x".to_vec());
        }
        outbox.push_message("hello".into());
        outbox.push_size(SizeRequest::Take(SMALL));
        outbox.push_turn(TurnRequest::Hold);
        assert!(!outbox.is_full());

        outbox.push_input(b"!".to_vec());
        assert!(outbox.is_full());

        outbox.pop();
        assert!(!outbox.is_full());
    }

    #[test]
    fn the_waiting_size_request_can_be_taken_out() {
        let mut outbox = Outbox::default();
        outbox.push_input(b"x".to_vec());
        outbox.push_size(SizeRequest::Release);
        outbox.push_input(b"y".to_vec());

        assert_eq!(outbox.take_size(), Some(SizeRequest::Release.into()));
        assert_eq!(outbox.take_size(), None);
        assert_eq!(
            drained(&mut outbox),
            [Message::Input(b"x".to_vec()), Message::Input(b"y".to_vec())]
        );
    }

    #[test]
    fn nothing_is_taken_out_once_the_size_request_was_written() {
        let mut outbox = Outbox::default();
        outbox.push_size(SizeRequest::Take(SMALL));
        outbox.pop();

        assert_eq!(outbox.take_size(), None);
    }
}
