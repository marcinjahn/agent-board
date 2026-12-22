//! The directory each watcher keeps under the state directory while it runs.
//!
//! A watcher marks its directory before every request, at most a little over the server's wait
//! apart, and removes it when it ends. One left unmarked for long belongs to a watcher that was
//! killed before it could remove it.

use std::fs::{self, File, FileTimes};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use board_core::state_directory::{WATCHER_STALE_AFTER, WATCHERS};

#[derive(Debug, thiserror::Error)]
#[error("cannot create {}: {source}", path.display())]
pub(super) struct CreateError {
    path: PathBuf,
    #[source]
    source: io::Error,
}

/// The directory of one watcher.
#[derive(Debug, Clone)]
pub(super) struct WatcherDir {
    path: PathBuf,
}

impl WatcherDir {
    /// Creates the directory of `watcher`, and removes those of watchers that are long gone.
    pub(super) fn create(state_dir: &Path, watcher: &str) -> Result<Self, CreateError> {
        let watchers = state_dir.join(WATCHERS);
        let path = watchers.join(watcher);
        fs::create_dir_all(&path).map_err(|source| CreateError {
            path: path.clone(),
            source,
        })?;
        remove_stale(&watchers, SystemTime::now());
        Ok(Self { path })
    }

    /// Marks the watcher as running now.
    pub(super) fn touch(&self) {
        let _ = File::open(&self.path)
            .and_then(|dir| dir.set_times(FileTimes::new().set_modified(SystemTime::now())));
    }

    pub(super) fn remove(self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Removes every directory in `watchers` that was last marked more than [`WATCHER_STALE_AFTER`]
/// before `now`. What cannot be read or removed is left.
fn remove_stale(watchers: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(watchers) else {
        return;
    };
    for entry in entries.flatten() {
        let is_stale = entry.file_type().is_ok_and(|kind| kind.is_dir())
            && entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|modified| {
                    now.duration_since(modified)
                        .is_ok_and(|age| age > WATCHER_STALE_AFTER)
                });
        if is_stale {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;

    fn modified(path: &Path) -> SystemTime {
        fs::metadata(path).unwrap().modified().unwrap()
    }

    fn set_modified(path: &Path, time: SystemTime) {
        File::open(path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(time))
            .unwrap();
    }

    #[test]
    fn the_directory_is_created_with_its_parents_and_removed() {
        let state = TempDir::new().unwrap();
        let state_dir = state.path().join("not-yet");

        let dir = WatcherDir::create(&state_dir, "w1").unwrap();

        let path = state_dir.join("watchers/w1");
        assert!(path.is_dir());
        fs::write(path.join("left"), "x").unwrap();
        dir.remove();
        assert!(!path.exists());
    }

    #[test]
    fn a_directory_that_cannot_be_created_says_where_and_why() {
        let state = TempDir::new().unwrap();
        fs::write(state.path().join("watchers"), "a file").unwrap();

        let error = WatcherDir::create(state.path(), "w1").unwrap_err();

        let path = state.path().join("watchers/w1");
        assert!(
            error
                .to_string()
                .starts_with(&format!("cannot create {}: ", path.display())),
            "{error}"
        );
    }

    #[test]
    fn touching_marks_the_directory_as_running_now() {
        let state = TempDir::new().unwrap();
        let dir = WatcherDir::create(state.path(), "w1").unwrap();
        let path = state.path().join("watchers/w1");
        let long_ago = SystemTime::now() - Duration::from_secs(7200);
        set_modified(&path, long_ago);

        dir.touch();

        assert!(modified(&path) > long_ago + Duration::from_secs(3600));
    }

    #[test]
    fn only_directories_unmarked_for_over_an_hour_are_removed() {
        let state = TempDir::new().unwrap();
        let watchers = state.path().join("watchers");
        let now = SystemTime::now();
        for (name, age) in [("old", 3601), ("hour", 3600), ("fresh", 0)] {
            fs::create_dir_all(watchers.join(name)).unwrap();
            set_modified(&watchers.join(name), now - Duration::from_secs(age));
        }
        fs::write(watchers.join("file"), "").unwrap();
        set_modified(&watchers.join("file"), now - Duration::from_secs(7200));

        remove_stale(&watchers, now);

        let mut left: Vec<_> = fs::read_dir(&watchers)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["file", "fresh", "hour"]);
    }

    #[test]
    fn a_missing_watchers_directory_is_nothing_to_remove() {
        let state = TempDir::new().unwrap();

        remove_stale(&state.path().join("watchers"), SystemTime::now());
    }
}
