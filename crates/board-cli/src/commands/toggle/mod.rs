//! The `toggle` command: opening or closing the board of the session in view.

pub mod browser;
pub mod layout;
pub mod umbriel;
pub mod view;

use std::process::ExitCode;

use crate::commands::Failure;
use crate::context::Context;

/// Not ported yet.
///
/// # Errors
///
/// Always fails.
pub fn run(_ctx: &Context) -> Result<ExitCode, Failure> {
    Err(Failure::new("toggle is not ported yet"))
}
