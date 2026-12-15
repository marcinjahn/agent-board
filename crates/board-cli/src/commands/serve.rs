//! The `serve` command: the board server, run in the foreground.

use std::process::ExitCode;

/// Runs the board server until it is stopped.
pub fn run() -> ExitCode {
    match crate::serve::run() {
        Ok(()) => ExitCode::SUCCESS,
        // The last line the server writes, which `session-board` shows when it did not start.
        Err(error) => {
            eprintln!("board-server: {error}");
            ExitCode::FAILURE
        }
    }
}
