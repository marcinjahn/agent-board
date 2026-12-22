//! Whether a session's Claude Code runs right now.
//!
//! `session-board` keeps the session's lifeline file locked for exactly that long. A lock is
//! asked rather than a process id because the server and the session may run in different
//! agent-cages, which share these files but not their process ids.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rustix::fs::{FlockOperation, Mode, OFlags, flock};
use rustix::io::Errno;

/// How often a lifeline that is replaced while it is taken is taken again.
const ATTEMPTS: usize = 5;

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
/// locked. A symlink at `path` is not followed and is such an error.
pub fn is_live(path: &Path) -> io::Result<bool> {
    let Some(lifeline) = open_existing(path)? else {
        return Ok(false);
    };
    match flock(&lifeline, FlockOperation::NonBlockingLockShared) {
        Ok(()) => Ok(false),
        Err(Errno::WOULDBLOCK) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

/// What [`take_for_removal`] found at the path of a lifeline.
#[derive(Debug)]
pub enum ForRemoval {
    /// There is no lifeline file.
    Missing,
    /// Someone holds a lock on it: the session is live, or is being asked whether it is.
    Held,
    /// No session holds it, and none can take it while the guard lives.
    Taken(RemovalGuard),
}

/// The exclusive lock on a lifeline file, held while what belongs to its session is removed.
/// Dropping it releases the lock and removes nothing.
#[derive(Debug)]
pub struct RemovalGuard {
    file: File,
    path: PathBuf,
}

impl RemovalGuard {
    /// Removes the lifeline file and then releases the lock. A file that is no longer the locked
    /// one is left alone.
    ///
    /// # Errors
    ///
    /// Returns the error of inspecting or removing the file.
    pub fn remove(self) -> io::Result<()> {
        if names_the_file(&self.path, &self.file)? {
            fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

/// Takes the lifeline at `path` without waiting for it and without creating it.
///
/// # Errors
///
/// Returns the error of opening, locking or inspecting the file, other than the file being
/// missing or locked. A symlink or anything else that is no regular file is such an error, and so
/// is a file that keeps being replaced.
pub fn take_for_removal(path: &Path) -> io::Result<ForRemoval> {
    take(path, || {})
}

/// `after_open` runs between opening and locking.
fn take(path: &Path, mut after_open: impl FnMut()) -> io::Result<ForRemoval> {
    for _ in 0..ATTEMPTS {
        let Some(file) = open_existing(path)? else {
            return Ok(ForRemoval::Missing);
        };
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("the lifeline is no regular file"));
        }
        after_open();
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {}
            Err(Errno::WOULDBLOCK) => return Ok(ForRemoval::Held),
            Err(error) => return Err(error.into()),
        }
        if names_the_file(path, &file)? {
            return Ok(ForRemoval::Taken(RemovalGuard {
                file,
                path: path.to_owned(),
            }));
        }
    }
    Err(io::Error::other("the lifeline keeps being replaced"))
}

/// Opens the file at `path` if there is one, without following a symlink as the file itself.
fn open_existing(path: &Path) -> io::Result<Option<File>> {
    // `NONBLOCK` keeps opening a FIFO from waiting for a writer.
    match rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(file) => Ok(Some(File::from(file))),
        Err(Errno::NOENT) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Whether `path` itself is still `file`: the same device and inode.
fn names_the_file(path: &Path, file: &File) -> io::Result<bool> {
    let held = file.metadata()?;
    match fs::symlink_metadata(path) {
        Ok(current) => Ok((current.dev(), current.ino()) == (held.dev(), held.ino())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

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

    fn taken(path: &Path) -> RemovalGuard {
        match take_for_removal(path).expect("the lifeline is taken") {
            ForRemoval::Taken(guard) => guard,
            other => panic!("not taken: {other:?}"),
        }
    }

    #[test]
    fn a_symlink_is_not_followed() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let target = directory.path().join("target");
        File::create(&target).expect("target");

        for (name, points_to) in [("to-file", target), ("dangling", "nowhere".into())] {
            let path = directory.path().join(name);
            symlink(&points_to, &path).expect("symlink");

            let probe = is_live(&path).expect_err("a symlink");
            let taking = take_for_removal(&path).expect_err("a symlink");

            assert_eq!(probe.raw_os_error(), Some(Errno::LOOP.raw_os_error()));
            assert_eq!(taking.raw_os_error(), Some(Errno::LOOP.raw_os_error()));
            assert!(path.is_symlink(), "{name}");
        }
    }

    #[test]
    fn a_held_lifeline_is_not_taken() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        let holder = File::create(&path).expect("lifeline");
        lock_exclusively(&holder);

        assert!(matches!(take_for_removal(&path), Ok(ForRemoval::Held)));
        assert!(path.exists());
    }

    #[test]
    fn a_missing_lifeline_is_not_created() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");

        assert!(matches!(take_for_removal(&path), Ok(ForRemoval::Missing)));
        assert!(!path.exists());
    }

    #[test]
    fn a_directory_is_no_lifeline() {
        let directory = tempfile::tempdir().expect("temporary directory");

        take_for_removal(directory.path()).expect_err("a directory");
    }

    #[test]
    fn a_taken_lifeline_is_refused_to_others_until_the_guard_is_dropped() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        File::create(&path).expect("lifeline");

        let guard = taken(&path);

        assert!(matches!(take_for_removal(&path), Ok(ForRemoval::Held)));
        let session = File::open(&path).expect("lifeline");
        assert_eq!(
            flock(&session, FlockOperation::NonBlockingLockExclusive),
            Err(Errno::WOULDBLOCK)
        );
        drop(guard);
        assert!(path.exists());
        lock_exclusively(&session);
    }

    #[test]
    fn the_guard_removes_its_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        File::create(&path).expect("lifeline");

        taken(&path).remove().expect("removal");

        assert!(!path.exists());
    }

    #[test]
    fn the_guard_leaves_a_file_put_in_place_of_its_own() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        File::create(&path).expect("lifeline");
        let guard = taken(&path);

        fs::remove_file(&path).expect("removal");
        fs::write(&path, "new").expect("a new lifeline");
        guard.remove().expect("nothing to remove");

        assert_eq!(fs::read_to_string(&path).expect("the new one"), "new");
    }

    #[test]
    fn a_lifeline_replaced_before_it_is_locked_is_taken_anew() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        File::create(&path).expect("lifeline");
        let mut replaced = false;

        let result = take(&path, || {
            if !replaced {
                fs::remove_file(&path).expect("removal");
                fs::write(&path, "new").expect("a new lifeline");
                replaced = true;
            }
        })
        .expect("taken");

        assert!(matches!(result, ForRemoval::Taken(_)));
        assert!(is_live(&path).expect("probe"));
    }

    #[test]
    fn a_lifeline_removed_before_it_is_locked_is_missing() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("sid");
        File::create(&path).expect("lifeline");

        let result = take(&path, || {
            let _ = fs::remove_file(&path);
        });

        assert!(matches!(result, Ok(ForRemoval::Missing)));
    }
}
