//! What waits to be sent to one page.
//!
//! The task reading from the session host pushes without ever waiting, so a page that reads
//! slowly cannot hold the session host connection up: when the queue would overflow it is
//! emptied and reports it, and the caller rejoins the session to give the page a fresh snapshot.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

use super::frames::ServerFrame;

/// The most pending terminal bytes the queue of one page holds.
pub(super) const PAGE_QUEUE_BYTES: usize = 1024 * 1024;

/// What a frame counts for: they are all small.
const FRAME_COST: usize = 64;

/// One thing to send to the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outgoing {
    /// Terminal bytes, sent as one binary frame.
    Bytes(Vec<u8>),
    /// A text frame.
    Frame(ServerFrame),
}

/// What became of a pushed item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pushed {
    Queued,
    /// The item did not fit: the queue was emptied and the item dropped with it.
    Overflowed,
    /// The queue no longer takes items.
    Closed,
}

/// A handle on the queue of one page, shared by the task that pushes and the one that writes.
#[derive(Debug, Clone)]
pub(super) struct PageQueue {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    /// The most bytes the queue holds, apart from what is pushed in any case.
    limit_bytes: usize,
    state: Mutex<State>,
    /// Holds a permit while there may be something for the single consuming task to find.
    wake: Notify,
}

#[derive(Debug, Default)]
struct State {
    items: VecDeque<Outgoing>,
    bytes: usize,
    closed: bool,
    /// Whether the page went.
    abandoned: bool,
}

impl PageQueue {
    pub(super) fn new(limit_bytes: usize) -> Self {
        Self {
            shared: Arc::new(Shared {
                limit_bytes,
                state: Mutex::default(),
                wake: Notify::new(),
            }),
        }
    }

    /// Queues `item` unless it does not fit within the limit; then the queue is emptied instead
    /// and the caller is expected to rejoin the session. Once the page went, the item counts as
    /// queued and is thrown away.
    pub(super) fn push(&self, item: Outgoing) -> Pushed {
        let cost = cost(&item);
        let mut state = self.state();
        if state.abandoned {
            return Pushed::Queued;
        }
        if state.closed {
            return Pushed::Closed;
        }
        if cost > self.shared.limit_bytes.saturating_sub(state.bytes) {
            state.clear();
            return Pushed::Overflowed;
        }
        state.bytes += cost;
        state.items.push_back(item);
        drop(state);
        self.shared.wake.notify_one();
        Pushed::Queued
    }

    /// Queues `frame` also beyond the limit, for a caller that cannot rejoin the session. The next
    /// item that is pushed overflows then.
    pub(super) fn push_in_any_case(&self, frame: ServerFrame) {
        let item = Outgoing::Frame(frame);
        let mut state = self.state();
        if state.abandoned || state.closed {
            return;
        }
        state.bytes += cost(&item);
        state.items.push_back(item);
        drop(state);
        self.shared.wake.notify_one();
    }

    /// Accepts no more items; what is queued can still be taken.
    pub(super) fn close(&self) {
        self.state().closed = true;
        self.shared.wake.notify_one();
    }

    /// Nobody takes the items any more: those that wait and all later ones are thrown away.
    pub(super) fn abandon(&self) {
        let mut state = self.state();
        state.abandoned = true;
        state.clear();
    }

    /// The next item, waiting while the queue is empty and open; `None` once it is closed and
    /// empty. Meant for one task at a time.
    pub(super) async fn next(&self) -> Option<Outgoing> {
        loop {
            {
                let mut state = self.state();
                if let Some(item) = state.items.pop_front() {
                    state.bytes -= cost(&item);
                    return Some(item);
                }
                if state.closed {
                    return None;
                }
            }
            self.shared.wake.notified().await;
        }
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
        self.items.clear();
        self.bytes = 0;
    }
}

