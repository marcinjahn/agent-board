//! Where the deploy queue is kept: one file in the private directory.

use std::path::Path;

use board_core::deploy_queue::{DeployQueue, FileError};
use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};

const FILE_NAME: &str = "deploy-queue.json";

#[derive(Debug, thiserror::Error)]
pub enum DeployQueueError {
    #[error(
        "this board has no private directory, which it needs for the deploy queue; set \
         AGENT_BOARD_PRIVATE_DIR and restart the board server"
    )]
    NoPrivateDirectory,
    #[error(
        "{FILE_NAME} in the private directory cannot be used, so nothing can be deployed from the \
         board; the board leaves it as it is and its log says why; mend it or move it away, then \
         restart the board server"
    )]
    Unusable,
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    #[error("cannot write the deploy queue: {0}")]
    Serialize(#[from] serde_json::Error),
}

#[derive(Debug, thiserror::Error)]
enum ReadError {
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    #[error("{FILE_NAME} is left as it is: {0}")]
    File(#[from] FileError),
}

#[derive(Debug)]
enum Kept {
    Nowhere,
    In(PrivateDirectory),
    /// In a file that cannot be read, or that a newer version wrote, and that is never overwritten.
    Unusable,
}

/// The file of the deploy queue.
#[derive(Debug)]
pub struct DeployQueueFile {
    kept: Kept,
}

impl DeployQueueFile {
    /// The file in `directory`, and the queue it holds, or `None` when there is no file yet. A file
    /// that cannot be used is logged and gives `None` as well, which [`check`](Self::check) tells
    /// apart. Blocks on the disk.
    #[must_use]
    pub fn open(directory: Option<&Path>) -> (Self, Option<DeployQueue>) {
        let (kept, queue) = match directory.map(PrivateDirectory::new) {
            None => (Kept::Nowhere, None),
            Some(directory) => match read(&directory) {
                Ok(queue) => (Kept::In(directory), queue),
                Err(error) => {
                    tracing::warn!("the deploy queue cannot be used: {error}");
                    (Kept::Unusable, None)
                }
            },
        };
        (Self { kept }, queue)
    }

    /// Whether a queue can be kept.
    ///
    /// # Errors
    ///
    /// Returns the [`DeployQueueError`] that says why not.
    pub fn check(&self) -> Result<(), DeployQueueError> {
        self.directory().map(drop)
    }

    /// Puts `queue` in the place of the one in the file. Blocks on the disk, and takes one caller
    /// at a time.
    ///
    /// # Errors
    ///
    /// Returns [`DeployQueueError`] when no queue can be kept, or it cannot be written; the file is
    /// as it was then.
    pub fn save(&self, queue: &DeployQueue) -> Result<(), DeployQueueError> {
        let directory = self.directory()?;
        Ok(directory.write(FILE_NAME, &queue.encode()?)?)
    }

    const fn directory(&self) -> Result<&PrivateDirectory, DeployQueueError> {
        match &self.kept {
            Kept::Nowhere => Err(DeployQueueError::NoPrivateDirectory),
            Kept::In(directory) => Ok(directory),
            Kept::Unusable => Err(DeployQueueError::Unusable),
        }
    }
}

fn read(directory: &PrivateDirectory) -> Result<Option<DeployQueue>, ReadError> {
    let Some(content) = directory.read(FILE_NAME)? else {
        return Ok(None);
    };
    Ok(Some(DeployQueue::decode(&content)?))
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;

    #[test]
    fn a_saved_queue_is_there_after_a_restart() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("private");
        let (file, queue) = DeployQueueFile::open(Some(&directory));
        assert_eq!(queue, None);
        assert!(!directory.exists(), "nothing was saved yet");

        let mut queue = DeployQueue::default();
        assert!(queue.accept_started("hub", Timestamp::UNIX_EPOCH).changed);
        file.save(&queue).unwrap();
        let (file, reopened) = DeployQueueFile::open(Some(&directory));
        assert_eq!(reopened, Some(queue));
        file.check().unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let directory = PrivateDirectory::new(root.path().join("private"));
        for content in ["{", r#"{"version": 2}"#] {
            directory.write(FILE_NAME, content.as_bytes()).unwrap();
            let (file, queue) = DeployQueueFile::open(Some(directory.path()));
            assert_eq!(queue, None);
            assert!(matches!(file.check(), Err(DeployQueueError::Unusable)));
            assert!(matches!(
                file.save(&DeployQueue::default()),
                Err(DeployQueueError::Unusable)
            ));
            assert_eq!(
                directory.read(FILE_NAME).unwrap().unwrap(),
                content.as_bytes()
            );
        }
    }

    #[test]
    fn a_board_without_a_private_directory_keeps_no_queue() {
        let (file, queue) = DeployQueueFile::open(None);
        assert_eq!(queue, None);
        assert!(matches!(
            file.save(&DeployQueue::default()),
            Err(DeployQueueError::NoPrivateDirectory)
        ));
    }
}
