//! What the server knows of each session's watchers since it started.
//!
//! This is not kept across restarts: a restart drops the held requests, and a watcher that asks
//! again is heard again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use board_core::deploy::HUB_GRACE;
use tokio::sync::Notify;

/// A session counts as listening this long after its watcher was last heard: the time a watcher
/// takes to ask again once a held request was answered.
const LISTEN_GAP: Duration = Duration::from_secs(5);

/// The `ended` of a watcher that its session stopped on purpose, which a hub does not come back
/// from.
const SIGNAL: &str = "signal";

/// The `ended` of a watcher whose connection closed while its request was held.
const DISCONNECTED: &str = "disconnected";

#[derive(Debug, Default)]
pub(crate) struct Listener {
    /// The watcher served last, if there was one.
    pub watcher: Option<String>,
    /// How many of its requests are held open right now.
    pub held: usize,
    /// When it last asked or was answered.
    pub heard: Option<Instant>,
    /// Why it ended, as it reported or the server saw, until a watcher asks again.
    pub ended: Option<String>,
    /// Notified on every write to the session's board. Waiting on it keeps nobody else from being
    /// served, as long as the board lock is not held meanwhile.
    pub changed: Arc<Notify>,
}

impl Listener {
    fn is_current(&self, watcher: &str) -> bool {
        self.watcher.as_deref() == Some(watcher)
    }

    fn silent_for(&self, now: Instant) -> Option<Duration> {
        self.heard.map(|heard| now.saturating_duration_since(heard))
    }

    /// Whether a watcher is connected: one holds a request open, or asks again just now.
    fn is_listening(&self, now: Instant) -> bool {
        self.ended.is_none()
            && (self.held > 0 || self.silent_for(now).is_some_and(|gap| gap <= LISTEN_GAP))
    }

    fn is_between_watchers(&self, now: Instant, is_live: impl FnOnce() -> bool) -> bool {
        self.ended.as_deref() != Some(SIGNAL)
            && self.silent_for(now).is_some_and(|gap| gap <= HUB_GRACE)
            && is_live()
    }
}

/// The listener of every session that has one, behind a lock of its own. It is never held across
/// an await, and the board lock may be held while taking it, not the other way round.
#[derive(Debug)]
pub(crate) struct Listeners {
    started: Instant,
    unwatched_after: Duration,
    sessions: Mutex<HashMap<String, Listener>>,
}

impl Listeners {
    pub fn new(unwatched_after: Duration) -> Self {
        Self::started_at(Instant::now(), unwatched_after)
    }

    fn started_at(started: Instant, unwatched_after: Duration) -> Self {
        Self {
            started,
            unwatched_after,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_listening(&self, sid: &str) -> bool {
        self.is_listening_at(sid, Instant::now())
    }

    /// Whether the session has gone without a watcher for longer than it takes to start the next.
    /// One that was never heard counts from the start of the server.
    pub fn is_unwatched(&self, sid: &str) -> bool {
        self.is_unwatched_at(sid, Instant::now())
    }

    /// How long the session has gone without a watcher being heard, which counts from the start
    /// of the server for one that never was.
    pub fn unheard_for(&self, sid: &str) -> Duration {
        self.unheard_for_at(sid, Instant::now())
    }

    /// Whether the session's hub is between two watchers: the last one ended, other than by a
    /// signal, not long ago, and `is_live` says the session still runs. The probe is only made
    /// when the rest holds.
    pub fn is_between_watchers(&self, sid: &str, is_live: impl FnOnce() -> bool) -> bool {
        self.is_between_watchers_at(sid, Instant::now(), is_live)
    }

    /// Notes that `watcher` asks for the session's input: it is the session's watcher from now
    /// on, and has not ended.
    pub fn hear(&self, sid: &str, watcher: &str) {
        self.with_mut(sid, |listener| {
            listener.watcher = Some(watcher.to_owned());
            listener.heard = Some(Instant::now());
            listener.ended = None;
        });
    }

    /// Notes why `watcher` ended, unless another watcher was served since.
    pub fn end(&self, sid: &str, watcher: &str, reason: &str) {
        self.with_mut(sid, |listener| {
            if listener.is_current(watcher) {
                listener.ended = Some(reason.to_owned());
            }
        });
    }

    /// What wakes a waiter on a write to the session's board.
    pub fn changed(&self, sid: &str) -> Arc<Notify> {
        self.with(sid, |listener| Arc::clone(&listener.changed))
    }

    /// Counts a request of `watcher` as held open until the returned guard is released or
    /// dropped.
    pub fn hold<'a>(&'a self, sid: &str, watcher: &str) -> Holding<'a> {
        self.with_mut(sid, |listener| listener.held += 1);
        Holding {
            listeners: self,
            sid: sid.to_owned(),
            watcher: watcher.to_owned(),
            released: false,
        }
    }

