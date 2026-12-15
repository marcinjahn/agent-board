//! The `done` command: marking an action as done.

use std::process::ExitCode;

use board_core::id::is_valid_id;
use serde_json::json;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;

const USAGE: &str = "usage: session-board done <session-id> <item-id> [note]";

/// Hands action `id` on the board of session `sid` back as done, as the user's tick on the page
/// does, for an agent that did the task and need not be the session of the board. That session
/// checks the action and closes it.
///
/// # Errors
///
/// Fails with a usage message for an invalid id, and with the server's error when it rejects the
/// request.
pub fn run(
    ctx: &Context,
    sid: Option<String>,
    id: Option<String>,
    note: Option<String>,
) -> Result<ExitCode, Failure> {
    let (Some(sid), Some(id)) = (
        sid.filter(|sid| is_valid_id(sid)),
        id.filter(|id| is_valid_id(id)),
    ) else {
        return Err(Failure::new(USAGE));
    };
    let body = json!({ "note": note.unwrap_or_default() }).to_string();
    Client::new(ctx)
        .request(
            "POST",
            &format!("sessions/{sid}/items/{id}/done"),
            Some(&body),
        )
        .map_err(|error| Failure::new(error.to_string()))?;
    println!("{id} is marked done on the board; its session checks it and closes it");
    Ok(ExitCode::SUCCESS)
}
