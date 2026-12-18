//! The `lifeline` command: the keep-alive process of a session.
//!
//! The server sees a session as running while someone holds a lock on its lifeline file. This
//! holds that lock for as long as the session's Claude Code runs, or until the file is taken away.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant};

use board_core::id::is_valid_id;
use board_core::procfs;
use board_core::store::Store;
use rustix::fs::{FlockOperation, flock};

use crate::commands::Failure;
use crate::context::Context;

const USAGE: &str = "usage: session-board lifeline <session-id> <claude-pid>";
const POLL: Duration = Duration::from_secs(2);
/// The server asks a lifeline's lock for an instant at a time; a new holder waits that out.
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_RETRY: Duration = Duration::from_millis(100);

/// Holds the lifeline of session `sid` until process `pid` is gone or the lifeline file is removed
/// or replaced, which is how `ended` takes a lifeline away.
///
/// # Errors
///
/// Fails with a usage message when an argument is not valid, and when the lifeline file cannot be
/// opened.
pub fn run(ctx: &Context, sid: Option<String>, pid: Option<String>) -> Result<ExitCode, Failure> {
    let (Some(sid), Some(pid)) = (
        sid.filter(|sid| is_valid_id(sid)),
        pid.filter(|pid| is_pid(pid)),
    ) else {
        return Err(Failure::new(USAGE));
    };
    // A pid that does not fit a process id is one that is gone.
    let pid = pid.parse::<u32>().ok();
    let path = Store::new(&ctx.endpoint.state_dir).lifeline_file(&sid);

    // Not `create_dir_all`: a state directory that was removed since the command that started
    // this lifeline is not to come back, with a lifeline in it that nobody asks.
    if let Some(directory) = path.parent()
        && fs::create_dir(directory).is_err()
        && !directory.is_dir()
    {
        return Ok(ExitCode::SUCCESS);
    }
    let lifeline = OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .map_err(|error| Failure::new(format!("{}: {error}", path.display())))?;
    if !lock_exclusively(&lifeline) {
        return Ok(ExitCode::SUCCESS);
    }

    while pid.is_some_and(procfs::can_signal) && names_open_file(&path, &lifeline) {
        sleep(POLL);
    }
    if names_open_file(&path, &lifeline) {
        let _ = fs::remove_file(&path);
    }
    Ok(ExitCode::SUCCESS)
}

fn is_pid(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Takes an exclusive lock on `file`, waiting for a holder to let go for a while.
fn lock_exclusively(file: &File) -> bool {
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        if flock(file, FlockOperation::NonBlockingLockExclusive).is_ok() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        sleep(LOCK_RETRY);
    }
}

/// Whether `path` is still the file that `file` was opened from, and not one that was removed or
/// put in its place.
fn names_open_file(path: &Path, file: &File) -> bool {
    let same = || -> io::Result<bool> {
        let named = fs::metadata(path)?;
        let open = file.metadata()?;
        Ok(named.dev() == open.dev() && named.ino() == open.ino())
    };
    same().unwrap_or(false)
}
