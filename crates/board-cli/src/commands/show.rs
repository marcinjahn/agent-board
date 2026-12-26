//! The `show` command: printing a session's board.

use std::process::ExitCode;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;
use crate::json_io;

/// Prints the board of session `sid` with what the user handed back.
///
/// # Errors
///
/// Fails with the server's error when it rejects the request.
pub fn run(ctx: &Context, sid: &str) -> Result<ExitCode, Failure> {
    let board = Client::of_session(ctx)
        .request("GET", &format!("sessions/{sid}"), None)
        .map_err(|error| Failure::new(error.to_string()))?;
    json_io::print_pretty(&board)?;
    Ok(ExitCode::SUCCESS)
}
