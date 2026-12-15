//! The `lifeline` command: the keep-alive process of a session.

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
    _pid: Option<String>,
) -> Result<ExitCode, Failure> {
    Err(Failure::new("lifeline is not ported yet"))
}
