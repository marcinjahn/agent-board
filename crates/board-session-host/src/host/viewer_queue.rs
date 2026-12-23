//! The outgoing queue of one viewer.
//!
//! The session pushes without ever waiting, so a viewer that reads slowly cannot hold the session
//! up: when the queue would overflow it is emptied and reports it, and the session resynchronises
//! that viewer alone. Only replies, which no resynchronisation repeats, stay in an emptied queue.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

use crate::protocol::{MAX_PAYLOAD, Message};

/// The most payload bytes a viewer's queue holds. It exceeds the largest single message, and holds
/// the snapshot of any screen a terminal has, so a resynchronisation fits in an emptied queue.
pub(super) const VIEWER_QUEUE_BYTES: usize = 4 * 1024 * 1024;
const _: () = assert!(VIEWER_QUEUE_BYTES > MAX_PAYLOAD);

/// What a message that carries no terminal bytes counts for: they are all small.
const SMALL_MESSAGE_COST: usize = 64;

/// What became of a pushed message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pushed {
    Queued,
    /// The message did not fit: the queue was emptied and the message dropped with it, except for
    /// replies.
    Overflowed,
    /// The queue no longer takes messages.
    Closed,
}

/// A handle on one viewer's queue, shared by the session that pushes and the writer that pops.
#[derive(Debug, Clone)]
pub(super) struct ViewerQueue {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    /// The most payload bytes the queue holds.
    budget: usize,
    state: Mutex<State>,
    /// Holds a permit while there may be something for the single popping task to find.
    wake: Notify,
}

#[derive(Debug, Default)]
struct State {
    messages: VecDeque<Message>,
    bytes: usize,
    closed: bool,
}

impl ViewerQueue {
    pub(super) fn new() -> Self {
        Self::with_budget(VIEWER_QUEUE_BYTES)
    }

    pub(super) fn with_budget(budget: usize) -> Self {
        Self {
            shared: Arc::new(Shared {
                budget,
                state: Mutex::default(),
                wake: Notify::new(),
            }),
        }
    }

    /// Queues `message` unless it does not fit in the budget; then the queue is emptied instead
    /// and the caller is expected to resynchronise the viewer. A reply is queued even then, unless
    /// replies alone fill the queue, which leaves no room for the resynchronisation either.
    pub(super) fn push(&self, message: Message) -> Pushed {
        let cost = cost(&message);
        let mut state = self.state();
        if state.closed {
            return Pushed::Closed;
        }
        let fits = cost <= self.shared.budget - state.bytes;
        if !fits {
            state.keep_replies();
            if !is_reply(&message) || cost > self.shared.budget - state.bytes {
                return Pushed::Overflowed;
            }
        }
        state.bytes += cost;
        state.messages.push_back(message);
        drop(state);
        self.shared.wake.notify_one();
        if fits {
            Pushed::Queued
        } else {
            Pushed::Overflowed
        }
    }

    /// Queues `messages` together, after what is queued; when they do not all fit there, in place
    /// of it. Only messages that do not fit even in an emptied queue overflow it: the queue is
    /// emptied and none is queued.
    pub(super) fn push_replacing(&self, messages: Vec<Message>) -> Pushed {
        let cost = messages.iter().map(cost).sum::<usize>();
        let mut state = self.state();
        if state.closed {
            return Pushed::Closed;
        }
        if cost > self.shared.budget - state.bytes {
            state.keep_replies();
            if cost > self.shared.budget - state.bytes {
                return Pushed::Overflowed;
            }
        }
        state.bytes += cost;
        state.messages.extend(messages);
        drop(state);
        self.shared.wake.notify_one();
        Pushed::Queued
    }

    /// Accepts no more messages; what is queued can still be popped.
    pub(super) fn close(&self) {
        self.state().closed = true;
        self.shared.wake.notify_one();
    }

    /// Empties the queue and closes it.
    pub(super) fn discard(&self) {
        let mut state = self.state();
        state.clear();
        state.closed = true;
        drop(state);
        self.shared.wake.notify_one();
    }

    /// The next message, waiting while the queue is empty and open; `None` once it is closed and
    /// empty. Meant for one task at a time.
    pub(super) async fn pop(&self) -> Option<Message> {
        loop {
            {
                let mut state = self.state();
                if let Some(message) = state.messages.pop_front() {
                    state.bytes -= cost(&message);
                    return Some(message);
                }
                if state.closed {
                    return None;
                }
            }
            self.shared.wake.notified().await;
        }
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.state().messages.is_empty()
    }

