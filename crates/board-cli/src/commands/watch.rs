//! The `watch` command: waiting for what the user hands back.

use std::process::ExitCode;

use crate::commands::Failure;
use crate::context::Context;

/// Not ported yet.
///
/// # Errors
///
/// Always fails.
pub fn run(_ctx: &Context, _sid: Option<String>) -> Result<ExitCode, Failure> {
    Err(Failure::new("watch is not ported yet"))
}
