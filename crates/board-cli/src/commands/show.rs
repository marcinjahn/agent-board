//! The `show` command: printing a session's board.

use std::process::ExitCode;

use crate::commands::Failure;
use crate::context::Context;

/// Not ported yet.
///
/// # Errors
///
/// Always fails.
pub fn run(_ctx: &Context, _sid: Option<String>) -> Result<ExitCode, Failure> {
    Err(Failure::new("show is not ported yet"))
}
