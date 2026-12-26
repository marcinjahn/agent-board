//! Which page connections still bring their input to a session host after their page went.
//!
//! A page that comes back does so on a new connection, and what it types there must come after
//! what is left of the old one. So a connection writes nothing while an older one to the same
//! session host is finishing. An older one never waits for a newer one, so no two can block each
//! other. The connections belong to the session host, by its name, as the session id behind it may
//! change.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use board_session_host::socket_dir::SessionName;
use tokio::sync::Notify;
use tokio::time::Instant;

/// The finishing connections to all session hosts.
#[derive(Debug, Default)]
pub(crate) struct FinishingConnections {
    hosts: Mutex<HashMap<SessionName, Weak<Finishing>>>,
}

impl FinishingConnections {
    /// The place of the page connection `number` among those to session host `name`. It waits at
    /// most `limit` for the older ones.
    pub fn connection(
        &self,
        name: &SessionName,
        number: u64,
        limit: Duration,
    ) -> ConnectionInOrder {
        ConnectionInOrder {
            finishing: self.finishing(name),
            number,
            limit,
            waits: Mutex::new(BTreeMap::new()),
        }
    }

    fn finishing(&self, name: &SessionName) -> Arc<Finishing> {
        let mut hosts = locked(&self.hosts);
        hosts.retain(|_, finishing| finishing.strong_count() > 0);
        if let Some(finishing) = hosts.get(name).and_then(Weak::upgrade) {
            return finishing;
        }
        let finishing = Arc::new(Finishing::default());
        hosts.insert(name.clone(), Arc::downgrade(&finishing));
        finishing
    }
}

/// The finishing connections to one session host.
#[derive(Debug, Default)]
struct Finishing {
    numbers: Mutex<BTreeSet<u64>>,
    /// Told whenever a connection has finished.
    finished: Notify,
}

/// One page connection in the order of those to its session host.
#[derive(Debug)]
pub(crate) struct ConnectionInOrder {
    finishing: Arc<Finishing>,
    /// A newer connection has a higher number.
    number: u64,
    limit: Duration,
    /// Until when each older connection that is finishing is waited for.
    waits: Mutex<BTreeMap<u64, Instant>>,
}

impl ConnectionInOrder {
    /// Makes the newer connections wait until the returned guard is dropped.
    pub fn finish(&self) -> FinishingGuard {
        locked(&self.finishing.numbers).insert(self.number);
        FinishingGuard {
            finishing: Arc::clone(&self.finishing),
            number: self.number,
        }
    }

    /// Waits until no older connection is finishing, or the limit has passed since the wait began.
    /// A connection that was waited for that long is not waited for again. A wait that is given up
    /// and begun anew goes on with the time it had left.
    pub async fn older_finished(&self) {
        loop {
            // Listening from before the look, so that one that finishes right after it counts.
            let finished = self.finishing.finished.notified();
            tokio::pin!(finished);
            finished.as_mut().enable();
            let Some(until) = self.waits_until() else {
                return;
            };
            tokio::select! {
                () = finished => {}
                () = tokio::time::sleep_until(until) => {}
            }
        }
    }

    fn waits_until(&self) -> Option<Instant> {
        let finishing = locked(&self.finishing.numbers);
        let mut waits = locked(&self.waits);
        let now = Instant::now();
        waits.retain(|number, _| finishing.contains(number));
        // One wait for all of them: one that joins a running wait does not prolong it.
        let running = waits.values().copied().find(|until| *until > now);
        let until = running.unwrap_or(now + self.limit);
        for number in finishing.range(..self.number) {
            waits.entry(*number).or_insert(until);
        }
        waits.values().any(|until| *until > now).then_some(until)
    }
}

/// Keeps a connection finishing until it is dropped.
#[derive(Debug)]
#[must_use = "dropping it lets the newer connections go on"]
pub(crate) struct FinishingGuard {
    finishing: Arc<Finishing>,
    number: u64,
}

impl Drop for FinishingGuard {
    fn drop(&mut self) {
        locked(&self.finishing.numbers).remove(&self.number);
        self.finishing.finished.notify_waiters();
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // What a panicking holder leaves half-done is made good by the next look.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use tokio::time::timeout;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(10);
    const MOMENT: Duration = Duration::from_millis(10);

    fn connection(all: &FinishingConnections, host: &str, number: u64) -> ConnectionInOrder {
        all.connection(&host.parse().unwrap(), number, LIMIT)
    }

    async fn goes_ahead(connection: &ConnectionInOrder) -> bool {
        timeout(MOMENT, connection.older_finished()).await.is_ok()
    }

    #[tokio::test(start_paused = true)]
    async fn only_newer_connections_to_the_same_session_host_wait() {
        let all = FinishingConnections::default();
        let [oldest, finishing, newest] = [1, 2, 3].map(|number| connection(&all, "api", number));
        let elsewhere = connection(&all, "web", 4);
        let guard = finishing.finish();

        assert!(goes_ahead(&oldest).await);
        assert!(goes_ahead(&finishing).await);
        assert!(goes_ahead(&elsewhere).await);
        assert!(!goes_ahead(&newest).await);

        drop(guard);
        assert!(goes_ahead(&newest).await);
    }

    #[tokio::test(start_paused = true)]
    async fn one_limit_covers_all_older_connections_and_is_not_begun_again() {
        let all = FinishingConnections::default();
        let [first, second, third, newest] =
            [1, 2, 3, 4].map(|number| connection(&all, "api", number));
        let _first = first.finish();
        let began = Instant::now();
        assert!(timeout(LIMIT / 2, newest.older_finished()).await.is_err());
        let _second = second.finish();

        newest.older_finished().await;

        let waited = began.elapsed();
        assert!(waited >= LIMIT && waited < LIMIT + MOMENT, "{waited:?}");
        assert!(goes_ahead(&newest).await);

        // One that begins to finish only now is waited for all the same.
        let third = third.finish();
        assert!(!goes_ahead(&newest).await);
        drop(third);
        assert!(goes_ahead(&newest).await);
    }

    #[tokio::test]
    async fn a_session_host_without_page_connections_is_forgotten() {
        let all = FinishingConnections::default();
        drop(connection(&all, "api", 1));

        let _web = connection(&all, "web", 2);

        assert_eq!(locked(&all.hosts).len(), 1);
    }
}
