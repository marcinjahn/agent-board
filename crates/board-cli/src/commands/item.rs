//! The `item` command: adding an item to a board and changing it.

use std::process::ExitCode;

use board_core::board::Fields;
use board_core::id::is_valid_id;
use clap::Args;
use serde_json::Value;

use crate::client::Client;
use crate::commands::{Failure, current_session};
use crate::context::Context;
use crate::json_io;

const USAGE: &str = "usage: agent-board item <item-id> [json] [--session <SID>]";

/// The fields of an item that have an option of their own.
#[derive(Debug, Default, PartialEq, Eq, Args)]
pub struct FieldOptions {
    /// The phase of the session's initiative the item belongs to
    #[arg(long, value_name = "ID")]
    pub phase: Option<String>,
    /// The task of that phase the item stands for
    #[arg(long, value_name = "ID")]
    pub task: Option<String>,
    /// Offer the pull request to the deploy queue
    #[arg(long, conflicts_with = "no_deploy_ready")]
    pub deploy_ready: bool,
    /// Take the offer back
    #[arg(long)]
    pub no_deploy_ready: bool,
}

impl FieldOptions {
    /// Whether the pull request is offered, `None` when neither option says.
    fn offer(&self) -> Option<bool> {
        (self.deploy_ready || self.no_deploy_ready).then_some(self.deploy_ready)
    }
}

/// Adds item `id` to the board of session `sid`, or sets its fields from `json`, and those that
/// `options` gives. Without `json` the fields are read from stdin, unless an option says whether
/// the pull request is offered, which is a whole change by itself. The session is kept alive.
///
/// # Errors
///
/// Fails with a usage message for an invalid item id, for a task without a phase, when the fields
/// are not a JSON object or hold one that an option gives too, and with the server's error when it
/// rejects them.
pub fn run(
    ctx: &Context,
    sid: &str,
    id: Option<String>,
    json: Option<String>,
    options: FieldOptions,
) -> Result<ExitCode, Failure> {
    let Some(id) = id.filter(|id| is_valid_id(id)) else {
        return Err(Failure::new(USAGE));
    };
    if options.task.is_some() && options.phase.is_none() {
        return Err(Failure::new(
            "--task goes with --phase, which names the phase the task is of",
        ));
    }
    let offer = options.offer();
    let mut fields = if json.is_none() && offer.is_some() {
        Fields::new()
    } else {
        json_io::object_argument(json)?
    };
    set_from_option(&mut fields, "phase", "--phase", options.phase)?;
    set_from_option(&mut fields, "task", "--task", options.task)?;
    set_from_option(&mut fields, "deployReady", "--deploy-ready", offer)?;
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

/// Sets the field `name` to the value that `option` gives, when it is given.
fn set_from_option(
    fields: &mut Fields,
    name: &str,
    option: &str,
    value: Option<impl Into<Value>>,
) -> Result<(), Failure> {
    let Some(value) = value else {
        return Ok(());
    };
    match fields.insert(name.to_owned(), value.into()) {
        None => Ok(()),
        Some(_) => Err(Failure::new(format!(
            r#"give the {name} once, with {option} or as "{name}" in the JSON"#
        ))),
    }
}

/// Reads an argument that `item` ignores. Its own options are refused there, as
/// [`current_session::ignored_argument`] refuses `--session`: they would be dropped in silence.
///
/// # Errors
///
/// Fails for any of these options.
pub fn ignored_argument(value: &str) -> Result<String, &'static str> {
    if is_option(value, "--phase") {
        Err("--phase goes before the arguments that are ignored")
    } else if is_option(value, "--task") {
        Err("--task goes before the arguments that are ignored")
    } else if is_option(value, "--deploy-ready") {
        Err("--deploy-ready goes before the arguments that are ignored")
    } else if is_option(value, "--no-deploy-ready") {
        Err("--no-deploy-ready goes before the arguments that are ignored")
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
