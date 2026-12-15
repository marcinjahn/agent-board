//! The `show` command: printing a session's board.

use std::process::ExitCode;

use board_core::id::is_valid_id;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;
use crate::json_io;

const USAGE: &str = "usage: session-board show <session-id>";

/// Prints the board of session `sid` with what the user handed back, and so marks it as shown.
///
/// # Errors
///
/// Fails with a usage message for an invalid session id, and with the server's error when it
/// rejects the request.
pub fn run(ctx: &Context, sid: Option<String>) -> Result<ExitCode, Failure> {
    let Some(sid) = sid.filter(|sid| is_valid_id(sid)) else {
        return Err(Failure::new(USAGE));
    };
    let board = Client::new(ctx)
        .request("POST", &format!("sessions/{sid}/shown"), None)
        .map_err(|error| Failure::new(error.to_string()))?;
    json_io::print_pretty(&board)?;
    Ok(ExitCode::SUCCESS)
}
