//! What was last read of the initiatives that sessions name.
//!
//! The readings are kept in memory only, one for each directory however many sessions name it. A
//! directory is looked at again when someone asks and its last look is a while ago. The files may
//! be on a disk that is slow or does not answer, so they are read on blocking threads, of which
//! only a few are ever used, and nobody waits long for them: the last reading is shown meanwhile.

use std::collections::{BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use board_core::initiative::{self, Plan, Problem, Reading, Summary};
use jiff::Timestamp;
use tokio::sync::{Semaphore, watch};

use crate::error::Error;

/// How long a directory is not looked at again after a look began.
const LOOK_INTERVAL: Duration = Duration::from_secs(2);
/// How long a reply waits for looks.
const LOOK_WAIT: Duration = Duration::from_millis(500);
/// How long naming a directory waits for it to be checked and read. The command that names one
/// waits 10 seconds for its reply.
const NAMING_WAIT: Duration = Duration::from_secs(5);
/// How many directories are looked at at once. Parsing a file of the largest size read takes a
/// multiple of that in memory.
const LOOKS_AT_ONCE: usize = 4;
/// How many directories that are being named are checked at once, apart from the looks, so that
/// neither holds up the other.
const CHECKS_AT_ONCE: usize = 2;

/// How the files of an initiative are read. Both block.
pub(crate) trait Files: Send + Sync {
    /// As [`initiative::check`].
    fn check(&self, directory: &str) -> Result<String, Problem>;
    /// As [`Reading::look`].
    fn look(&self, reading: &mut Reading, now: Timestamp);
}

struct Disk;

impl Files for Disk {
    fn check(&self, directory: &str) -> Result<String, Problem> {
        initiative::check(directory)
    }

    fn look(&self, reading: &mut Reading, now: Timestamp) {
        reading.look(now);
    }
}

pub(crate) struct InitiativeReadings {
    kept: Arc<Mutex<Kept>>,
    files: Arc<dyn Files>,
    naming_wait: Duration,
    looks: Arc<Semaphore>,
    checks: Arc<Semaphore>,
}

#[derive(Default)]
struct Kept {
    entries: HashMap<String, Entry>,
    /// The number of the entry made last.
    last_entry: u64,
}

/// What is kept of one directory.
struct Entry {
    /// Tells this entry from another one of the same directory, for a look that ends after its
    /// entry was dropped.
    number: u64,
    /// `None` while a look has it.
    reading: Option<Reading>,
    /// What the last look that finished read.
    shown: Option<Shown>,
    look_began: Option<Instant>,
    /// Closed when the look that runs is over; `None` when none runs.
    running: Option<watch::Receiver<()>>,
}

#[derive(Clone)]
struct Shown {
    plan: Arc<Plan>,
    summary: Summary,
}

impl Shown {
    fn of(reading: &Reading) -> Self {
        Self {
            plan: Arc::new(reading.plan().clone()),
            summary: reading.summary().clone(),
        }
    }
}

/// A directory that was checked and read to be named.
pub(crate) struct Named {
    /// Its canonical path.
    pub directory: String,
    reading: Reading,
    look_began: Instant,
}

/// The looks that a reply waits for.
#[must_use]
pub(crate) struct Looks(Vec<watch::Receiver<()>>);

impl Looks {
    /// Waits until the looks are over, but not for long.
    pub async fn finished(self) {
        let all = async {
            for mut look in self.0 {
                // Nothing is ever sent: the channel closes when the look is over.
                let _ = look.changed().await;
            }
        };
        let _ = tokio::time::timeout(LOOK_WAIT, all).await;
    }
}

impl Default for InitiativeReadings {
    fn default() -> Self {
        Self::over(Arc::new(Disk), NAMING_WAIT)
    }
}

impl InitiativeReadings {
    /// Readings of `files`, in which naming a directory waits `naming_wait` for it to be read.
    pub(crate) fn over(files: Arc<dyn Files>, naming_wait: Duration) -> Self {
        Self {
            kept: Arc::default(),
            files,
            naming_wait,
            looks: Arc::new(Semaphore::new(LOOKS_AT_ONCE)),
            checks: Arc::new(Semaphore::new(CHECKS_AT_ONCE)),
        }
    }

    /// Drops the readings of all directories but `named`, which are all that sessions name now,
    /// and starts the looks that are due at `now`. The caller holds the board-write lock, so that
    /// no directory is named meanwhile, and waits for the looks after it has let go of it.
    pub fn refresh(&self, named: &BTreeSet<String>, now: Instant) -> Looks {
        let mut kept = lock(&self.kept);
        kept.entries
            .retain(|directory, _| named.contains(directory));
        Looks(
            named
                .iter()
                .filter_map(|directory| self.look_if_due(&mut kept, directory, now))
                .collect(),
        )
    }

    /// As [`refresh`](Self::refresh) for one directory that a session names, leaving the readings
    /// of the others alone.
    pub fn refresh_one(&self, directory: &str, now: Instant) -> Looks {
        let look = self.look_if_due(&mut lock(&self.kept), directory, now);
        Looks(look.into_iter().collect())
    }

    /// The plan of the directory as last read, or `None` if it has not been read.
    pub fn plan(&self, directory: &str) -> Option<Arc<Plan>> {
        let kept = lock(&self.kept);
        let shown = kept.entries.get(directory)?.shown.as_ref()?;
        Some(Arc::clone(&shown.plan))
    }

    /// The summary of [`plan`](Self::plan).
    pub fn summary(&self, directory: &str) -> Option<Summary> {
        let kept = lock(&self.kept);
        let shown = kept.entries.get(directory)?.shown.as_ref()?;
        Some(shown.summary.clone())
    }

    /// Checks and reads a directory that is being named. Nothing of it is kept until it is given
    /// to [`keep`](Self::keep).
    pub async fn read_named(&self, directory: String) -> Result<Named, Error> {
        let files = Arc::clone(&self.files);
        let checks = Arc::clone(&self.checks);
        let read = async {
            // The semaphore is never closed.
            let permit = checks.acquire_owned().await.ok();
            tokio::task::spawn_blocking(move || {
                // Held to the end of the work, which goes on when nobody waits for it any more.
                let _permit = permit;
                let directory = files.check(&directory)?;
                let mut reading = Reading::new(PathBuf::from(&directory));
                let look_began = Instant::now();
                files.look(&mut reading, Timestamp::now());
                Ok(Named {
                    directory,
                    reading,
                    look_began,
                })
            })
            .await
        };
        match tokio::time::timeout(self.naming_wait, read).await {
            Ok(read) => read?.map_err(|problem: Problem| Error::bad_request(problem.to_string())),
            Err(_) => Err(Error::rejected(
                StatusCode::SERVICE_UNAVAILABLE,
                "the initiative directory could not be read in time",
            )),
        }
    }

    /// Keeps the reading of a directory that a session has named. The caller holds the
    /// board-write lock.
    pub fn keep(&self, named: Named) {
        let mut kept = lock(&self.kept);
        let entry = Entry {
            number: kept.next_number(),
            shown: Some(Shown::of(&named.reading)),
            reading: Some(named.reading),
            look_began: Some(named.look_began),
            running: None,
        };
        kept.entries.insert(named.directory, entry);
    }

    /// Starts a look at the directory if one is due, and returns the look to wait for. One that
    /// began earlier is waited for only when there is no reading to show meanwhile.
    fn look_if_due(
        &self,
        kept: &mut Kept,
        directory: &str,
        now: Instant,
    ) -> Option<watch::Receiver<()>> {
        if !kept.entries.contains_key(directory) {
            let entry = Entry {
                number: kept.next_number(),
                reading: Some(Reading::new(PathBuf::from(directory))),
                shown: None,
                look_began: None,
                running: None,
            };
            kept.entries.insert(directory.to_owned(), entry);
        }
        let entry = kept.entries.get_mut(directory)?;
        if let Some(running) = &entry.running {
            return entry.shown.is_none().then(|| running.clone());
        }
        let due = entry
            .look_began
            .is_none_or(|began| now.saturating_duration_since(began) >= LOOK_INTERVAL);
        if !due {
            return None;
        }
        let reading = entry.reading.take()?;
        let (over, running) = watch::channel(());
        entry.look_began = Some(now);
        entry.running = Some(running.clone());
        let look = Look {
            kept: Arc::clone(&self.kept),
            directory: directory.to_owned(),
            number: entry.number,
            over,
        };
        let files = Arc::clone(&self.files);
        let looks = Arc::clone(&self.looks);
        tokio::spawn(async move {
            let permit = looks.acquire_owned().await.ok();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                look.run(&*files, reading);
            });
        });
        Some(running)
    }
}