fn cost(item: &Outgoing) -> usize {
    match item {
        Outgoing::Bytes(bytes) => bytes.len(),
        Outgoing::Frame(_) => FRAME_COST,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    fn bytes(len: usize) -> Outgoing {
        Outgoing::Bytes(vec![b'x'; len])
    }

    fn frame() -> Outgoing {
        Outgoing::Frame(ServerFrame::Alive)
    }

    fn len_bytes(queue: &PageQueue) -> usize {
        queue.state().bytes
    }

    fn is_empty(queue: &PageQueue) -> bool {
        queue.state().items.is_empty()
    }

    #[tokio::test(flavor = "current_thread")]
    async fn items_come_out_in_the_order_they_went_in() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let reset = Outgoing::Frame(ServerFrame::Reset);
        assert_eq!(queue.push(reset.clone()), Pushed::Queued);
        assert_eq!(queue.push(bytes(3)), Pushed::Queued);
        assert_eq!(queue.push(frame()), Pushed::Queued);

        assert_eq!(queue.next().await, Some(reset));
        assert_eq!(queue.next().await, Some(bytes(3)));
        assert_eq!(queue.next().await, Some(frame()));
        assert!(is_empty(&queue));
        assert_eq!(len_bytes(&queue), 0);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bytes_cost_their_length_and_frames_cost_sixty_four() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        queue.push(bytes(100));
        queue.push(frame());
        assert_eq!(len_bytes(&queue), 100 + 64);

        queue.next().await;
        assert_eq!(len_bytes(&queue), 64);
        queue.next().await;
        assert_eq!(len_bytes(&queue), 0);
    }

    #[test]
    fn frames_fill_the_limit_at_sixty_four_bytes_each() {
        let queue = PageQueue::new(3 * 64);

        assert_eq!(queue.push(frame()), Pushed::Queued);
        assert_eq!(queue.push(frame()), Pushed::Queued);
        assert_eq!(queue.push(frame()), Pushed::Queued);
        assert_eq!(queue.push(frame()), Pushed::Overflowed);
    }

    #[test]
    fn an_item_that_exactly_fills_the_limit_fits() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        assert_eq!(queue.push(bytes(PAGE_QUEUE_BYTES - 5)), Pushed::Queued);
        assert_eq!(queue.push(bytes(5)), Pushed::Queued);
        assert_eq!(len_bytes(&queue), PAGE_QUEUE_BYTES);
        assert_eq!(queue.push(bytes(1)), Pushed::Overflowed);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn overflow_empties_the_queue_and_later_pushes_are_accepted() {
        let queue = PageQueue::new(1000);
        assert_eq!(queue.push(bytes(600)), Pushed::Queued);
        assert_eq!(queue.push(frame()), Pushed::Queued);

        assert_eq!(queue.push(bytes(400)), Pushed::Overflowed);
        assert!(is_empty(&queue));
        assert_eq!(len_bytes(&queue), 0);

        assert_eq!(queue.push(bytes(1000)), Pushed::Queued);
        assert_eq!(queue.next().await, Some(bytes(1000)));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_frame_pushed_in_any_case_is_kept_and_leaves_the_overflow_to_the_next_item() {
        let queue = PageQueue::new(64);
        assert_eq!(queue.push(frame()), Pushed::Queued);
        queue.push_in_any_case(ServerFrame::Reset);
        assert_eq!(queue.next().await, Some(frame()));
        assert_eq!(
            queue.next().await,
            Some(Outgoing::Frame(ServerFrame::Reset))
        );

        assert_eq!(queue.push(frame()), Pushed::Queued);
        queue.push_in_any_case(ServerFrame::Reset);

        assert_eq!(queue.push(bytes(1)), Pushed::Overflowed);
        assert!(is_empty(&queue));
    }

    #[test]
    fn an_item_larger_than_the_limit_overflows_an_empty_queue() {
        let queue = PageQueue::new(100);

        assert_eq!(queue.push(bytes(101)), Pushed::Overflowed);
        assert!(is_empty(&queue));
    }

    #[test]
    fn pushing_never_waits_even_when_nothing_reads() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        // No await point is available here, so this only returns if every push does.
        let pushed: Vec<Pushed> = (0..10).map(|_| queue.push(bytes(256 * 1024))).collect();

        assert_eq!(pushed[..4], [Pushed::Queued; 4]);
        assert_eq!(pushed[4], Pushed::Overflowed);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn close_lets_the_queue_drain_and_then_ends_it() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        queue.push(bytes(1));
        queue.push(bytes(2));
        queue.close();

        assert_eq!(queue.push(bytes(3)), Pushed::Closed);
        assert_eq!(queue.next().await, Some(bytes(1)));
        assert_eq!(queue.next().await, Some(bytes(2)));
        assert_eq!(queue.next().await, None);
        assert_eq!(queue.next().await, None);
    }

    #[test]
    fn a_queue_whose_page_went_takes_everything_and_keeps_nothing() {
        let queue = PageQueue::new(100);
        queue.push(bytes(60));

        queue.abandon();

        assert!(is_empty(&queue));
        assert_eq!(queue.push(bytes(60)), Pushed::Queued);
        assert_eq!(queue.push(bytes(101)), Pushed::Queued);
        queue.close();
        assert_eq!(queue.push(frame()), Pushed::Queued);
        assert!(is_empty(&queue));
        assert_eq!(len_bytes(&queue), 0);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn next_wakes_on_push() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let waiting = tokio::spawn({
            let queue = queue.clone();
            async move { queue.next().await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        queue.push(bytes(7));

        assert_eq!(
            timeout(SOON, waiting).await.unwrap().unwrap(),
            Some(bytes(7))
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn next_wakes_on_close() {
        let queue = PageQueue::new(PAGE_QUEUE_BYTES);
        let waiting = tokio::spawn({
            let queue = queue.clone();
            async move { queue.next().await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        queue.close();

        assert_eq!(timeout(SOON, waiting).await.unwrap().unwrap(), None);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn next_keeps_waiting_when_an_overflow_left_the_queue_empty() {
        let queue = PageQueue::new(100);
        queue.push(bytes(1));
        queue.push(bytes(101));
        assert!(is_empty(&queue));
        let waiting = tokio::spawn({
            let queue = queue.clone();
            async move { queue.next().await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        queue.push(frame());

        assert_eq!(
            timeout(SOON, waiting).await.unwrap().unwrap(),
            Some(frame())
        );
    }
}
