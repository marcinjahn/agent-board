//! The lock that every board server holds on its state directory.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use rustix::fs::{FlockOperation, flock};
use rustix::io::Errno;

const LOCK_FILE: &str = "server.lock";

#[derive(Debug, thiserror::Error)]
pub enum StateLockError {
    #[error("cannot {action} {}: {source}", path.display())]
    StateDir {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    #[error("another board server uses the state directory {}", state_dir.display())]
    InUse { state_dir: PathBuf },
}

/// Takes the lock and returns the file that holds it until the file is closed, or the process
/// ends, however it ends.
///
/// This is a BSD `flock` on a file in the state directory, so a second server on the same state
/// is refused whatever port and address it was told to use.
///
/// # Errors
///
/// Returns [`StateLockError`] when the state directory or the lock file cannot be prepared, or
/// when another process holds the lock.
pub fn acquire(state_dir: &Path) -> Result<File, StateLockError> {
    let state_dir_error = |action, path: &Path| {
        let path = path.to_owned();
        move |source| StateLockError::StateDir {
            action,
            path,
            source,
        }
    };
    fs::create_dir_all(state_dir).map_err(state_dir_error("create", state_dir))?;
    let lock_file = state_dir.join(LOCK_FILE);
    let holder = OpenOptions::new()
        .append(true)
        .create(true)
        .open(&lock_file)
        .map_err(state_dir_error("open", &lock_file))?;
    match flock(&holder, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(holder),
        Err(Errno::WOULDBLOCK) => Err(StateLockError::InUse {
            state_dir: state_dir.to_owned(),
        }),
        Err(error) => Err(state_dir_error("lock", &lock_file)(error.into())),
    }
}

/// Tells whether another process holds the lock right now, without leaving a lock file behind.
///
/// # Errors
///
/// Returns the I/O error when an existing lock file cannot be opened or tested.
pub fn is_held(state_dir: &Path) -> io::Result<bool> {
    let probe = match File::open(state_dir.join(LOCK_FILE)) {
        Ok(probe) => probe,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    // Closing the probe releases the lock it just took.
    match flock(&probe, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(false),
        Err(Errno::WOULDBLOCK) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_directory_is_not_held() {
        let dir = tempfile::tempdir().expect("temporary directory");
        assert!(!is_held(&dir.path().join("absent")).expect("probe"));
    }

    #[test]
    fn unlocked_file_is_not_held() {
        let dir = tempfile::tempdir().expect("temporary directory");
        fs::write(dir.path().join(LOCK_FILE), "").expect("lock file");
        assert!(!is_held(dir.path()).expect("probe"));
    }

    #[test]
    fn lock_is_held_until_its_file_is_dropped() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let holder = acquire(dir.path()).expect("first lock");
        assert!(is_held(dir.path()).expect("probe"));
        drop(holder);
        assert!(!is_held(dir.path()).expect("probe"));
    }

    #[test]
    fn second_acquire_is_refused_while_the_first_is_held() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let _holder = acquire(dir.path()).expect("first lock");
        let error = acquire(dir.path()).expect_err("second lock");
        assert!(matches!(error, StateLockError::InUse { .. }));
        assert_eq!(
            error.to_string(),
            format!(
                "another board server uses the state directory {}",
                dir.path().display()
            )
        );
    }

    #[test]
    fn acquire_creates_the_state_directory() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let nested = dir.path().join("a").join("b");
        let _holder = acquire(&nested).expect("lock");
        assert!(nested.join(LOCK_FILE).is_file());
    }
}
