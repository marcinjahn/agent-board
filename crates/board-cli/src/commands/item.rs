//! The `item` command: adding an item to a board and changing it.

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
    _json: Option<String>,
) -> Result<ExitCode, Failure> {
    Err(Failure::new("item is not ported yet"))
}
