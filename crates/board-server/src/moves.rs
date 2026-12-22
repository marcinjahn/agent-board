//! Which session id took over the link another one held, so that a page looking at the old one
//! can find the new one and late events of the old one are told apart. A move lasts until the old
//! id is linked again or the time it is kept for has passed.
//!
//! This is not kept across restarts: a restart forgets every move. A move decides nothing but where
//! a page looks and whose events are dropped; the link itself is in the board file.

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
    /// from `to` is dropped, so that a move back to an earlier id leaves no circle.
    pub fn record(&self, from: &str, to: &str, now: Instant) {
        let mut moved = self.moved_map();
        moved.remove(to);
        moved.insert(from.to_owned(), (to.to_owned(), now));
    }

    /// Drops the move away from `sid`, which is linked again: it is a session in its own right, so
    /// its events are not late ones.
    pub fn forget(&self, sid: &str) {
        self.moved_map().remove(sid);
    }

    /// Whether the link `sid` held is remembered as moved to another session id.
    pub fn is_moved(&self, sid: &str, now: Instant) -> bool {
        self.moved_map()
            .get(sid)
            .is_some_and(|(_, at)| is_remembered(*at, now))
    }

    /// Every move still remembered, from the old session id to the new one.
    pub fn moved(&self, now: Instant) -> BTreeMap<String, String> {
        let mut moved = self.moved_map();
        moved.retain(|_, (_, at)| is_remembered(*at, now));
        moved
            .iter()
            .map(|(from, (to, _))| (from.clone(), to.clone()))
            .collect()
    }
}

fn is_remembered(moved_at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(moved_at) <= MOVE_KEPT_FOR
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
    fn only_the_id_that_lost_the_link_is_moved_and_as_long_as_the_move_is_kept() {
        let moves = Moves::default();
        let at = Instant::now();
        moves.record("a", "b", at);
        assert!(moves.is_moved("a", at + MOVE_KEPT_FOR));
        assert!(!moves.is_moved("b", at));
        assert!(!moves.is_moved("a", at + MOVE_KEPT_FOR + Duration::from_millis(1)));
        moves.record("b", "a", at);
        assert!(!moves.is_moved("a", at));
    }

    #[test]
    fn forgetting_an_id_drops_only_the_move_away_from_it() {
        let moves = Moves::default();
        let at = Instant::now();
        moves.record("a", "b", at);
        moves.record("b", "c", at);
        moves.forget("b");
        assert!(!moves.is_moved("b", at));
        assert_eq!(moves.moved(at), map(&[("a", "b")]));
        // An id that nothing moved away from is left as it is.
        moves.forget("c");
        assert_eq!(moves.moved(at), map(&[("a", "b")]));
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
