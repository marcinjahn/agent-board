//! The lifeline a test holds in place of a session's own `agent-board`.

#![allow(clippy::expect_used, reason = "a test that cannot go on has failed")]

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_RETRY: Duration = Duration::from_millis(10);

/// Holds the lifeline at `path` for as long as the file returned is kept, creating it when there
/// is none.
///
/// The server asks whether a session is live by taking a shared lock on this file for a moment.
/// So the lock is waited for, as `agent-board lifeline` does.
pub fn hold(path: &Path) -> File {
    let directory = path.parent().expect("a lifelines directory");
    fs::create_dir_all(directory).expect("the lifelines directory");
    let lifeline = OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .expect("a lifeline");
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        match lifeline.try_lock() {
            Ok(()) => return lifeline,
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                thread::sleep(LOCK_RETRY);
            }
            Err(error) => panic!("the lifeline is not to be had: {error:?}"),
        }
    }
}

#[test]
fn a_lifeline_that_is_being_asked_about_is_held_once_the_question_is_over() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("sid");
    let asking = File::create(&path).expect("a lifeline");
    asking.try_lock_shared().expect("nothing else locks it");

    let answered = thread::spawn(move || {
        thread::sleep(LOCK_RETRY * 5);
        drop(asking);
    });
    let _held = hold(&path);

    answered.join().expect("the question is over");
}
