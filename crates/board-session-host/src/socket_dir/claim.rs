//! Claiming a session's name through its lock file, and recognising sockets that nothing owns.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{FlockOperation, flock};
use rustix::io::Errno;

use super::{SessionName, SocketDirectory};

const LOCK_MODE: u32 = 0o600;
/// How long a claim waits for a lock somebody else holds; a leftover cleanup holds it only briefly.
const CLAIM_PATIENCE: Duration = Duration::from_millis(200);
const LOCK_POLL: Duration = Duration::from_millis(10);
/// How often a claim starts over because the lock file was replaced under it.
const ATTEMPTS: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum ClaimError {
    #[error("a session named {0} is already running")]
    Taken(SessionName),
    #[error("cannot claim the name through {}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
}

/// The claim on a session's name: an exclusive lock on its lock file, held until this is dropped
/// or released, or the process ends, however it ends.
///
/// The lock file is opened close-on-exec, so neither the program nor anything it leaves running
/// keeps the claim after the session host is gone.
#[derive(Debug)]
pub struct NameClaim {
    file: File,
    path: PathBuf,
}

impl NameClaim {
    /// Removes the lock file while still holding the lock, then unlocks and closes it.
    ///
    /// Dropping the claim instead leaves the lock file behind, which the next claim or the
    /// leftover cleanup of the name reuses.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the lock file cannot be removed; the claim is given up anyway.
    pub fn release(self) -> io::Result<()> {
        let removed = match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        flock(&self.file, FlockOperation::Unlock)?;
        removed
    }
}

impl SocketDirectory {
    /// Claims `name`: no other session host holds it, and none starts holding it, while the
    /// returned claim lives. A `<name>.sock` found while the claim is held is a leftover.
    ///
    /// # Errors
    ///
    /// Returns [`ClaimError::Taken`] when another claim still holds the name after a short wait,
    /// and [`ClaimError::Io`] when the lock file cannot be opened or locked.
    pub fn claim(&self, name: &SessionName) -> Result<NameClaim, ClaimError> {
        self.claim_within(name, CLAIM_PATIENCE)
    }

    /// Claims `name` as [`Self::claim`] does, but gives up at once when another claim holds it,
    /// for a caller that has other names to try.
    ///
    /// # Errors
    ///
    /// As [`Self::claim`], without the wait.
    pub fn claim_without_waiting(&self, name: &SessionName) -> Result<NameClaim, ClaimError> {
        self.claim_within(name, Duration::ZERO)
    }

    fn claim_within(
        &self,
        name: &SessionName,
        patience: Duration,
    ) -> Result<NameClaim, ClaimError> {
        let path = self.lock_path(name);
        match lock(&path, patience, || {}) {
            Ok(Some(claim)) => Ok(claim),
            Ok(None) => Err(ClaimError::Taken(name.clone())),
            Err(source) => Err(ClaimError::Io { path, source }),
        }
    }

    /// Removes the socket and the lock file of `name` when nothing holds the name, and tells
    /// whether it did. A name that is held is left untouched, even when nothing answers on its
    /// socket yet: its session host is starting or busy.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the lock file cannot be opened or locked, or when a file cannot
    /// be removed.
    pub fn remove_if_leftover(&self, name: &SessionName) -> io::Result<bool> {
        let Some(claim) = lock(&self.lock_path(name), Duration::ZERO, || {})? else {
            return Ok(false);
        };
        match fs::remove_file(self.socket_path(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        claim.release()?;
        Ok(true)
    }
}

/// Opens the lock file at `path` and locks it, waiting up to `patience` for a holder to let go.
/// Returns `None` when it is still held then.
///
/// A holder that releases removes the lock file while still holding the lock, so the file that
/// was locked may no longer be the one at `path`; the lock is then worth nothing and it starts
/// over. `after_open` runs between opening and locking.
fn lock(
    path: &Path,
    patience: Duration,
    mut after_open: impl FnMut(),
) -> io::Result<Option<NameClaim>> {
    for _ in 0..ATTEMPTS {
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(LOCK_MODE)
            .open(path)?;
        after_open();
        if !lock_within(&file, patience)? {
            return Ok(None);
        }
        if names_the_file(path, &file)? {
            return Ok(Some(NameClaim {
                file,
                path: path.to_owned(),
            }));
        }
    }
    Err(io::Error::other("the lock file keeps being replaced"))
}

/// Takes an exclusive lock on `file`, retrying until `patience` is over. Returns whether it got it.
fn lock_within(file: &File, patience: Duration) -> io::Result<bool> {
    let deadline = Instant::now() + patience;
    loop {
        match flock(file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => return Ok(true),
            Err(Errno::WOULDBLOCK) if Instant::now() < deadline => thread::sleep(LOCK_POLL),
            Err(Errno::WOULDBLOCK) => return Ok(false),
            Err(error) => return Err(error.into()),
        }
    }
}

/// Tells whether `path` still names `file`: the same device and inode.
fn names_the_file(path: &Path, file: &File) -> io::Result<bool> {
    let held = file.metadata()?;
    match fs::metadata(path) {
        Ok(current) => Ok((current.dev(), current.ino()) == (held.dev(), held.ino())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::net::UnixListener;

    use rustix::io::{FdFlags, fcntl_getfd};

    use super::*;
    use crate::socket_dir::RUNTIME_DIR_VARIABLE;

    fn directory_in(runtime: &Path) -> SocketDirectory {
        let directory = SocketDirectory::from_lookup(|variable| {
            (variable == RUNTIME_DIR_VARIABLE).then(|| OsString::from(runtime))
        })
        .unwrap();
        directory.ensure().unwrap();
        directory
    }

    fn name() -> SessionName {
        "work".parse().unwrap()
    }

    #[test]
    fn a_name_that_is_claimed_is_taken() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let _claim = directory.claim(&name()).unwrap();
        let started = Instant::now();

        let second = directory.claim(&name());

        assert!(matches!(second, Err(ClaimError::Taken(taken)) if taken == name()));
        assert!(started.elapsed() >= CLAIM_PATIENCE);
        assert!(directory.lock_path(&name()).exists());
    }

    #[test]
    fn a_claim_that_does_not_wait_gives_up_at_once_on_a_name_that_is_held() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let _claim = directory.claim(&name()).unwrap();
        let started = Instant::now();

        let second = directory.claim_without_waiting(&name());

        assert!(matches!(second, Err(ClaimError::Taken(taken)) if taken == name()));
        assert!(started.elapsed() < CLAIM_PATIENCE);
        assert!(
            directory
                .claim_without_waiting(&"free".parse().unwrap())
                .is_ok()
        );
    }

    #[test]
    fn other_names_are_not_affected_by_a_claim() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let _claim = directory.claim(&name()).unwrap();

        let other = directory.claim(&"other".parse().unwrap());

        assert!(other.is_ok());
    }

    #[test]
    fn the_lock_file_is_private_and_closed_on_exec() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());

