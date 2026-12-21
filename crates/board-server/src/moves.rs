//! Which session id took over the link another one held, so that a page looking at the old one
//! can find the new one.
//!
//! This is not kept across restarts: a restart forgets every move. A move decides nothing but where
//! a page looks; the link itself is in the board file.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long a move is remembered.
const MOVE_KEPT_FOR: Duration = Duration::from_hours(1);

/// The moves made, behind a lock of its own. It is never held across an await and never takes the
/// board-write lock, so that lock may be held while taking it.
#[derive(Debug, Default)]
pub(crate) struct Moves {
    moved: Mutex<BTreeMap<String, (String, Instant)>>,
}

impl Moves {
    fn moved_map(&self) -> MutexGuard<'_, BTreeMap<String, (String, Instant)>> {
        // Every change to the map leaves it whole, so a request that panicked leaves nothing
        // half-done behind.
        self.moved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that the link `from` held is now held by `to`. Whatever was remembered as moved away
    /// from `to` is dropped, so that a session resumed under an earlier id leaves no circle.
    pub fn record(&self, from: &str, to: &str, now: Instant) {
        let mut moved = self.moved_map();
        moved.remove(to);
        moved.insert(from.to_owned(), (to.to_owned(), now));
    }

    /// Every move still remembered, from the old session id to the new one.
    pub fn moved(&self, now: Instant) -> BTreeMap<String, String> {
        let mut moved = self.moved_map();
        moved.retain(|_, (_, at)| now.saturating_duration_since(*at) <= MOVE_KEPT_FOR);
        moved
            .iter()
            .map(|(from, (to, _))| (from.clone(), to.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|&(from, to)| (from.to_owned(), to.to_owned()))
            .collect()
    }

    #[test]
    fn an_empty_store_gives_an_empty_map() {
        assert!(Moves::default().moved(Instant::now()).is_empty());
    }

    #[test]
    fn a_move_is_given_until_exactly_the_time_it_is_kept_for_has_passed() {
        let moves = Moves::default();
        let at = Instant::now();
        moves.record("a", "b", at);
        assert_eq!(moves.moved(at), map(&[("a", "b")]));
        assert_eq!(moves.moved(at + MOVE_KEPT_FOR), map(&[("a", "b")]));
        assert!(
            moves
                .moved(at + MOVE_KEPT_FOR + Duration::from_millis(1))
                .is_empty()
        );
        // It is dropped, not only hidden: an earlier time does not bring it back.
        assert!(moves.moved(at).is_empty());
    }

    #[test]
    fn a_move_from_the_new_id_on_keeps_the_chain() {
        let moves = Moves::default();
        let at = Instant::now();
        moves.record("a", "b", at);
        moves.record("b", "c", at);
        assert_eq!(moves.moved(at), map(&[("a", "b"), ("b", "c")]));
    }

    #[test]
    fn a_move_back_to_an_earlier_id_leaves_no_circle() {
        let moves = Moves::default();
        let at = Instant::now();
        moves.record("a", "b", at);
        moves.record("b", "a", at);
        assert_eq!(moves.moved(at), map(&[("b", "a")]));
    }

    #[test]
    fn a_later_move_from_the_same_id_replaces_the_earlier_one() {
        let moves = Moves::default();
        let at = Instant::now();
        moves.record("a", "b", at);
        moves.record("a", "c", at + Duration::from_secs(1));
        assert_eq!(moves.moved(at + Duration::from_secs(1)), map(&[("a", "c")]));
    }
}