    /// Wakes whoever waits for a write to the session's board.
    pub fn wake(&self, sid: &str) {
        self.with(sid, |listener| listener.changed.notify_waiters());
    }

    /// Wakes whoever waits for a write to any board.
    pub fn wake_all(&self) {
        for listener in self.lock().values() {
            listener.changed.notify_waiters();
        }
    }

    fn is_listening_at(&self, sid: &str, now: Instant) -> bool {
        self.with(sid, |listener| listener.is_listening(now))
    }

    fn is_unwatched_at(&self, sid: &str, now: Instant) -> bool {
        self.with(sid, |listener| {
            let heard = listener.heard.unwrap_or(self.started);
            !listener.is_listening(now)
                && now.saturating_duration_since(heard) > self.unwatched_after
        })
    }

    fn unheard_for_at(&self, sid: &str, now: Instant) -> Duration {
        self.with(sid, |listener| {
            now.saturating_duration_since(listener.heard.unwrap_or(self.started))
        })
    }

    fn is_between_watchers_at(
        &self,
        sid: &str,
        now: Instant,
        is_live: impl FnOnce() -> bool,
    ) -> bool {
        self.with(sid, |listener| listener.is_between_watchers(now, is_live))
    }

    /// Runs `read` on the session's listener, which a session that was not heard of has as
    /// silent, unheard and not ended.
    fn with<R>(&self, sid: &str, read: impl FnOnce(&Listener) -> R) -> R {
        read(self.lock().entry(sid.to_owned()).or_default())
    }

