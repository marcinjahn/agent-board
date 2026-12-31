//! The `initiative` command: naming the initiative directory of a session, or taking it back.

use std::ffi::OsString;
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::client::Client;
use crate::commands::{Failure, current_session, server_failure};
use crate::context::Context;

const USAGE: &str = "usage: agent-board initiative <absolute directory> | --none [--session <SID>]";
/// Given in place of the directory to take it back.
const NONE: &str = "--none";

/// Names `directory` as the initiative directory of session `sid`, or takes it back when
/// `--none` is given in its place. The server alone looks at the directory, so it is sent as
/// given: a session in a cage sees other files than the server does.
///
/// # Errors
///
/// Fails with a usage message for a directory that is empty or not UTF-8 and for
/// `extra` arguments, and with the server's error when it rejects the request.
pub fn run(
    ctx: &Context,
    sid: &str,
    directory: OsString,
    extra: &[OsString],
) -> Result<ExitCode, Failure> {
    let directory = directory
        .into_string()
        .ok()
        .filter(|directory| !directory.is_empty());
    let (Some(directory), []) = (directory, extra) else {
        return Err(Failure::new(USAGE));
    };
    let directory = match directory.as_str() {
        NONE => Value::Null,
        path => Value::from(path),
    };
    let body = json!({ "directory": directory }).to_string();
    Client::of_session(ctx)
        .request("POST", &format!("sessions/{sid}/initiative"), Some(&body))
        .map_err(|error| server_failure(&error))?;
    current_session::keep_alive(ctx, sid);
    Ok(ExitCode::SUCCESS)
}
