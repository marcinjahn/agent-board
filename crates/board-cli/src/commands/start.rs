//! The `start` command: starting the board server unless it runs.

use std::process::ExitCode;

use crate::commands::Failure;
use crate::context::Context;

/// Not ported yet.
///
/// # Errors
///
/// Always fails.
pub fn run(_ctx: &Context) -> Result<ExitCode, Failure> {
    Err(Failure::new("start is not ported yet"))
}
