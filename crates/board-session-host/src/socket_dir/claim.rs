//! Claiming a session's name through its lock file, and recognising sockets that nothing owns.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{FlockOperation, Mode, OFlags, flock};
use rustix::io::Errno;

use super::{HostFile, HostFileKind, SessionName, SocketDirectory};

const LOCK_MODE: u32 = 0o600;
/// How long a claim waits for a lock somebody else holds; a leftover cleanup holds it only briefly.
pub(crate) const CLAIM_PATIENCE: Duration = Duration::from_millis(200);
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
        let removed = remove_if_present(&self.path);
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
        remove_if_present(&self.socket_path(name))?;
        claim.release()?;
        Ok(true)
    }

    /// Tells whether `name` is claimed, changing nothing: a missing lock file is not created, and a
    /// symlink in its place is not followed.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when an existing lock file cannot be opened or its lock probed.
    pub fn is_claimed(&self, name: &SessionName) -> io::Result<bool> {
        is_locked(&self.lock_path(name), || {})
    }

    /// Opens the lock file of `name` to look at it, as [`Self::is_claimed`] does; `None` when there
    /// is none.
    pub(crate) fn open_lock_file(&self, name: &SessionName) -> io::Result<Option<File>> {
        open_existing(&self.lock_path(name))
    }

    /// Removes what a gone session host left under `name`: those of its [`Self::files`] that
    /// `wanted` picks, looked at while the name is claimed. Returns the files removed, or `None`
    /// when the name is held, which leaves everything as it is. A lock file made for this claim
    /// does not stay, and one that was there stays unless `wanted` picks it.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the lock file cannot be opened or locked, when the directory
    /// cannot be read, or when a file cannot be removed.
    pub fn remove_leftover_files(
        &self,
        name: &SessionName,
        wanted: impl Fn(&HostFile) -> bool,
    ) -> io::Result<Option<Vec<HostFile>>> {
        let lock_path = self.lock_path(name);
        let had_lock_file = match fs::symlink_metadata(&lock_path) {
            Ok(_) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
        let Some(claim) = lock(&lock_path, Duration::ZERO, || {})? else {
            return Ok(None);
        };
        // The lock file goes last, by releasing the claim.
        let removed = self.files().and_then(|mut files| {
            let mut files = files.remove(name).unwrap_or_default();
            files.retain(|file| (had_lock_file || file.kind != HostFileKind::Lock) && wanted(file));
            files
                .iter()
                .filter(|file| file.kind != HostFileKind::Lock)
                .try_for_each(|file| remove_if_present(&file.path))?;
            Ok(files)
        });
        let lock_file_goes = !had_lock_file
            || removed
                .as_ref()
                .is_ok_and(|files| files.iter().any(|file| file.kind == HostFileKind::Lock));
        let released = if lock_file_goes {
            claim.release()
        } else {
            Ok(())
        };
        let removed = removed?;
        released?;
        Ok(Some(removed))
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Opens the lock file at `path` to look at it, without creating it or following a symlink; `None`
/// when there is none.
fn open_existing(path: &Path) -> io::Result<Option<File>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    match rustix::fs::open(path, flags, Mode::empty()) {
        Ok(file) => Ok(Some(File::from(file))),
        Err(Errno::NOENT) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Tells whether somebody holds the lock of the file at `path`, without creating it. It starts over,
/// as [`lock`] does, when the file was replaced under it. `after_open` runs between opening and
/// probing.
fn is_locked(path: &Path, mut after_open: impl FnMut()) -> io::Result<bool> {
    for _ in 0..ATTEMPTS {
        let Some(file) = open_existing(path)? else {
            return Ok(false);
        };
        after_open();
        match flock(&file, FlockOperation::NonBlockingLockShared) {
            Ok(()) => {}
            Err(Errno::WOULDBLOCK) => return Ok(true),
            Err(error) => return Err(error.into()),
        }
        if names_the_file(path, &file)? {
            return Ok(false);
        }
    }
    Err(replaced_too_often())
}

fn replaced_too_often() -> io::Error {
    io::Error::other("the lock file keeps being replaced")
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
            .custom_flags(OFlags::NOFOLLOW.bits().cast_signed())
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
    Err(replaced_too_often())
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
        let directory = SocketDirectory::from_lookup(
            |variable| (variable == RUNTIME_DIR_VARIABLE).then(|| OsString::from(runtime)),
            None,
        )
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

    fn leave_leftovers(directory: &SocketDirectory) -> [PathBuf; 6] {
        drop(UnixListener::bind(directory.socket_path(&name())).unwrap());
        let paths = [
            directory.socket_path(&name()),
            directory.lock_path(&name()),
            directory.error_path(&name()),
            directory.path().join(".work.error.123"),
            directory.record_path(&name()),
            directory.path().join(".work.record.123"),
        ];
        for path in &paths[1..] {
            File::create(path).unwrap();
        }
        paths
    }

    fn kinds(files: &[HostFile]) -> Vec<HostFileKind> {
        files.iter().map(|file| file.kind).collect()
    }

    #[test]
    fn a_name_is_claimed_only_while_its_lock_is_held() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());

        assert!(!directory.is_claimed(&name()).unwrap());
        assert!(!directory.lock_path(&name()).exists());

        let claim = directory.claim(&name()).unwrap();
        assert!(directory.is_claimed(&name()).unwrap());

        drop(claim);
        assert!(!directory.is_claimed(&name()).unwrap());
        assert!(directory.lock_path(&name()).exists());
    }

    #[test]
    fn a_lock_file_replaced_before_it_is_probed_is_probed_again() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let path = directory.lock_path(&name());
        File::create(&path).unwrap();
        let mut claim = None;

        let locked = is_locked(&path, || {
            if claim.is_none() {
                fs::remove_file(&path).unwrap();
                claim = Some(directory.claim(&name()).unwrap());
            }
        });

        assert!(locked.unwrap());
    }

    #[test]
    fn a_symlink_in_place_of_the_lock_file_is_never_followed() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let target = directory.path().join("target");
        std::os::unix::fs::symlink(&target, directory.lock_path(&name())).unwrap();
        drop(UnixListener::bind(directory.socket_path(&name())).unwrap());

        assert!(directory.is_claimed(&name()).is_err());
        assert!(directory.claim(&name()).is_err());
        assert!(directory.remove_if_leftover(&name()).is_err());
        assert!(directory.remove_leftover_files(&name(), |_| true).is_err());
        assert!(!target.exists());
        assert!(directory.socket_path(&name()).exists());
        assert!(directory.lock_path(&name()).is_symlink());
    }

    #[test]
    fn everything_a_gone_session_host_left_is_removed() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let paths = leave_leftovers(&directory);

        let removed = directory.remove_leftover_files(&name(), |_| true).unwrap();

        assert_eq!(
            kinds(&removed.expect("the name is free")),
            [
                HostFileKind::Socket,
                HostFileKind::Lock,
                HostFileKind::Error,
                HostFileKind::UnfinishedError,
                HostFileKind::Record,
                HostFileKind::UnfinishedRecord,
            ]
        );
        assert!(paths.iter().all(|path| !path.exists()));
    }

    #[test]
    fn nothing_is_removed_under_a_name_that_is_held() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let _claim = directory.claim(&name()).unwrap();
        let paths = leave_leftovers(&directory);

        let removed = directory.remove_leftover_files(&name(), |_| true).unwrap();

        assert_eq!(removed, None);
        assert!(paths.iter().all(|path| path.exists()));
    }

    #[test]
    fn files_that_are_not_wanted_stay_with_the_lock_file_that_was_there() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let [socket, lock_file, error_file, others @ ..] = leave_leftovers(&directory);

        let removed = directory
            .remove_leftover_files(&name(), |file| file.kind == HostFileKind::Error)
            .unwrap();

        assert_eq!(kinds(&removed.unwrap()), [HostFileKind::Error]);
        assert!(!error_file.exists());
        assert!(socket.exists() && lock_file.exists());
        assert!(others.iter().all(|path| path.exists()));
        assert!(!directory.is_claimed(&name()).unwrap());
    }

    #[test]
    fn a_removal_leaves_no_new_lock_file_behind() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        drop(UnixListener::bind(directory.socket_path(&name())).unwrap());

        let kept = directory.remove_leftover_files(&name(), |_| false).unwrap();
        assert_eq!(kept, Some(Vec::new()));
        assert!(!directory.lock_path(&name()).exists());

        let removed = directory.remove_leftover_files(&name(), |_| true).unwrap();
        assert_eq!(kinds(&removed.unwrap()), [HostFileKind::Socket]);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_removal_leaves_symlinks_and_other_names_alone() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let other = directory.path().join("other.error");
        File::create(&other).unwrap();
        std::os::unix::fs::symlink(&other, directory.error_path(&name())).unwrap();

        let removed = directory.remove_leftover_files(&name(), |_| true).unwrap();

        assert_eq!(removed, Some(Vec::new()));
        assert!(directory.error_path(&name()).is_symlink());
        assert!(other.exists());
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
        let record = directory.record_path(&name());
        fs::write(&record, b"{}").unwrap();

        directory.remove_if_leftover(&name()).unwrap();

        assert!(directory.socket_path(&other).exists());
        assert!(error_file.exists());
        assert!(record.exists());
    }
}
