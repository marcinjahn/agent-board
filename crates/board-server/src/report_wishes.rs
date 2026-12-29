//! For which sessions the server may ask for a registration report, by session id. A restart
//! forgets it all.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;

/// How long the server waits before it asks the same session under the same session host again.
const ASKED_EVERY: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
struct Session {
    /// When the session ended, until it starts again.
    ended: Option<Timestamp>,
    /// When it was last asked, by the name of the session host its event came from.
    asked: HashMap<String, Instant>,
}

/// Its lock is never held across an await and never takes the board-write lock, so that lock may
/// be held while taking it.
#[derive(Debug, Default)]
pub(crate) struct ReportWishes(Mutex<HashMap<String, Session>>);

impl ReportWishes {
    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Session>> {
        // Every change to the map leaves it whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session ended at `at`. A late event of an id the session no longer goes by must not have
    /// its hook report that id, so it is not asked until it starts again.
    pub fn ended(&self, sid: &str, at: Timestamp) {
        self.sessions().entry(sid.to_owned()).or_default().ended = Some(at);
    }

    /// The session started at `at`, which counts unless that was before its end.
    pub fn started(&self, sid: &str, at: Timestamp) {
        if let Some(session) = self.sessions().get_mut(sid) {
            session.ended.take_if(|ended| *ended <= at);
        }
    }

    /// A registration report linked the session.
    pub fn linked(&self, sid: &str) {
        if let Some(session) = self.sessions().get_mut(sid) {
            session.ended = None;
        }
    }

    /// Whether the session may be asked at `now` through an event from the session host `name`. If
    /// so, it counts as asked.
    pub fn take_turn(&self, sid: &str, name: &str, now: Instant) -> bool {
        let mut sessions = self.sessions();
        let session = sessions.entry(sid.to_owned()).or_default();
        if session.ended.is_some() {
            return false;
        }
        session
            .asked
            .retain(|_, asked| now.saturating_duration_since(*asked) < ASKED_EVERY);
        if session.asked.contains_key(name) {
            return false;
        }
        session.asked.insert(name.to_owned(), now);
        true
    }

    pub fn forget(&self, sid: &str) {
        self.sessions().remove(sid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(1_765_782_000 + second).unwrap()
    }

    #[test]
    fn a_session_is_asked_once_in_ten_seconds_under_each_session_host() {
        let wishes = ReportWishes::default();
        let first = Instant::now();
        let almost = first + ASKED_EVERY.saturating_sub(Duration::from_millis(1));

        assert!(wishes.take_turn("a", "work", first));
        assert!(!wishes.take_turn("a", "work", first));
        assert!(wishes.take_turn("a", "other", almost));
        assert!(wishes.take_turn("b", "work", almost));
        assert!(!wishes.take_turn("a", "work", almost));

        assert!(wishes.take_turn("a", "work", first + ASKED_EVERY));
        assert!(!wishes.take_turn("a", "other", first + ASKED_EVERY));
    }

    #[test]
    fn turns_older_than_ten_seconds_are_dropped() {
        let wishes = ReportWishes::default();
        let first = Instant::now();
        for name in ["one", "two", "three"] {
            assert!(wishes.take_turn("a", name, first));
        }

        assert!(wishes.take_turn("a", "four", first + ASKED_EVERY));

        assert_eq!(wishes.sessions()["a"].asked.len(), 1);
    }

    #[test]
    fn an_ended_session_is_not_asked_until_it_starts_again() {
        for (started, is_asked) in [(9, false), (10, true), (11, true)] {
            let wishes = ReportWishes::default();
            wishes.ended("a", at(10));
            assert!(!wishes.take_turn("a", "work", Instant::now()));

            wishes.started("a", at(started));

            assert_eq!(
                wishes.take_turn("a", "work", Instant::now()),
                is_asked,
                "started at {started}"
            );
        }
    }

    #[test]
    fn an_ended_session_is_asked_again_once_it_is_linked_or_forgotten() {
        for revive in [ReportWishes::linked, ReportWishes::forget] {
            let wishes = ReportWishes::default();
            wishes.ended("a", at(10));

            revive(&wishes, "a");

            assert!(wishes.take_turn("a", "work", Instant::now()));
        }
    }

    #[test]
    fn a_link_leaves_the_turns_as_they_are() {
        let wishes = ReportWishes::default();
        let now = Instant::now();
        assert!(wishes.take_turn("a", "work", now));

        wishes.linked("a");

        assert!(!wishes.take_turn("a", "work", now));
    }
}
