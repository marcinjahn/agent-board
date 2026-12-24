//! The `item` command: adding an item to a board and changing it.

use std::process::ExitCode;

use board_core::id::is_valid_id;

use crate::client::Client;
use crate::commands::{Failure, current_session};
use crate::context::Context;
use crate::json_io;

const USAGE: &str = "usage: session-board item <item-id> [json] [--session <SID>]";

/// Adds item `id` to the board of session `sid`, or sets its fields from `json`, which is read
/// from stdin when it is not given. The session is kept alive.
///
/// # Errors
///
/// Fails with a usage message for an invalid item id, when the fields are not a JSON object, and with
/// the server's error when it rejects them.
pub fn run(
    ctx: &Context,
    sid: &str,
    id: Option<String>,
    json: Option<String>,
) -> Result<ExitCode, Failure> {
    let Some(id) = id.filter(|id| is_valid_id(id)) else {
        return Err(Failure::new(USAGE));
    };
    let fields = json_io::object_argument(json)?;
    Client::new(ctx)
        .request(
            "PATCH",
            &format!("sessions/{sid}/items/{id}"),
            Some(&fields),
        )
        .map_err(|error| Failure::new(error.to_string()))?;
    current_session::keep_alive(ctx, sid);
    Ok(ExitCode::SUCCESS)
}
