//! The `stats` command: summarising how input reached the sessions.

use std::process::ExitCode;

use board_core::id::is_valid_id;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;
use crate::json_io;

const USAGE: &str = "usage: session-board stats [session-id]";

/// Prints how fast the user's input reached the sessions and why watchers ended, for session
/// `sid` or for all sessions.
///
/// # Errors
///
/// Fails with a usage message for an invalid session id, and with the server's error when it
/// rejects the request.
pub fn run(ctx: &Context, sid: Option<String>) -> Result<ExitCode, Failure> {
    let path = match sid {
        Some(sid) if is_valid_id(&sid) => format!("stats?session={sid}"),
        Some(_) => return Err(Failure::new(USAGE)),
        None => "stats".to_owned(),
    };
    let stats = Client::new(ctx)
        .request("GET", &path, None)
        .map_err(|error| Failure::new(error.to_string()))?;
    json_io::print_pretty(&stats)?;
    Ok(ExitCode::SUCCESS)
}
