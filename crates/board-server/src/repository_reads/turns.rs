//! Whose turn it is to read: one read at a time for a repository, and a few repositories at once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};

use super::ReadFailure;

#[derive(Debug)]
pub(super) struct Turns {
    /// The lock of each repository that is read or waited for, by its common directory.
    repositories: Mutex<HashMap<PathBuf, Weak<AsyncMutex<()>>>>,
    places: Arc<Semaphore>,
    wait: Duration,
}

/// The turn of a repository, given back when dropped.
#[derive(Debug)]
pub(super) struct Turn {
    _place: OwnedSemaphorePermit,
    _repository: OwnedMutexGuard<()>,
}

impl Turns {
    pub fn new(at_once: usize, wait: Duration) -> Self {
        Self {
            repositories: Mutex::default(),
            places: Arc::new(Semaphore::new(at_once)),
            wait,
        }
    }

    pub async fn take(&self, common: &Path) -> Result<Turn, ReadFailure> {
        let lock = self.lock_of(common);
        tokio::time::timeout(self.wait, async {
            // In this order, reads that wait for one repository take no place from the others.
            let repository = lock.lock_owned().await;
            let place = Arc::clone(&self.places).acquire_owned().await;
            Ok(Turn {
                _place: place.map_err(|_| ReadFailure::Busy)?,
                _repository: repository,
            })
        })
        .await
        .unwrap_or(Err(ReadFailure::Busy))
    }

    fn lock_of(&self, common: &Path) -> Arc<AsyncMutex<()>> {
        let mut repositories = self
            .repositories
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        repositories.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = repositories.get(common).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(AsyncMutex::new(()));
        repositories.insert(common.to_owned(), Arc::downgrade(&lock));
        lock
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::Instant;

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    fn turns() -> Arc<Turns> {
        Arc::new(Turns::new(4, WAIT))
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_read_of_a_repository_is_busy_after_the_wait() {
        let turns = turns();
        let held = turns.take(Path::new("/one")).await.expect("the first turn");
        let start = Instant::now();

        let second = turns.take(Path::new("/one")).await;

        assert_eq!(second.err(), Some(ReadFailure::Busy));
        assert_eq!(start.elapsed(), WAIT);
        drop(held);
        turns.take(Path::new("/one")).await.expect("given back");
    }

    #[tokio::test(start_paused = true)]
    async fn a_waiting_read_gets_its_turn_when_the_one_before_it_ends() {
        let turns = turns();
        let held = turns.take(Path::new("/one")).await.expect("the first turn");
        let waiting = tokio::spawn({
            let turns = Arc::clone(&turns);
            async move { turns.take(Path::new("/one")).await.map(drop) }
        });
        tokio::time::sleep(WAIT / 2).await;
        assert!(!waiting.is_finished());

        drop(held);

        assert_eq!(waiting.await.expect("no panic"), Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn four_repositories_are_read_at_once_and_a_fifth_waits() {
        let turns = turns();
        let mut held = Vec::new();
        for name in ["/one", "/two", "/three", "/four"] {
            held.push(turns.take(Path::new(name)).await.expect("a place"));
        }

        let fifth = turns.take(Path::new("/five")).await;
        assert_eq!(fifth.err(), Some(ReadFailure::Busy));

        held.pop();
        turns.take(Path::new("/five")).await.expect("a free place");
    }

    #[tokio::test(start_paused = true)]
    async fn a_dropped_wait_gives_its_turn_back() {
        let turns = turns();
        let held = turns.take(Path::new("/one")).await.expect("the first turn");
        let waiting = tokio::spawn({
            let turns = Arc::clone(&turns);
            async move { turns.take(Path::new("/one")).await.map(drop) }
        });
        tokio::time::sleep(WAIT / 2).await;
        waiting.abort();
        assert!(waiting.await.expect_err("aborted").is_cancelled());

        drop(held);

        let start = Instant::now();
        turns.take(Path::new("/one")).await.expect("a free turn");
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
}
