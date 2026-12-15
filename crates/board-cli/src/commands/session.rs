//! The `session` command: creating a session's board and changing the session.

use std::process::ExitCode;

use crate::commands::Failure;
use crate::context::Context;

/// Not ported yet.
///
/// # Errors
///
/// Always fails.
pub fn run(
    _ctx: &Context,
    _sid: Option<String>,
    _json: Option<String>,
) -> Result<ExitCode, Failure> {
    Err(Failure::new("session is not ported yet"))
}
