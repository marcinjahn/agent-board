//! The `item` command: adding an item to a board and changing it.

use std::process::ExitCode;

use board_core::id::is_valid_id;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;
use crate::{json_io, liveness};

const USAGE: &str = "usage: session-board item <session-id> <item-id> [json]";

/// Adds item `id` to the board of session `sid`, or sets its fields from `json`, which is read
/// from stdin when it is not given. The session is kept alive.
///
/// # Errors
///
/// Fails with a usage message for an invalid id, when the fields are not a JSON object, and with
/// the server's error when it rejects them.
pub fn run(
    ctx: &Context,
    sid: Option<String>,
    id: Option<String>,
    json: Option<String>,
) -> Result<ExitCode, Failure> {
    let (Some(sid), Some(id)) = (
        sid.filter(|sid| is_valid_id(sid)),
        id.filter(|id| is_valid_id(id)),
    ) else {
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
    liveness::keep_alive(ctx, &sid);
    Ok(ExitCode::SUCCESS)
}
