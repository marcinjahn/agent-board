//! The `stop` command: stopping the board server.

use std::process::ExitCode;

use crate::commands::Failure;
use crate::context::Context;

/// Not ported yet.
///
/// # Errors
///
/// Always fails.
pub fn run(_ctx: &Context) -> Result<ExitCode, Failure> {
    Err(Failure::new("stop is not ported yet"))
}