    #[cfg(test)]
    fn len_bytes(&self) -> usize {
        self.state().bytes
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // The state is consistent between its updates, so a panicking holder leaves nothing to
        // repair.
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn clear(&mut self) {
        self.messages.clear();
        self.bytes = 0;
    }

    /// Drops everything a resynchronisation makes up for.
    fn keep_replies(&mut self) {
        self.messages.retain(is_reply);
        self.bytes = self.messages.iter().map(cost).sum();
    }
}

/// Whether the viewer waits for `message`, which tells it nothing of the session's state.
fn is_reply(message: &Message) -> bool {
    matches!(message, Message::Handled)
}

fn cost(message: &Message) -> usize {
    match message {
        Message::Output(bytes) | Message::Snapshot(bytes) => bytes.len(),
        _ => SMALL_MESSAGE_COST,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    fn output(len: usize) -> Message {
        Message::Output(vec![b'x'; len])
    }

    fn exit(exit_code: u8) -> Message {
        Message::Exit { exit_code }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn messages_come_out_in_the_order_they_went_in() {
        let queue = ViewerQueue::new();
        assert_eq!(queue.push(exit(1)), Pushed::Queued);
        assert_eq!(queue.push(output(3)), Pushed::Queued);
        assert_eq!(queue.push(exit(2)), Pushed::Queued);

        assert_eq!(queue.pop().await, Some(exit(1)));
        assert_eq!(queue.pop().await, Some(output(3)));
        assert_eq!(queue.pop().await, Some(exit(2)));
        assert!(queue.is_empty());
        assert_eq!(queue.len_bytes(), 0);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bytes_are_counted_by_payload_and_released_on_pop() {
        let queue = ViewerQueue::new();
        queue.push(output(100));
        queue.push(exit(0));
        assert_eq!(queue.len_bytes(), 100 + SMALL_MESSAGE_COST);

        queue.pop().await;
        assert_eq!(queue.len_bytes(), SMALL_MESSAGE_COST);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_snapshot_is_counted_by_its_payload() {
        let queue = ViewerQueue::new();

        assert_eq!(
            queue.push(Message::Snapshot(vec![b'x'; 100])),
            Pushed::Queued
        );
        assert_eq!(queue.len_bytes(), 100);
        queue.pop().await;
        assert_eq!(queue.len_bytes(), 0);
        assert_eq!(
            queue.push(Message::Snapshot(vec![b'x'; VIEWER_QUEUE_BYTES + 1])),
            Pushed::Overflowed
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn pushing_never_waits_even_when_nothing_reads() {
        let queue = ViewerQueue::new();
        // No await point: on a current-thread runtime nothing else could make progress, so this
        // only returns if every push does.
        let pushed: Vec<Pushed> = (0..10).map(|_| queue.push(output(MAX_PAYLOAD))).collect();

        assert_eq!(pushed[..4], [Pushed::Queued; 4]);
        assert_eq!(pushed[4], Pushed::Overflowed);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn overflow_empties_the_queue_and_later_pushes_are_accepted() {
        let queue = ViewerQueue::new();
        for _ in 0..4 {
            assert_eq!(queue.push(output(MAX_PAYLOAD)), Pushed::Queued);
        }

        assert_eq!(queue.push(output(1)), Pushed::Overflowed);
        assert!(queue.is_empty());
        assert_eq!(queue.len_bytes(), 0);

        assert_eq!(queue.push(output(MAX_PAYLOAD)), Pushed::Queued);
        assert_eq!(queue.pop().await, Some(output(MAX_PAYLOAD)));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_message_larger_than_the_remaining_budget_overflows_a_nearly_empty_queue() {
        let queue = ViewerQueue::new();
        assert_eq!(queue.push(output(100)), Pushed::Queued);

        assert_eq!(
            queue.push(output(VIEWER_QUEUE_BYTES - 50)),
            Pushed::Overflowed
        );
        assert!(queue.is_empty());
        assert_eq!(queue.len_bytes(), 0);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_message_that_exactly_fills_the_budget_fits() {
        let queue = ViewerQueue::new();
        assert_eq!(queue.push(output(VIEWER_QUEUE_BYTES - 5)), Pushed::Queued);
        assert_eq!(queue.push(output(5)), Pushed::Queued);
        assert_eq!(queue.len_bytes(), VIEWER_QUEUE_BYTES);
        assert_eq!(queue.push(output(1)), Pushed::Overflowed);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn close_lets_the_queue_drain_and_then_ends_it() {
        let queue = ViewerQueue::new();
        queue.push(exit(1));
        queue.push(exit(2));
        queue.close();

        assert_eq!(queue.push(exit(3)), Pushed::Closed);
        assert_eq!(queue.pop().await, Some(exit(1)));
        assert_eq!(queue.pop().await, Some(exit(2)));
        assert_eq!(queue.pop().await, None);
        assert_eq!(queue.pop().await, None);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn discard_drops_what_is_queued_and_ends_at_once() {
        let queue = ViewerQueue::new();
        queue.push(output(10));
        queue.push(exit(1));
        queue.discard();

        assert!(queue.is_empty());
        assert_eq!(queue.len_bytes(), 0);
        assert_eq!(queue.push(exit(2)), Pushed::Closed);
        assert_eq!(timeout(SOON, queue.pop()).await, Ok(None));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_waiting_pop_wakes_on_push() {
        let queue = ViewerQueue::new();
        let waiting = tokio::spawn({
            let queue = queue.clone();
            async move { queue.pop().await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        queue.push(exit(7));

        assert_eq!(
            timeout(SOON, waiting).await.unwrap().unwrap(),
            Some(exit(7))
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_waiting_pop_wakes_on_close() {
        let queue = ViewerQueue::new();
        let waiting = tokio::spawn({
            let queue = queue.clone();
            async move { queue.pop().await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        queue.close();

        assert_eq!(timeout(SOON, waiting).await.unwrap().unwrap(), None);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_waiting_pop_wakes_on_discard() {
        let queue = ViewerQueue::new();
        let waiting = tokio::spawn({
            let queue = queue.clone();
            async move { queue.pop().await }
        });
        tokio::task::yield_now().await;

        queue.discard();

        assert_eq!(timeout(SOON, waiting).await.unwrap().unwrap(), None);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_pop_keeps_waiting_when_an_overflow_left_the_queue_empty() {
        let queue = ViewerQueue::new();
        queue.push(output(1));
        queue.push(output(VIEWER_QUEUE_BYTES));
        assert!(queue.is_empty());
        let waiting = tokio::spawn({
            let queue = queue.clone();
            async move { queue.pop().await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        queue.push(exit(9));

        assert_eq!(
            timeout(SOON, waiting).await.unwrap().unwrap(),
            Some(exit(9))
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn replacing_pushes_queue_the_messages_after_the_backlog_when_they_fit() {
        let queue = ViewerQueue::with_budget(100 + 2 * SMALL_MESSAGE_COST);
        queue.push(output(100));

        assert_eq!(queue.push_replacing(vec![exit(1), exit(2)]), Pushed::Queued);

        assert_eq!(queue.len_bytes(), 100 + 2 * SMALL_MESSAGE_COST);
        assert_eq!(drain(&queue).await, [output(100), exit(1), exit(2)]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn replacing_pushes_drop_the_backlog_when_the_messages_do_not_fit_after_it() {
        let queue = ViewerQueue::with_budget(100 + SMALL_MESSAGE_COST);
        queue.push(output(100));

        assert_eq!(queue.push_replacing(vec![exit(1), exit(2)]), Pushed::Queued);

        assert_eq!(queue.len_bytes(), 2 * SMALL_MESSAGE_COST);
        assert_eq!(drain(&queue).await, [exit(1), exit(2)]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn replacing_pushes_that_do_not_fit_even_alone_empty_the_queue_and_queue_nothing() {
        let queue = ViewerQueue::with_budget(SMALL_MESSAGE_COST);
        queue.push(exit(1));

        assert_eq!(
            queue.push_replacing(vec![exit(2), exit(3)]),
            Pushed::Overflowed
        );

        assert!(queue.is_empty());
        assert_eq!(queue.len_bytes(), 0);
        assert_eq!(queue.push(exit(4)), Pushed::Queued);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_closed_queue_takes_no_replacing_push() {
        let queue = ViewerQueue::new();
        queue.close();

        assert_eq!(queue.push_replacing(vec![exit(1)]), Pushed::Closed);
        assert!(queue.is_empty());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_replacing_push_wakes_a_waiting_pop() {
        let queue = ViewerQueue::new();
        let waiting = tokio::spawn({
            let queue = queue.clone();
            async move { queue.pop().await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        queue.push_replacing(vec![exit(5)]);

        assert_eq!(
            timeout(SOON, waiting).await.unwrap().unwrap(),
            Some(exit(5))
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_reply_stays_when_the_queue_overflows() {
        let queue = ViewerQueue::with_budget(200);
        queue.push(output(100));
        queue.push(Message::Handled);

        assert_eq!(queue.push(output(100)), Pushed::Overflowed);

        assert_eq!(queue.len_bytes(), SMALL_MESSAGE_COST);
        assert_eq!(queue.push_replacing(vec![output(136)]), Pushed::Queued);
        assert_eq!(drain(&queue).await, [Message::Handled, output(136)]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_reply_that_overflows_the_queue_is_queued_in_the_emptied_one() {
        let queue = ViewerQueue::with_budget(200);
        queue.push(output(200));

        assert_eq!(queue.push(Message::Handled), Pushed::Overflowed);

        assert_eq!(queue.len_bytes(), SMALL_MESSAGE_COST);
        assert_eq!(drain(&queue).await, [Message::Handled]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_reply_stays_when_messages_replace_the_backlog() {
        let queue = ViewerQueue::with_budget(200);
        queue.push(Message::Handled);
        queue.push(output(100));

        assert_eq!(queue.push_replacing(vec![output(130)]), Pushed::Queued);

        assert_eq!(drain(&queue).await, [Message::Handled, output(130)]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn replies_that_nobody_reads_never_exceed_the_budget() {
        let queue = ViewerQueue::with_budget(2 * SMALL_MESSAGE_COST);
        queue.push(Message::Handled);
        queue.push(Message::Handled);

        assert_eq!(queue.push(Message::Handled), Pushed::Overflowed);

        assert_eq!(queue.len_bytes(), 2 * SMALL_MESSAGE_COST);
        assert_eq!(queue.push_replacing(vec![exit(1)]), Pushed::Overflowed);
    }

    async fn drain(queue: &ViewerQueue) -> Vec<Message> {
        queue.close();
        let mut messages = Vec::new();
        while let Some(message) = timeout(SOON, queue.pop()).await.unwrap() {
            messages.push(message);
        }
        messages
    }
}