    fn with_mut<R>(&self, sid: &str, edit: impl FnOnce(&mut Listener) -> R) -> R {
        edit(self.lock().entry(sid.to_owned()).or_default())
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Listener>> {
        // Nothing here is left half-changed by a panic, so the registry stays usable.
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A request held open for a watcher, counted in its listener's `held`.
///
/// The server drops a request's handler when its client closes the connection, and with it this
/// guard, which is how a watcher that went away while held is noticed: dropped without being
/// released, it marks the watcher `disconnected`. Only an answered request counts as hearing the
/// watcher: a dropped one leaves the time it was last heard as it was. It only takes the registry's own short lock,
/// never the board lock, so dropping it never waits on a board write.
#[must_use = "the request counts as held only while the guard lives"]
pub(crate) struct Holding<'a> {
    listeners: &'a Listeners,
    sid: String,
    watcher: String,
    released: bool,
}

impl Holding<'_> {
    /// Ends the hold of a request that is answered.
    pub fn release(mut self) {
        self.released = true;
    }
}

impl Drop for Holding<'_> {
    fn drop(&mut self) {
        self.listeners.with_mut(&self.sid, |listener| {
            listener.held = listener.held.saturating_sub(1);
            if self.released {
                listener.heard = Some(Instant::now());
            } else if listener.is_current(&self.watcher) {
                listener
                    .ended
                    .get_or_insert_with(|| DISCONNECTED.to_owned());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNWATCHED_AFTER: Duration = Duration::from_secs(60);

    fn registry() -> (Listeners, Instant) {
        let started = Instant::now();
        (Listeners::started_at(started, UNWATCHED_AFTER), started)
    }

    fn hear(listeners: &Listeners, sid: &str, edit: impl FnOnce(&mut Listener)) {
        edit(listeners.lock().entry(sid.to_owned()).or_default());
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_session_is_listening_while_it_holds_a_request_or_was_heard_a_moment_ago() {
        let (listeners, started) = registry();
        assert!(!listeners.is_listening_at("s", started));

        hear(&listeners, "s", |listener| listener.heard = Some(started));
        assert!(listeners.is_listening_at("s", started + secs(5)));
        assert!(!listeners.is_listening_at("s", started + secs(6)));

        hear(&listeners, "s", |listener| listener.held = 1);
        assert!(listeners.is_listening_at("s", started + secs(3600)));

        hear(&listeners, "s", |listener| {
            listener.ended = Some("handed_back".into());
        });
        assert!(!listeners.is_listening_at("s", started + secs(1)));
    }

    #[test]
    fn a_session_is_unwatched_once_it_went_unheard_for_longer_than_the_limit() {
        let (listeners, started) = registry();
        assert!(!listeners.is_unwatched_at("never", started + secs(60)));
        assert!(
            listeners.is_unwatched_at("never", started + secs(61)),
            "counts from the start"
        );

        hear(&listeners, "s", |listener| {
            listener.heard = Some(started + secs(100));
        });
        assert!(!listeners.is_unwatched_at("s", started + secs(160)));
        assert!(listeners.is_unwatched_at("s", started + secs(161)));

        hear(&listeners, "s", |listener| listener.held = 2);
        assert!(
            !listeners.is_unwatched_at("s", started + secs(1000)),
            "listening is watched"
        );
    }

    #[test]
    fn the_time_unheard_counts_from_the_last_watcher_or_else_from_the_start() {
        let (listeners, started) = registry();
        assert_eq!(listeners.unheard_for_at("s", started + secs(7)), secs(7));

        hear(&listeners, "s", |listener| {
            listener.heard = Some(started + secs(100));
        });
        assert_eq!(listeners.unheard_for_at("s", started + secs(130)), secs(30));
        assert_eq!(
            listeners.unheard_for_at("other", started + secs(130)),
            secs(130)
        );
    }

    #[test]
    fn a_hub_is_between_watchers_for_five_minutes_unless_it_stopped_on_a_signal() {
        let (listeners, started) = registry();
        let live = || true;
        assert!(
            !listeners.is_between_watchers_at("s", started, live),
            "never heard"
        );

        hear(&listeners, "s", |listener| {
            listener.heard = Some(started);
            listener.ended = Some("handed_back".into());
        });
        assert!(listeners.is_between_watchers_at("s", started + secs(300), live));
        assert!(!listeners.is_between_watchers_at("s", started + secs(301), live));
        assert!(!listeners.is_between_watchers_at("s", started + secs(1), || false));

        hear(&listeners, "s", |listener| {
            listener.ended = Some("signal".into());
        });
        assert!(!listeners.is_between_watchers_at("s", started + secs(1), live));
    }

    #[test]
    fn the_session_is_only_probed_when_nothing_else_rules_it_out() {
        let (listeners, started) = registry();
        let probe = || -> bool { panic!("probed a session that was never heard") };
        assert!(!listeners.is_between_watchers_at("s", started, probe));
    }

    #[tokio::test]
    async fn a_write_wakes_the_waiters_of_its_session_only() {
        let (listeners, _) = registry();
        let (mine, other) = (listeners.changed("mine"), listeners.changed("other"));
        let (mut woken_mine, mut woken_other) =
            (Box::pin(mine.notified()), Box::pin(other.notified()));
        woken_mine.as_mut().enable();
        woken_other.as_mut().enable();

        listeners.wake("mine");
        tokio::time::timeout(secs(5), woken_mine)
            .await
            .expect("woken");
        assert!(
            tokio::time::timeout(Duration::from_millis(50), woken_other.as_mut())
                .await
                .is_err()
        );

        listeners.wake_all();
        tokio::time::timeout(secs(5), woken_other)
            .await
            .expect("woken");
    }

    #[test]
    fn a_held_request_counts_as_listening_until_it_is_answered() {
        let (listeners, _) = registry();
        listeners.hear("s", "w");
        let holding = listeners.hold("s", "w");
        assert_eq!(listeners.with("s", |listener| listener.held), 1);

        holding.release();
        listeners.with("s", |listener| {
            assert_eq!(listener.held, 0);
            assert_eq!(listener.ended, None);
        });
        assert!(listeners.is_listening("s"));
    }

    #[test]
    fn an_answered_request_counts_as_hearing_its_watcher() {
        let (listeners, _) = registry();
        let long_ago = Instant::now()
            .checked_sub(secs(3600))
            .expect("the clock has run for an hour");
        hear(&listeners, "s", |listener| listener.heard = Some(long_ago));

        listeners.hold("s", "w").release();
        let heard = listeners.with("s", |listener| listener.heard);
        assert!(heard > Some(long_ago));
    }

    #[test]
    fn a_held_request_dropped_unanswered_marks_its_watcher_disconnected() {
        let (listeners, started) = registry();
        listeners.hear("s", "w");
        hear(&listeners, "s", |listener| listener.heard = Some(started));
        drop(listeners.hold("s", "w"));
        listeners.with("s", |listener| {
            assert_eq!(listener.held, 0);
            assert_eq!(listener.ended.as_deref(), Some("disconnected"));
            assert_eq!(listener.heard, Some(started), "last heard stays as it was");
        });
        assert!(!listeners.is_listening("s"));
    }

    #[test]
    fn a_dropped_request_keeps_the_end_already_known_and_spares_a_newer_watcher() {
        let (listeners, _) = registry();
        listeners.hear("s", "w");
        let holding = listeners.hold("s", "w");
        listeners.end("s", "w", "handed_back");
        drop(holding);
        assert_eq!(
            listeners.with("s", |listener| listener.ended.clone()),
            Some("handed_back".into())
        );

        let old = listeners.hold("s", "w");
        listeners.hear("s", "newer");
        drop(old);
        assert_eq!(listeners.with("s", |listener| listener.ended.clone()), None);
    }

    #[test]
    fn only_the_current_watcher_ends_the_listener() {
        let (listeners, _) = registry();
        listeners.hear("s", "w2");
        listeners.end("s", "w1", "error");
        assert!(listeners.is_listening("s"));
        listeners.end("s", "w2", "error");
        assert!(!listeners.is_listening("s"));
    }
}
