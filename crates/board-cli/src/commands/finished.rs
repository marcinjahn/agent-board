//! The `finished` command: saying that the session's work is complete.

use std::process::ExitCode;

use serde_json::json;

use crate::client::Client;
use crate::commands::{Failure, current_session, server_failure};
use crate::context::Context;

const USAGE: &str = "usage: agent-board finished [<one line>] [--session <SID>]
quote the line, so that it is one argument";

/// Tells the board that the work of session `sid` is complete, with the line `note` if one is
/// given. The board keeps it until the session's next turn begins.
///
/// # Errors
///
/// Fails with a usage message for `extra` arguments, and with the server's error when it rejects
/// the request, as it does for a session without a board.
pub fn run(
    ctx: &Context,
    sid: &str,
    note: Option<&str>,
    extra: &[String],
) -> Result<ExitCode, Failure> {
    if !extra.is_empty() {
        return Err(Failure::new(USAGE));
    }
    let note = note.filter(|note| !note.is_empty());
    let body = json!({ "note": note }).to_string();
    Client::of_session(ctx)
        .request("POST", &format!("sessions/{sid}/finished"), Some(&body))
        .map_err(|error| server_failure(&error))?;
    current_session::keep_alive(ctx, sid);
    println!("the board has the work of this session as finished, until its next turn");
    Ok(ExitCode::SUCCESS)
}