impl Kept {
    fn next_number(&mut self) -> u64 {
        self.last_entry += 1;
        self.last_entry
    }
}

/// A look at the directory of an entry, from when it is started.
struct Look {
    kept: Arc<Mutex<Kept>>,
    directory: String,
    number: u64,
    /// Dropped with the look, which tells those who wait for it.
    over: watch::Sender<()>,
}

impl Look {
    fn run(self, files: &dyn Files, mut reading: Reading) {
        // It may have waited long for its turn.
        if !self.is_wanted() {
            return;
        }
        // A reading is whole after a panic too: at worst some of its files are read again.
        let looked = catch_unwind(AssertUnwindSafe(|| {
            files.look(&mut reading, Timestamp::now());
        }));
        let shown = looked.is_ok().then(|| Shown::of(&reading));
        if shown.is_none() {
            tracing::error!("a look at an initiative directory panicked");
        }
        let mut kept = lock(&self.kept);
        if let Some(entry) = self.entry(&mut kept) {
            entry.reading = Some(reading);
            entry.running = None;
            if shown.is_some() {
                entry.shown = shown;
            }
        }
        drop(kept);
        drop(self.over);
    }

    fn is_wanted(&self) -> bool {
        self.entry(&mut lock(&self.kept)).is_some()
    }

