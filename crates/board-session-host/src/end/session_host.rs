//! Finding the session host of a name, to signal it and nothing else.
//!
//! The lock on the name's lock file leads to it, by the process id the kernel tells. What that
//! process runs is checked on top; no process is looked up by what it runs, or by an id from a file
//! or a message.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use board_core::config::BOARD_NAME;
use board_core::forwarding::OLD_BOARD_NAME;
use rustix::process::{Signal, geteuid};

use super::process::Process;
use crate::host::{LAUNCH_COMMAND, LAUNCH_SHELL_COMMAND};
use crate::socket_dir::{SessionName, SocketDirectory};

/// The file names of the executable a session host runs: one started before the board was renamed
/// keeps the old name for as long as it lives.
const EXECUTABLES: [&str; 2] = [BOARD_NAME, OLD_BOARD_NAME];
/// The commands whose process is a session host.
const COMMANDS: [&str; 2] = [LAUNCH_COMMAND, LAUNCH_SHELL_COMMAND];
/// What the kernel adds to the path of an executable that was removed or replaced.
const DELETED: &[u8] = b" (deleted)";

/// Why no session host was found for a name.
#[derive(Debug, thiserror::Error)]
pub(super) enum NoSessionHost {
    #[error("no process holds its name")]
    NameFree,
    #[error("its name is held, but by no process of this user that can be read")]
    HolderUnknown,
    #[error("process {before} held its name and let go, and process {now} holds it now")]
    HolderChanged { before: u32, now: u32 },
    #[error("its name is held by this very process")]
    ThisProcess,
    #[error("process {pid}, which holds its name, is no session host: it runs {command}")]
    AnotherProgram { pid: u32, command: String },
    #[error("process {pid}, which holds its name, cannot be read: {source}")]
    Unreadable { pid: u32, source: io::Error },
    #[error("cannot tell which process holds its name: {0}")]
    Lock(#[from] io::Error),
}

/// The session host of a name, held open.
#[derive(Debug)]
pub(super) struct SessionHost {
    process: Process,
}

impl SessionHost {
    /// Finds the session host of `name`: the process that holds the name's lock in `dir`, still
    /// holds it after `hold`, and runs the command that hosts a session. A process that holds the
    /// lock only to clean up has let go by then.
    pub(super) async fn find(
        dir: &SocketDirectory,
        name: &SessionName,
        hold: Duration,
    ) -> Result<Self, NoSessionHost> {
        let pid = holder(dir, name)?;
        let process = Process::open(pid)
            .map_err(|source| NoSessionHost::Unreadable { pid, source })?
            .ok_or(NoSessionHost::NameFree)?;
        tokio::time::sleep(hold).await;

        let program = check_program(pid);
        // The holder is looked up last, so that as little as possible lies between that and the
        // signal. It comes first in the answer: a process that has gone cannot be read.
        let now = holder(dir, name)?;
        if now != pid {
            return Err(NoSessionHost::HolderChanged { before: pid, now });
        }
        program?;
        Ok(Self { process })
    }

    pub(super) fn pid(&self) -> u32 {
        self.process.pid()
    }

    /// Sends `signal`; `Ok(false)` when the session host has gone meanwhile.
    pub(super) fn signal(&self, signal: Signal) -> io::Result<bool> {
        self.process.signal(signal)
    }

    pub(super) fn has_exited(&self) -> bool {
        self.process.has_exited()
    }

    /// Whether another process has taken the lock of `name` since. Finding no holder proves
    /// nothing: the kernel empties the list of a dying process's files before it frees their locks,
    /// and a child that inherited the lock is not found as its holder.
    pub(super) fn is_succeeded(&self, dir: &SocketDirectory, name: &SessionName) -> bool {
        // Asked before the holder is looked up: only then is a holder with this id a new process
        // that was given the id again.
        let has_exited = self.has_exited();
        holder(dir, name).is_ok_and(|holder| has_exited || holder != self.pid())
    }
}

/// The process that holds the lock of `name`.
fn holder(dir: &SocketDirectory, name: &SessionName) -> Result<u32, NoSessionHost> {
    let Some(lock_file) = dir.open_lock_file(name)? else {
        return Err(NoSessionHost::NameFree);
    };
    match lock_holder(&lock_file)? {
        Some(pid) => Ok(pid),
        None if dir.is_claimed(name)? => Err(NoSessionHost::HolderUnknown),
        None => Err(NoSessionHost::NameFree),
    }
}

/// The process of this user that holds the exclusive lock on `lock_file`. One whose files cannot
/// be read is passed over.
fn lock_holder(lock_file: &File) -> io::Result<Option<u32>> {
    let user = geteuid().as_raw();
    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        let is_ours = entry
            .metadata()
            .is_ok_and(|metadata| metadata.uid() == user);
        if is_ours && matches!(holds_lock(pid, lock_file), Ok(true)) {
            return Ok(Some(pid));
        }
    }
    Ok(None)
}

