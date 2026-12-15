//! Starting the board server when none answers.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::client::Client;
use crate::context::Context;

const START_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(200);
/// The server log keeps the runs of the server since it last reached this size, and the runs
/// before that in one previous generation.
const LOG_MAX_BYTES: u64 = 1024 * 1024;
const LOG_FILE: &str = "server.log";

/// No board server answered in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the board server did not start on port {port}")]
pub struct NotStarted {
    port: u16,
}

/// Makes sure a board server answers on the configured port, starting one through the
/// checkout's `bin/board-server` when none does.
///
/// # Errors
///
/// Returns [`NotStarted`] when no server answers within the start timeout. What the server last
/// wrote to its log, and what to do about it, has been printed to stderr by then.
pub fn ensure_server(ctx: &Context, client: &Client) -> Result<(), NotStarted> {
    let deadline = Instant::now() + START_TIMEOUT;
    if client.server_running() {
        return Ok(());
    }
    let endpoint = &ctx.endpoint;
    // A server that cannot be started is no different from one that never answers, and the
    // waiting below reports that with the log in hand.
    if let Err(error) = fs::create_dir_all(&endpoint.state_dir) {
        tracing::debug!(%error, "cannot create the state directory");
    }
    rotate_log(&endpoint.state_dir);
    if let Err(error) = spawn(ctx) {
        tracing::debug!(%error, "cannot start the board server");
    }
    while !client.server_running() {
        if Instant::now() >= deadline {
            let port = endpoint.port;
            let state_dir = endpoint.state_dir.display();
            eprintln!(
                "session-board: the board server did not start on port {port}: {}",
                last_log_line(&endpoint.state_dir.join(LOG_FILE))
            );
            eprintln!(
                "session-board: if the port is taken, or another board server on another port \
                 uses {state_dir}, set SESSION_BOARD_PORT for the sessions and the keybind alike"
            );
            return Err(NotStarted { port });
        }
        sleep(POLL_INTERVAL);
    }
    Ok(())
}

/// Moves a server log that has reached its size limit to the previous generation.
fn rotate_log(state_dir: &Path) {
    let log = state_dir.join(LOG_FILE);
    if fs::metadata(&log).is_ok_and(|log| log.is_file() && log.len() >= LOG_MAX_BYTES) {
        let mut previous = log.clone().into_os_string();
        previous.push(".1");
        if let Err(error) = fs::rename(&log, previous) {
            tracing::debug!(%error, "cannot rotate the server log");
        }
    }
}

/// Starts the server in a session of its own, so that it outlives the caller, through the
/// executable that does that. It returns once the server is on its way.
fn spawn(ctx: &Context) -> io::Result<()> {
    let endpoint = &ctx.endpoint;
    let log = open_log(&endpoint.state_dir.join(LOG_FILE))?;
    Command::new("setsid")
        .arg("-f")
        .arg(ctx.checkout.board_server())
        .env("SESSION_BOARD_STATE", &endpoint.state_dir)
        .env("SESSION_BOARD_PORT", endpoint.port.to_string())
        .stdin(Stdio::null())
        .stderr(log.try_clone()?)
        .stdout(log)
        .status()
        .map(drop)
}

fn open_log(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// The last line of the log, without its line break; empty when the log is empty or unreadable.
fn last_log_line(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_suffix('\n').unwrap_or(&text);
    text.rsplit('\n').next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn last_line_of(content: &[u8]) -> String {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOG_FILE);
        fs::write(&path, content).unwrap();
        last_log_line(&path)
    }

    #[test]
    fn the_last_line_is_what_tail_prints() {
        assert_eq!(last_line_of(b"a\nb\n"), "b");
        assert_eq!(last_line_of(b"a\nb"), "b");
        assert_eq!(last_line_of(b"a\n\n"), "");
        assert_eq!(last_line_of(b"only\n"), "only");
        assert_eq!(last_line_of(b""), "");
    }

    #[test]
    fn a_missing_log_has_no_last_line() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(last_log_line(&dir.path().join(LOG_FILE)), "");
    }

    #[test]
    fn a_log_is_rotated_at_the_size_limit_only() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join(LOG_FILE);
        let previous = dir.path().join("server.log.1");
        let limit = usize::try_from(LOG_MAX_BYTES).unwrap();

        fs::write(&log, vec![b'x'; limit - 1]).unwrap();
        rotate_log(dir.path());
        assert!(log.exists() && !previous.exists());

        fs::write(&previous, "older").unwrap();
        fs::write(&log, vec![b'x'; limit]).unwrap();
        rotate_log(dir.path());
        assert!(!log.exists());
        assert_eq!(fs::read(&previous).unwrap().len(), limit);
    }
}