    /// The entry the look is for, unless it was dropped.
    fn entry<'a>(&self, kept: &'a mut Kept) -> Option<&'a mut Entry> {
        kept.entries
            .get_mut(&self.directory)
            .filter(|entry| entry.number == self.number)
    }
}

/// Nothing that can panic runs while the lock is held with an entry half changed.
fn lock(kept: &Mutex<Kept>) -> MutexGuard<'_, Kept> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use serde_json::{Value, json};

    use super::*;

    /// The files on the disk, with what a look does before it reads them.
    struct Watched {
        looks: AtomicUsize,
        before: Box<dyn Fn(usize) + Send + Sync>,
    }

    impl Files for Watched {
        fn check(&self, directory: &str) -> Result<String, Problem> {
            Disk.check(directory)
        }

        fn look(&self, reading: &mut Reading, now: Timestamp) {
            (self.before)(self.looks.fetch_add(1, Ordering::SeqCst));
            Disk.look(reading, now);
        }
    }

    /// Readings whose look number `n`, from 0, calls `before(n)` first.
    fn watched(
        before: impl Fn(usize) + Send + Sync + 'static,
    ) -> (InitiativeReadings, Arc<Watched>) {
        let files = Arc::new(Watched {
            looks: AtomicUsize::new(0),
            before: Box::new(before),
        });
        (
            InitiativeReadings::over(Arc::clone(&files) as Arc<dyn Files>, NAMING_WAIT),
            files,
        )
    }

    /// An initiative directory with one phase, and its canonical path.
    fn initiative(title: &str) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        write(&dir, title);
        let path = fs::canonicalize(dir.path()).unwrap();
        (dir, path.to_str().unwrap().to_owned())
    }

    fn write(dir: &tempfile::TempDir, title: &str) {
        let phases = json!({"phases": [{"id": 1, "title": title, "dir": "one"}]});
        fs::write(dir.path().join("PHASES.json"), phases.to_string()).unwrap();
    }

    fn title(readings: &InitiativeReadings, directory: &str) -> Value {
        let plan = readings.plan(directory).expect("a reading");
        serde_json::to_value(&*plan).unwrap()["phases"][0]["title"].clone()
    }

    fn named(directories: &[&str]) -> BTreeSet<String> {
        directories.iter().map(|&path| path.to_owned()).collect()
    }

    #[tokio::test]
    async fn a_changed_file_shows_once_the_last_look_is_two_seconds_ago() {
        let (dir, path) = initiative("Before");
        let (readings, files) = watched(|_| {});
        let named = named(&[&path]);
        let start = Instant::now();
        readings.refresh(&named, start).finished().await;
        assert_eq!(title(&readings, &path), "Before");

        write(&dir, "Afterwards");
        let within = start + Duration::from_millis(1999);
        readings.refresh(&named, within).finished().await;
        readings.refresh_one(&path, within).finished().await;
        assert_eq!(title(&readings, &path), "Before");
        assert_eq!(files.looks.load(Ordering::SeqCst), 1);

        let after = start + Duration::from_secs(2);
        readings.refresh(&named, after).finished().await;
        assert_eq!(title(&readings, &path), "Afterwards");
        assert_eq!(files.looks.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_directory_just_named_has_its_reading_and_is_not_looked_at_again() {
        let (_dir, path) = initiative("Named");
        let (readings, files) = watched(|_| {});
        let read = readings.read_named(path.clone()).await.unwrap();
        assert!(readings.summary(&path).is_none());

        readings.keep(read);
        assert_eq!(title(&readings, &path), "Named");
        readings
            .refresh(&named(&[&path]), Instant::now())
            .finished()
            .await;
        assert_eq!(files.looks.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn while_a_look_hangs_the_last_reading_is_shown_without_waiting_again() {
        let (_dir, path) = initiative("Last");
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let (readings, files) = watched(move |look| {
            if look == 1 {
                let _ = held.lock().unwrap().recv();
            }
        });
        let named = named(&[&path]);
        let start = Instant::now();
        readings.refresh(&named, start).finished().await;

        let later = start + Duration::from_secs(2);
        let begun = Instant::now();
        readings.refresh(&named, later).finished().await;
        assert!(begun.elapsed() < Duration::from_secs(1));
        assert_eq!(title(&readings, &path), "Last");

        let much_later = start + Duration::from_secs(60);
        assert!(readings.refresh(&named, much_later).0.is_empty());
        assert_eq!(files.looks.load(Ordering::SeqCst), 2);
        drop(release);
    }

    #[tokio::test]
    async fn a_look_that_panics_keeps_the_last_reading_and_the_next_one_reads_again() {
        let (dir, path) = initiative("Before");
        let (readings, _) = watched(|look| assert_ne!(look, 1, "a look that fails"));
        let named = named(&[&path]);
        let start = Instant::now();
        readings.refresh(&named, start).finished().await;
        write(&dir, "Afterwards");

        let second = start + Duration::from_secs(2);
        readings.refresh(&named, second).finished().await;
        assert_eq!(title(&readings, &path), "Before");

        let third = start + Duration::from_secs(4);
        readings.refresh(&named, third).finished().await;
        assert_eq!(title(&readings, &path), "Afterwards");
    }

    #[tokio::test]
    async fn a_look_that_ends_after_its_directory_was_dropped_is_thrown_away() {
        let (_dir, path) = initiative("Dropped");
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let (readings, _) = watched(move |_| {
            let _ = held.lock().unwrap().recv();
        });
        let looks = readings.refresh(&named(&[&path]), Instant::now());

        let none = readings.refresh(&BTreeSet::new(), Instant::now());
        assert!(none.0.is_empty());
        drop(release);
        looks.finished().await;

        assert!(readings.plan(&path).is_none());
        assert!(lock(&readings.kept).entries.is_empty());
    }

    #[tokio::test]
    async fn only_a_few_looks_run_at_once() {
        let initiatives: Vec<_> = (0..LOOKS_AT_ONCE + 3).map(|_| initiative("One")).collect();
        let paths: Vec<_> = initiatives.iter().map(|(_, path)| path.as_str()).collect();
        let (release, held) = mpsc::channel::<()>();
        // Each look that is let through hands the turn to the next one.
        let held = Arc::new(Mutex::new(held));
        let running = Arc::new(AtomicUsize::new(0));
        let (readings, files) = {
            let running = Arc::clone(&running);
            watched(move |_| {
                running.fetch_add(1, Ordering::SeqCst);
                let _ = held.lock().unwrap().recv();
                running.fetch_sub(1, Ordering::SeqCst);
            })
        };

        readings
            .refresh(&named(&paths), Instant::now())
            .finished()
            .await;
        assert_eq!(files.looks.load(Ordering::SeqCst), LOOKS_AT_ONCE);
        assert_eq!(running.load(Ordering::SeqCst), LOOKS_AT_ONCE);

        drop(release);
        readings
            .refresh(&named(&paths), Instant::now())
            .finished()
            .await;
        assert_eq!(files.looks.load(Ordering::SeqCst), paths.len());
        assert!(paths.iter().all(|path| readings.plan(path).is_some()));
    }
}
