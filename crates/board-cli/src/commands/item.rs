//! The `item` command: adding an item to a board and changing it.

use std::process::ExitCode;

use board_core::id::is_valid_id;
use serde_json::Value;

use crate::client::Client;
use crate::commands::{Failure, current_session};
use crate::context::Context;
use crate::json_io;

const USAGE: &str = "usage: session-board item <item-id> [json] [--session <SID>]";

/// Adds item `id` to the board of session `sid`, or sets its fields from `json`, which is read
/// from stdin when it is not given. `phase`, when given, is set as the field of that name. The
/// session is kept alive.
///
/// # Errors
///
/// Fails with a usage message for an invalid item id, when the fields are not a JSON object or
/// hold a `phase` besides the one given, and with the server's error when it rejects them.
pub fn run(
    ctx: &Context,
    sid: &str,
    id: Option<String>,
    json: Option<String>,
    phase: Option<String>,
) -> Result<ExitCode, Failure> {
    let Some(id) = id.filter(|id| is_valid_id(id)) else {
        return Err(Failure::new(USAGE));
    };
    let mut fields = json_io::object_argument(json)?;
    if let Some(phase) = phase {
        let replaced = fields.insert("phase".to_owned(), phase.into());
        if replaced.is_some() {
            return Err(Failure::new(
                r#"give the phase once, with --phase or as "phase" in the JSON"#,
            ));
        }
    }
    Client::new(ctx)
        .request(
            "PATCH",
            &format!("sessions/{sid}/items/{id}"),
            Some(&Value::Object(fields).to_string()),
        )
        .map_err(|error| Failure::new(error.to_string()))?;
    current_session::keep_alive(ctx, sid);
    Ok(ExitCode::SUCCESS)
}

/// Reads an argument that `item` ignores. Its own option is refused there, as
/// [`current_session::ignored_argument`] refuses `--session`: the phase would be dropped in silence.
///
/// # Errors
///
/// Fails for either option.
pub fn ignored_argument(value: &str) -> Result<String, &'static str> {
    if value == "--phase" || value.starts_with("--phase=") {
        Err("--phase goes before the arguments that are ignored")
    } else {
        current_session::ignored_argument(value)
    }
}
