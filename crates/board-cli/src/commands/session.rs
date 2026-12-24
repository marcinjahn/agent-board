//! The `session` command: creating a session's board and changing the session.

use std::process::ExitCode;

use board_core::id::is_valid_id;

use crate::client::Client;
use crate::commands::{Failure, current_session};
use crate::context::Context;
use crate::{json_io, registry};

const USAGE: &str = "usage: session-board session <session-id> [json]";

/// Creates the board of session `sid`, or sets the session's fields from `json`, which is read
/// from stdin when it is not given. The session is kept alive and, when it is new, registered
/// with the terminal it runs in.
///
/// # Errors
///
/// Fails with a usage message for an invalid session id, when the fields are not a JSON object,
/// and with the server's error when it rejects them.
pub fn run(ctx: &Context, sid: Option<String>, json: Option<String>) -> Result<ExitCode, Failure> {
    let Some(sid) = sid.filter(|sid| is_valid_id(sid)) else {
        return Err(Failure::new(USAGE));
    };
    let fields = json_io::object_argument(json)?;
    Client::new(ctx)
        .request("PATCH", &format!("sessions/{sid}"), Some(&fields))
        .map_err(|error| Failure::new(error.to_string()))?;
    current_session::keep_alive(ctx, &sid);
    if !registry::is_registered(ctx, &sid) {
        registry::register(ctx, &sid)?;
    }
    Ok(ExitCode::SUCCESS)
}
