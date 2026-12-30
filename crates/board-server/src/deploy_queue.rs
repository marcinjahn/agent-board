//! The deploy queue of the running server, and the one file in the private directory it is kept in.

use std::path::Path;

use board_core::board::Board;
use board_core::deploy;
use board_core::deploy_queue::{DeployQueue, FileError};
use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};
use board_core::store::Store;
use jiff::Timestamp;

const FILE_NAME: &str = "deploy-queue.json";

#[derive(Debug, thiserror::Error)]
pub(crate) enum DeployQueueError {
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

/// The deploy queue as it is in its file. What cannot be kept is not taken either, so that a restart
/// never undoes what someone was told.
#[derive(Debug)]
pub(crate) struct KeptQueue {
    file: DeployQueueFile,
    queue: DeployQueue,
}

impl KeptQueue {
    /// Opens the queue in `directory`. The first time it is made from the deployments on the boards
    /// of `store`, and each time the entries that finished long ago are dropped. Blocks on the disk.
    pub fn open(directory: Option<&Path>, store: &Store, now: Timestamp) -> Self {
        let (file, existing) = DeployQueueFile::open(directory);
        let mut kept = Self {
            file,
            queue: DeployQueue::default(),
        };
        if kept.check().is_err() {
            return kept;
        }
        let is_new = existing.is_none();
        let mut queue = existing.unwrap_or_else(|| carried_over(store, now));
        let is_changed = queue.drop_old(now).changed || (is_new && queue != DeployQueue::default());
        if is_changed && let Err(error) = kept.file.save(&queue) {
            tracing::warn!("cannot write the deploy queue: {error}");
        }
        kept.queue = queue;
        kept
    }

    pub const fn get(&self) -> &DeployQueue {
        &self.queue
    }

    /// Whether a queue can be kept, or the [`DeployQueueError`] that says why not.
    pub fn check(&self) -> Result<(), DeployQueueError> {
        self.file.check()
    }

    /// Puts `queue` in the place of the one there is, unless it cannot be written.
    pub fn put(&mut self, queue: DeployQueue) -> Result<(), DeployQueueError> {
        self.file.save(&queue)?;
        self.queue = queue;
        Ok(())
    }
}

/// The queue made from the boards, on which the deployments were kept before there was one.
fn carried_over(store: &Store, now: Timestamp) -> DeployQueue {
    let boards = store.boards().unwrap_or_else(|error| {
        tracing::warn!("cannot read the boards for their deployments: {error}");
        Vec::new()
    });
    let hub = deploy::hub_of(&boards, |sid, board| is_reachable(store, sid, board));
    DeployQueue::carried_over(&boards, hub, now)
}

/// Whether the session runs and messages can be typed into it. One whose lifeline cannot be probed
/// is taken for one that does not run.
pub(crate) fn is_reachable(store: &Store, sid: &str, board: &Board) -> bool {
    board.link().is_some_and(|link| link.takes_deliveries)
        && store.is_live(sid).unwrap_or_else(|error| {
            tracing::warn!("cannot tell whether session {sid} runs: {error}");
            false
        })
}

/// The file of the deploy queue.
#[derive(Debug)]
struct DeployQueueFile {
    kept: Kept,
}

impl DeployQueueFile {
    /// The file in `directory`, and the queue it holds, or `None` when there is no file yet. A file
    /// that cannot be used is logged and gives `None` as well, which [`check`](Self::check) tells
    /// apart. Blocks on the disk.
    fn open(directory: Option<&Path>) -> (Self, Option<DeployQueue>) {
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

    fn check(&self) -> Result<(), DeployQueueError> {
        self.directory().map(drop)
    }

    /// Puts `queue` in the place of the one in the file, which is as it was when that fails. Blocks
    /// on the disk, and takes one caller at a time.
    fn save(&self, queue: &DeployQueue) -> Result<(), DeployQueueError> {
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
    use serde_json::json;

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

    /// A store with a deployment that waits on the board of a session, which runs no more.
    fn store_with_a_row(state: &Path) -> Store {
        let store = Store::new(state);
        let board = Board::from_value(json!({
            "version": board_core::store::BOARD_VERSION,
            "seq": 3,
            "session": {"archived": false, "views": ["deployments"]},
            "items": {"deploy-example-org-shop-42": {
                "kind": "deploy",
                "repo": "shop",
                "number": 42,
                "title": "Add a cart",
                "url": "https://github.com/example-org/shop/pull/42",
                "status": "open",
                "deployState": "queued",
                "order": 1,
                "createdAt": "2025-12-15T07:00:00Z",
                "updatedAt": "2025-12-15T07:00:00Z",
                "seq": 3,
            }},
        }))
        .unwrap();
        store.save("hub", &board).unwrap();
        store
    }

    fn ids(kept: &KeptQueue) -> Vec<&str> {
        let entries = kept.get().entries().iter();
        entries.map(|entry| entry.id.as_str()).collect()
    }

    #[test]
    fn the_deployments_on_the_boards_are_carried_over_once() {
        let root = tempfile::tempdir().unwrap();
        let private = root.path().join("private");
        let store = store_with_a_row(&root.path().join("state"));
        let now: Timestamp = "2025-12-15T08:00:00Z".parse().unwrap();

        let mut kept = KeptQueue::open(Some(&private), &store, now);
        assert_eq!(ids(&kept), ["deploy-example-org-shop-42"]);
        kept.put(DeployQueue::default()).unwrap();

        let reopened = KeptQueue::open(Some(&private), &store, now);
        assert!(ids(&reopened).is_empty(), "the board still has the row");
    }

    #[test]
    fn an_unusable_file_is_neither_carried_over_to_nor_written() {
        let root = tempfile::tempdir().unwrap();
        let store = store_with_a_row(&root.path().join("state"));
        let directory = PrivateDirectory::new(root.path().join("private"));
        directory.write(FILE_NAME, b"{").unwrap();

        let mut kept = KeptQueue::open(Some(directory.path()), &store, Timestamp::UNIX_EPOCH);

        assert_eq!(ids(&kept), [""; 0]);
        assert!(matches!(kept.check(), Err(DeployQueueError::Unusable)));
        assert!(kept.put(DeployQueue::default()).is_err());
        assert_eq!(directory.read(FILE_NAME).unwrap().unwrap(), b"{");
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
