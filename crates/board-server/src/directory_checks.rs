//! Which directories are there, each looked at once in a while, for answers that are asked for
//! often.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long what a look at a directory found is gone by.
const KEPT_FOR: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy)]
struct Look {
    at: Instant,
    is_there: bool,
}

/// The last look at each directory asked for lately. Its lock is not held while a disk is read.
#[derive(Debug, Default)]
pub(crate) struct DirectoryChecks(Mutex<HashMap<String, Look>>);

impl DirectoryChecks {
    fn looks(&self) -> MutexGuard<'_, HashMap<String, Look>> {
        // Every change to the map leaves it whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Those of `directories` that are there, or were at a look not longer than [`KEPT_FOR`]
    /// before `now`. It reads the file system, so not under the board-write lock.
    pub fn there(&self, mut directories: HashSet<String>, now: Instant) -> HashSet<String> {
        let mut there = HashSet::new();
        {
            let mut looks = self.looks();
            looks.retain(|_, look| now.saturating_duration_since(look.at) < KEPT_FOR);
            directories.retain(|directory| match looks.get(directory) {
                Some(look) => {
                    if look.is_there {
                        there.insert(directory.clone());
                    }
                    false
                }
                None => true,
            });
        }
        let looked: Vec<(String, Look)> = directories
            .into_iter()
            .map(|directory| {
                let is_there = Path::new(&directory).is_dir();
                (directory, Look { at: now, is_there })
            })
            .collect();
        there.extend(
            looked
                .iter()
                .filter(|(_, look)| look.is_there)
                .map(|(directory, _)| directory.clone()),
        );
        self.looks().extend(looked);
        there
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_at_a_directory_is_gone_by_for_ten_seconds() {
        let parent = tempfile::tempdir().unwrap();
        let path = parent.path().join("app");
        std::fs::create_dir(&path).unwrap();
        let asked = HashSet::from([path.to_str().unwrap().to_owned()]);
        let checks = DirectoryChecks::default();
        let first = Instant::now();
        assert_eq!(checks.there(asked.clone(), first), asked);

        std::fs::remove_dir(&path).unwrap();

        let almost = first + KEPT_FOR.saturating_sub(Duration::from_millis(1));
        assert_eq!(checks.there(asked.clone(), almost), asked);
        assert_eq!(checks.there(asked, first + KEPT_FOR), HashSet::new());
    }
}
