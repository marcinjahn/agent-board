//! The `item` command: adding an item to a board and changing it.

use std::process::ExitCode;

use board_core::id::is_valid_id;
use serde_json::{Map, Value};

use crate::client::Client;
use crate::commands::{Failure, current_session};
use crate::context::Context;
use crate::json_io;

const USAGE: &str = "usage: agent-board item <item-id> [json] [--session <SID>]";

/// Adds item `id` to the board of session `sid`, or sets its fields from `json`, which is read
/// from stdin when it is not given. `phase` and `task`, when given, are set as the fields of those
/// names; `task` is only taken together with `phase`. The session is kept alive.
///
/// # Errors
///
/// Fails with a usage message for an invalid item id, for a `task` without a `phase`, when the
/// fields are not a JSON object or hold a `phase` or `task` besides the one given, and with the
/// server's error when it rejects them.
pub fn run(
    ctx: &Context,
    sid: &str,
    id: Option<String>,
    json: Option<String>,
    phase: Option<String>,
    task: Option<String>,
) -> Result<ExitCode, Failure> {
    let Some(id) = id.filter(|id| is_valid_id(id)) else {
        return Err(Failure::new(USAGE));
    };
    if task.is_some() && phase.is_none() {
        return Err(Failure::new(
            "--task goes with --phase, which names the phase the task is of",
        ));
    }
    let mut fields = json_io::object_argument(json)?;
    set_from_option(&mut fields, "phase", phase)?;
    set_from_option(&mut fields, "task", task)?;
    Client::of_session(ctx)
        .request(
            "PATCH",
            &format!("sessions/{sid}/items/{id}"),
            Some(&Value::Object(fields).to_string()),
        )
        .map_err(|error| Failure::new(error.to_string()))?;
    current_session::keep_alive(ctx, sid);
    Ok(ExitCode::SUCCESS)
}

/// Sets the field `name` to the value of the option of that name, when the option is given.
fn set_from_option(
    fields: &mut Map<String, Value>,
    name: &str,
    value: Option<String>,
) -> Result<(), Failure> {
    let Some(value) = value else {
        return Ok(());
    };
    match fields.insert(name.to_owned(), value.into()) {
        None => Ok(()),
        Some(_) => Err(Failure::new(format!(
            r#"give the {name} once, with --{name} or as "{name}" in the JSON"#
        ))),
    }
}

/// Reads an argument that `item` ignores. Its own options are refused there, as
/// [`current_session::ignored_argument`] refuses `--session`: their values would be dropped in
/// silence.
///
/// # Errors
///
/// Fails for any of these options.
pub fn ignored_argument(value: &str) -> Result<String, &'static str> {
    if is_option(value, "--phase") {
        Err("--phase goes before the arguments that are ignored")
    } else if is_option(value, "--task") {
        Err("--task goes before the arguments that are ignored")
    } else {
        current_session::ignored_argument(value)
    }
}

/// Whether `value` is `option`, with or without a value attached by `=`.
fn is_option(value: &str, option: &str) -> bool {
    value
        .strip_prefix(option)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
}