/// Whether process `pid` took the exclusive lock on `lock_file` and holds it.
///
/// `/proc/locks` cannot tell: on btrfs the device it names is not the one the file reports.
fn holds_lock(pid: u32, lock_file: &File) -> io::Result<bool> {
    let wanted = lock_file.metadata()?;
    for entry in fs::read_dir(format!("/proc/{pid}/fd"))? {
        let descriptor = entry?;
        let info = PathBuf::from(format!("/proc/{pid}/fdinfo")).join(descriptor.file_name());
        let Some(info) = while_open(fs::read_to_string(info))? else {
            continue;
        };
        if !info.lines().any(|line| is_exclusive_lock_of(line, pid)) {
            continue;
        }
        if let Some(file) = while_open(fs::metadata(descriptor.path()))?
            && (file.dev(), file.ino()) == (wanted.dev(), wanted.ino())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `None` when the descriptor was closed before it could be read.
fn while_open<T>(read: io::Result<T>) -> io::Result<Option<T>> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether `line` of a descriptor's `fdinfo` tells of an exclusive `flock` lock that `pid` took. A
/// child that inherited the descriptor shares the lock, but the line names its parent.
fn is_exclusive_lock_of(line: &str, pid: u32) -> bool {
    let mut words = line.split_whitespace();
    words.next() == Some("lock:")
        && words.nth(1) == Some("FLOCK")
        && words.nth(1) == Some("WRITE")
        && words.next().and_then(|word| word.parse().ok()) == Some(pid)
}

/// Checks that process `pid` is an `agent-board` running a command that hosts a session.
fn check_program(pid: u32) -> Result<(), NoSessionHost> {
    if pid == std::process::id() {
        return Err(NoSessionHost::ThisProcess);
    }
    let unreadable = |source| NoSessionHost::Unreadable { pid, source };
    let executable = fs::read_link(format!("/proc/{pid}/exe")).map_err(unreadable)?;
    let command_line = fs::read(format!("/proc/{pid}/cmdline")).map_err(unreadable)?;

    let path = executable.as_os_str().as_bytes();
    let path = Path::new(OsStr::from_bytes(
        path.strip_suffix(DELETED).unwrap_or(path),
    ));
    let command = command_line.split(|&byte| byte == 0).nth(1);
    // The arguments of another program may hold anything, so they are not shown.
    let command = match command {
        Some(command)
            if EXECUTABLES
                .iter()
                .any(|&name| path.file_name() == Some(OsStr::new(name))) =>
        {
            if COMMANDS.iter().any(|name| command == name.as_bytes()) {
                return Ok(());
            }
            format!("{} {}", path.display(), String::from_utf8_lossy(command))
        }
        _ => path.display().to_string(),
    };
    Err(NoSessionHost::AnotherProgram { pid, command })
}

#[cfg(test)]
mod tests {
    use std::process::{Child, Command};
    use std::time::Instant;

    use rustix::fs::{FlockOperation, flock};

    use super::*;

    fn lock_file_in(directory: &Path) -> (PathBuf, File) {
        let path = directory.join("work.lock");
        File::create(&path).unwrap();
        let file = File::open(&path).unwrap();
        (path, file)
    }

    /// Waits until the kernel tells of a holder of the lock.
    fn wait_for_holder(lock_file: &File) -> u32 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(pid) = lock_holder(lock_file).unwrap() {
                return pid;
            }
            assert!(Instant::now() < deadline, "nothing took the lock");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn end(mut child: Child) {
        child.kill().unwrap();
        child.wait().unwrap();
    }

    fn assert_the_holder_is_found_in(directory: &Path) {
        let (path, file) = lock_file_in(directory);
        assert_eq!(lock_holder(&file).unwrap(), None);
        let child = Command::new("flock")
            .arg("--no-fork")
            .arg(&path)
            .args(["sleep", "30"])
            .spawn()
            .unwrap();

        let holder = wait_for_holder(&file);
        let expected = child.id();
        end(child);

        assert_eq!(holder, expected);
        assert_eq!(lock_holder(&file).unwrap(), None);
    }

    #[test]
    fn the_holder_of_a_lock_is_found_in_the_temporary_directory() {
        let directory = tempfile::tempdir().unwrap();

        assert_the_holder_is_found_in(directory.path());
    }

    /// The build directory is often on another file system than the temporary one, such as btrfs.
    #[test]
    fn the_holder_of_a_lock_is_found_in_the_build_directory() {
        let executable = std::env::current_exe().unwrap();
        let directory = tempfile::tempdir_in(executable.parent().unwrap()).unwrap();

        assert_the_holder_is_found_in(directory.path());
    }

    #[test]
    fn a_shared_lock_and_a_lock_of_another_file_are_not_the_lock() {
        let directory = tempfile::tempdir().unwrap();
        let (path, file) = lock_file_in(directory.path());
        let shared = File::open(&path).unwrap();
        flock(&shared, FlockOperation::NonBlockingLockShared).unwrap();
        let other = File::create(directory.path().join("other.lock")).unwrap();
        flock(&other, FlockOperation::NonBlockingLockExclusive).unwrap();

        assert_eq!(lock_holder(&file).unwrap(), None);
    }

    #[test]
    fn only_a_line_of_an_exclusive_lock_that_the_process_took_counts() {
        let line = "lock:\t1: FLOCK  ADVISORY  WRITE 41 00:39:2867332 0 EOF";

        assert!(is_exclusive_lock_of(line, 41));
        assert!(!is_exclusive_lock_of(line, 4));
        for other in [
            "lock:\t1: FLOCK  ADVISORY  READ 41 00:39:2867332 0 EOF",
            "lock:\t1: POSIX  ADVISORY  WRITE 41 00:39:2867332 0 EOF",
            "lock:\t1: FLOCK  ADVISORY  WRITE",
            "ino:\t41",
            "",
        ] {
            assert!(!is_exclusive_lock_of(other, 41), "{other}");
        }
    }
}
