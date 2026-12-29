//! What each session's events say it is doing, by session id.
//!
//! The derived state is also in the board file, with every dialog that is shown as open or not proven
//! over and whose it is, and a restarted server takes it up again from there. What the session is
//! doing "now", its mirrored items and its excerpt are held in memory only, so a restart forgets
//! them.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use board_core::derived_state::{Now, SessionActivity, ShownActivity, StoredState};
use board_core::session_event::SessionEvent;
use jiff::Timestamp;
use serde_json::Value;

use crate::report_wishes::ReportWishes;

/// The activities, behind a lock of its own. It is never held across an await and never takes the
/// board-write lock, so that lock may be held while taking it.
#[derive(Debug, Default)]
pub(crate) struct Activities {
    sessions: Mutex<HashMap<String, SessionActivity>>,
    report_wishes: ReportWishes,
}

impl Activities {
    fn sessions(&self) -> MutexGuard<'_, HashMap<String, SessionActivity>> {
        // The rules never leave an activity half-applied, so a request that panicked elsewhere
        // leaves nothing half-done behind.
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes in an event of the session and gives the derived state it leads to, as it is to be
    /// stored. The first event since the server started continues from `stored`, the derived state
    /// in the board file.
    pub fn apply(
        &self,
        sid: &str,
        event: &SessionEvent,
        stored: Option<&Value>,
    ) -> Option<StoredState> {
        let mut sessions = self.sessions();
        let activity = sessions
            .entry(sid.to_owned())
            .or_insert_with(|| restored(stored));
        activity.apply(event);
        activity.stored_state()
    }

    /// What `ask` reads from the session's activity. While no event was taken in since the server
    /// started, that is what `stored`, the derived state in the board file, tells.
    pub fn read<T>(
        &self,
        sid: &str,
        stored: Option<&Value>,
        ask: impl FnOnce(&SessionActivity) -> T,
    ) -> T {
        let sessions = self.sessions();
        match sessions.get(sid) {
            Some(activity) => ask(activity),
            None => ask(&restored(stored)),
        }
    }

    /// The latest thing the session said it is doing.
    pub fn now(&self, sid: &str) -> Option<Now> {
        self.sessions().get(sid)?.now().cloned()
    }

    /// What the board shows of the session at the time `at`, if any of its events were taken in.
    pub fn shown(&self, sid: &str, at: Timestamp) -> Option<ShownActivity> {
        Some(self.sessions().get(sid)?.shown_at(at))
    }

    /// For which sessions the server may ask for a registration report.
    pub const fn report_wishes(&self) -> &ReportWishes {
        &self.report_wishes
    }

    pub fn forget(&self, sid: &str) {
        self.sessions().remove(sid);
        self.report_wishes.forget(sid);
    }
}

fn restored(stored: Option<&Value>) -> SessionActivity {
    stored.map_or_else(SessionActivity::default, SessionActivity::from_stored)
}

#[cfg(test)]
mod tests {
    use board_core::session_event::Line;
    use serde_json::json;

    use super::*;

    fn event(name: &str, second: i64) -> SessionEvent {
        let at = Timestamp::from_second(1_765_782_000 + second).unwrap();
        SessionEvent::new("work", name, at)
    }

    fn call(second: i64) -> SessionEvent {
        SessionEvent {
            tool: Some("Bash".to_owned()),
            description: Line::new("Run the tests"),
            ..event("PreToolUse", second)
        }
    }

    fn state(derived: Option<StoredState>) -> Value {
        json!(derived.expect("a derived state"))["state"].clone()
    }

    #[test]
    fn sessions_are_kept_apart() {
        let activities = Activities::default();

        let a = activities.apply("a", &call(1), None);
        let b = activities.apply("b", &event("Stop", 2), None);

        assert_eq!(state(a), "working");
        assert_eq!(state(b), "your_turn");
        assert!(activities.now("a").is_some());
        assert_eq!(activities.now("b"), None);
    }

    #[test]
    fn only_the_first_event_continues_from_the_stored_state() {
        let activities = Activities::default();
        let stored = json!({
            "state": "your_turn",
            "reason": "finished",
            "since": "2025-12-15T07:00:00.000Z",
        });
        let unmoving = event("Notification", 1);

        assert_eq!(
            state(activities.apply("a", &unmoving, Some(&stored))),
            "your_turn"
        );
        assert_eq!(state(activities.apply("a", &unmoving, None)), "your_turn");
    }

    #[test]
    fn a_forgotten_session_starts_anew() {
        let activities = Activities::default();
        activities.apply("a", &call(1), None);

        activities.forget("a");

        assert_eq!(activities.now("a"), None);
        assert_eq!(activities.apply("a", &event("Notification", 2), None), None);
    }
}
