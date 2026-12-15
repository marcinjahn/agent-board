//! The watcher's long poll: it asks the server for the session's input until a reply ends it,
//! and tries again after a failure that may pass.

use std::process;
use std::thread::sleep;
use std::time::Duration;

use serde_json::json;

use super::directory::WatcherDir;
use super::reply::Ending;
use crate::client::{Client, HELD_WAIT};

/// The pauses before each new try after a failure that may pass. They outlast a server restart,
/// and a board file being rewritten by hand, by far; a server still failing after them is not
/// going to recover by itself.
const RETRY_PAUSES: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// Why the watcher gave up: the failure of its last request.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub(super) struct GaveUp(pub(super) String);

/// Asks the server for the input of session `sid` as `watcher`, until a reply ends the watcher.
pub(super) fn watch(
    client: &Client<'_>,
    sid: &str,
    watcher: &str,
    dir: &WatcherDir,
) -> Result<Ending, GaveUp> {
    let path = format!("sessions/{sid}/input");
    let wait = HELD_WAIT.as_secs();
    // Sent until a request gets through: the server takes a start of this watcher only once, and
    // never after a newer watcher replaced it.
    let start = json!({"watcher": watcher, "wait": wait, "start": true, "pid": process::id()});
    let follow_up = json!({"watcher": watcher, "wait": wait});
    let mut ask = start.to_string();
    let mut retries = 0;
    loop {
        dir.touch();
        match client.held_request(&path, &ask) {
            Ok(reply) => {
                retries = 0;
                ask = follow_up.to_string();
                if let Some(ending) = Ending::of(&reply) {
                    return Ok(ending);
                }
            }
            Err(failure) => {
                if failure.transient()
                    && let Some(&pause) = RETRY_PAUSES.get(retries)
                {
                    sleep(pause);
                    retries += 1;
                    continue;
                }
                let message = if retries == 0 {
                    failure.to_string()
                } else {
                    format!("{failure} (tried {} times)", retries + 1)
                };
                return Err(GaveUp(message));
            }
        }
    }
}