        let claim = directory.claim(&name()).unwrap();

        let mode = fs::metadata(directory.lock_path(&name())).unwrap().mode();
        assert_eq!(mode & 0o777, 0o600);
        let flags = fcntl_getfd(&claim.file).unwrap();
        assert!(flags.contains(FdFlags::CLOEXEC));
    }

    #[test]
    fn a_released_claim_leaves_no_lock_file_and_the_name_can_be_claimed_again() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let claim = directory.claim(&name()).unwrap();

        claim.release().unwrap();

        assert!(!directory.lock_path(&name()).exists());
        assert!(directory.claim(&name()).is_ok());
    }

    #[test]
    fn a_dropped_claim_gives_the_name_up_and_leaves_the_lock_file_for_reuse() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        drop(directory.claim(&name()).unwrap());

        assert!(directory.lock_path(&name()).exists());
        assert!(directory.claim(&name()).is_ok());
    }

    #[test]
    fn a_claim_waits_for_a_holder_that_lets_go_in_time() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let first = directory.claim(&name()).unwrap();
        let releasing = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            first.release().unwrap();
        });

        let second = directory.claim(&name());

        releasing.join().unwrap();
        assert!(second.is_ok());
    }

    #[test]
    fn a_lock_file_replaced_between_opening_and_locking_is_not_trusted() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let path = directory.lock_path(&name());
        let mut opened = 0;

        let claim = lock(&path, Duration::ZERO, || {
            opened += 1;
            if opened == 1 {
                fs::remove_file(&path).unwrap();
                File::create(&path).unwrap();
            }
        })
        .unwrap()
        .expect("the claim");

        assert_eq!(opened, 2);
        assert!(names_the_file(&path, &claim.file).unwrap());
        assert!(matches!(
            directory.claim(&name()),
            Err(ClaimError::Taken(_))
        ));
    }

    #[test]
    fn a_lock_file_that_keeps_being_replaced_fails_the_claim() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let path = directory.lock_path(&name());

        let result = lock(&path, Duration::ZERO, || {
            fs::remove_file(&path).unwrap();
            File::create(&path).unwrap();
        });

        assert!(result.is_err());
    }

    #[test]
    fn a_path_that_names_another_file_does_not_name_the_file() {
        let runtime = tempfile::tempdir().unwrap();
        let held = File::create(runtime.path().join("held")).unwrap();
        let other = runtime.path().join("other");
        File::create(&other).unwrap();

        assert!(!names_the_file(&other, &held).unwrap());
        assert!(!names_the_file(&runtime.path().join("gone"), &held).unwrap());
        assert!(names_the_file(&runtime.path().join("held"), &held).unwrap());
    }

    #[test]
    fn a_socket_whose_name_is_free_is_a_leftover_and_goes_with_its_lock_file() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        drop(UnixListener::bind(directory.socket_path(&name())).unwrap());
        File::create(directory.lock_path(&name())).unwrap();

        let removed = directory.remove_if_leftover(&name()).unwrap();

        assert!(removed);
        assert!(!directory.socket_path(&name()).exists());
        assert!(!directory.lock_path(&name()).exists());
    }

    #[test]
    fn a_socket_whose_name_is_held_is_not_a_leftover() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let claim = directory.claim(&name()).unwrap();
        let _listener = UnixListener::bind(directory.socket_path(&name())).unwrap();
        let started = Instant::now();

        let removed = directory.remove_if_leftover(&name()).unwrap();

        assert!(!removed);
        assert!(started.elapsed() < CLAIM_PATIENCE);
        assert!(directory.socket_path(&name()).exists());
        assert!(directory.lock_path(&name()).exists());
        drop(claim);
    }

    #[test]
    fn a_leftover_cleanup_leaves_other_names_and_files_alone() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let other: SessionName = "other".parse().unwrap();
        drop(UnixListener::bind(directory.socket_path(&name())).unwrap());
        drop(UnixListener::bind(directory.socket_path(&other)).unwrap());
        let error_file = directory.error_path(&name());
        fs::write(&error_file, b"{}").unwrap();

        directory.remove_if_leftover(&name()).unwrap();

        assert!(directory.socket_path(&other).exists());
        assert!(error_file.exists());
    }
}
