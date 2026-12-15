//! The `ended` command: the `SessionEnd` hook.

use std::process::ExitCode;

use crate::commands::Failure;
use crate::context::Context;

/// Not ported yet.
///
/// # Errors
///
/// Always fails.
pub fn run(_ctx: &Context) -> Result<ExitCode, Failure> {
    Err(Failure::new("ended is not ported yet"))
}
