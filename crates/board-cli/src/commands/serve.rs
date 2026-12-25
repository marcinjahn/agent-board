//! The `serve` command: the board server, run in the foreground.

use std::env;
use std::process::ExitCode;

use board_core::config::port_from_lookup;

use crate::client::is_board_server;
use crate::commands::Failure;

/// Fails when a board server already answers on the configured port.
///
/// A port that is not valid is left for [`run`] to report.
///
/// # Errors
///
/// Returns the [`Failure`] that says where the server runs.
pub fn ensure_not_running() -> Result<(), Failure> {
    match port_from_lookup(|name| env::var(name).ok()) {
        Ok(port) if is_board_server(port) => Err(Failure::new(format!(
            "the board server already runs at http://127.0.0.1:{port}/"
        ))),
        _ => Ok(()),
    }
}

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
