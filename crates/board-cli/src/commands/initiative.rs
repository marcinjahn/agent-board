//! The `initiative` command: naming the initiative directory of a session, or taking it back.

use std::ffi::OsString;
use std::process::ExitCode;

use board_core::id::is_valid_id;
use serde_json::{Value, json};

use crate::client::{Client, RequestError};
use crate::commands::Failure;
use crate::context::Context;
use crate::liveness;

const USAGE: &str = "usage: session-board initiative <session-id> <absolute directory> | --none";
/// Given in place of the directory to take it back.
const NONE: &str = "--none";
const OLDER_SERVER: &str = "the board server is older than this command and has to be restarted";

/// Names `directory` as the initiative directory of session `sid`, or takes it back when
/// `--none` is given in its place. The server alone looks at the directory, so it is sent as
/// given: a session in a cage sees other files than the server does.
///
/// # Errors
///
/// Fails with a usage message for an invalid session id, a directory that is missing or not
/// UTF-8, and `extra` arguments, and with the server's error when it rejects the request.
pub fn run(
    ctx: &Context,
    sid: Option<String>,
    directory: Option<OsString>,
    extra: &[OsString],
) -> Result<ExitCode, Failure> {
    // `--none` is an id as far as the rule goes, but here it is a flag out of its place.
    let sid = sid.filter(|sid| is_valid_id(sid) && sid != NONE);
    let directory = directory.and_then(|directory| directory.into_string().ok());
    let (Some(sid), Some(directory), []) = (sid, directory, extra) else {
        return Err(Failure::new(USAGE));
    };
    let directory = match directory.as_str() {
        NONE => Value::Null,
        path => Value::from(path),
    };
    let body = json!({ "directory": directory }).to_string();
    Client::new(ctx)
        .request("POST", &format!("sessions/{sid}/initiative"), Some(&body))
        .map_err(|error| failure(&error))?;
    liveness::keep_alive(ctx, &sid);
    Ok(ExitCode::SUCCESS)
}

fn failure(error: &RequestError) -> Failure {
    if error.is_unknown_route() {
        Failure::new(OLDER_SERVER)
    } else {
        Failure::new(error.to_string())
    }
}
