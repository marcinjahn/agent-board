//! What was read from GitHub of the deploy queue, and the one file in the private directory it is
//! kept in.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use board_core::deploy_follow::{DeployReadings, FileError};
use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};

const FILE_NAME: &str = "deploy-readings.json";

#[derive(Debug, thiserror::Error)]
pub(super) enum SaveError {
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    #[error("cannot write the readings: {0}")]
    Serialize(#[from] serde_json::Error),
}

#[derive(Debug, thiserror::Error)]
enum ReadError {
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    #[error("{FILE_NAME} is left as it is: {0}")]
    File(#[from] FileError),
}

/// The readings that are served, and where they last over a restart.
#[derive(Debug, Default)]
pub(super) struct KeptReadings {
    /// `None` when they are held in memory alone: without a private directory, and beside a file
    /// that cannot be read or that a newer version wrote, which is never overwritten.
    directory: Option<PrivateDirectory>,
    readings: Mutex<Arc<DeployReadings>>,
}

impl KeptReadings {
    /// Opens the readings in `directory`. Those that cannot be used are logged, and it begins
    /// without any. Blocks on the disk.
    pub fn open(directory: Option<&Path>) -> Self {
        let Some(directory) = directory.map(PrivateDirectory::new) else {
            return Self::default();
        };
        match read(&directory) {
            Ok(readings) => Self {
                directory: Some(directory),
                readings: Mutex::new(Arc::new(readings)),
            },
            Err(error) => {
                tracing::warn!("the readings of the deployments cannot be used: {error}");
                Self::default()
            }
        }
    }

    pub fn get(&self) -> Arc<DeployReadings> {
        Arc::clone(&self.lock())
    }

    /// Serves `readings` from now on.
    pub fn put(&self, readings: Arc<DeployReadings>) {
        *self.lock() = readings;
    }

    /// Puts `readings` in the place of those in the file, which is as it was when that fails. Blocks
    /// on the disk, and takes one caller at a time.
    pub fn save(&self, readings: &DeployReadings) -> Result<(), SaveError> {
        match &self.directory {
            Some(directory) => Ok(directory.write(FILE_NAME, &readings.encode()?)?),
            None => Ok(()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Arc<DeployReadings>> {
        self.readings.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn read(directory: &PrivateDirectory) -> Result<DeployReadings, ReadError> {
    Ok(match directory.read(FILE_NAME)? {
        Some(content) => DeployReadings::decode(&content)?,
        None => DeployReadings::default(),
    })
}

#[cfg(test)]
mod tests {
    use board_core::deploy_follow::{Count, Failure, Outcome, Read, Repository, Request};
    use jiff::Timestamp;

    use super::*;

    fn paused() -> DeployReadings {
        let mut readings = DeployReadings::default();
        let request = Request {
            repository: Repository {
                owner: "example-org".to_owned(),
                name: "shop".to_owned(),
            },
            read: Read::Pull { number: 42 },
        };
        let count = Count {
            remaining: 100,
            reset: Timestamp::UNIX_EPOCH,
        };
        let failed = Outcome::Failed(Failure::Slowed { until: None });
        readings.record(&request, failed, Some(count), Timestamp::UNIX_EPOCH);
        readings
    }

    #[test]
    fn saved_readings_are_there_after_a_restart() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("private");
        let kept = KeptReadings::open(Some(&directory));
        assert_eq!(*kept.get(), DeployReadings::default());
        assert!(!directory.exists(), "nothing was saved yet");

        kept.save(&paused()).unwrap();
        let reopened = KeptReadings::open(Some(&directory));
        assert!(reopened.get().says_the_same_as(&paused()));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let directory = PrivateDirectory::new(root.path().join("private"));
        for content in ["{", r#"{"version": 2}"#] {
            directory.write(FILE_NAME, content.as_bytes()).unwrap();
            let kept = KeptReadings::open(Some(directory.path()));
            assert_eq!(*kept.get(), DeployReadings::default());
            kept.save(&paused()).unwrap();
            let left = directory.read(FILE_NAME).unwrap().unwrap();
            assert_eq!(left, content.as_bytes());
        }
    }
}
