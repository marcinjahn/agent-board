//! Whether a session's Claude Code runs right now.
//!
//! `session-board` keeps the session's lifeline file locked for exactly that long. A lock is
//! asked rather than a process id because the server and the session may run in different
//! agent-cages, which share these files but not their process ids.

use std::fs::File;
use std::io;
use std::path::Path;

use rustix::fs::{FlockOperation, flock};
use rustix::io::Errno;

/// Whether the lifeline file at `path` is locked by another open file description. A missing
/// file means the session is not live.
///
/// This asks for a BSD `flock`, as `session-board` takes it, and not for an `fcntl` lock, which
/// is a different lock that never conflicts with it. The probing lock is released when the file
/// is closed on return.
///
/// # Errors
///
/// Returns the error of opening or locking the file, other than the file being missing or
/// locked.
pub fn is_live(path: &Path) -> io::Result<bool> {
    let lifeline = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    match flock(&lifeline, FlockOperation::NonBlockingLockShared) {
        Ok(()) => Ok(false),
        Err(Errno::WOULDBLOCK) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock_exclusively(file: &File) {
        flock(file, FlockOperation::NonBlockingLockExclusive).expect("nothing else holds a lock");
    }

    #[test]
    fn a_lock_held_by_another_open_file_means_live() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        let holder = File::create(&path).expect("lifeline");
        lock_exclusively(&holder);

        assert!(is_live(&path).expect("probe"));

        drop(holder);
        assert!(!is_live(&path).expect("probe"));
    }

    #[test]
    fn a_shared_lock_held_elsewhere_does_not_mean_live() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        let reader = File::create(&path).expect("lifeline");
        flock(&reader, FlockOperation::NonBlockingLockShared).expect("shared lock");

        assert!(!is_live(&path).expect("probe"));
    }

    #[test]
    fn an_unlocked_file_is_not_live_and_stays_unlocked() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        let file = File::create(&path).expect("lifeline");

        assert!(!is_live(&path).expect("probe"));
        lock_exclusively(&file);
    }

    #[test]
    fn a_missing_file_is_not_live() {
        let directory = tempfile::tempdir().expect("temporary directory");
        assert!(!is_live(&directory.path().join("sid")).expect("probe"));
        assert!(!is_live(&directory.path().join("missing").join("sid")).expect("probe"));
    }

    #[test]
    fn other_errors_propagate() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let file = directory.path().join("file");
        File::create(&file).expect("file");
        let error = is_live(&file.join("sid")).expect_err("a file is no directory");
        assert_eq!(error.kind(), io::ErrorKind::NotADirectory);
    }
}
