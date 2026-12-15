//! The `done` command: marking an action as done.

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
    _id: Option<String>,
    _note: Option<String>,
) -> Result<ExitCode, Failure> {
    Err(Failure::new("done is not ported yet"))
}
