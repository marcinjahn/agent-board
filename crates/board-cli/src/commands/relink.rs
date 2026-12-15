//! The `relink` command: the `SessionStart` hook.

use std::io;
use std::process::ExitCode;

use board_core::id::is_valid_id;

use crate::commands::Failure;
use crate::context::Context;
use crate::{hook_input, liveness, registry};

/// Ties the board of a resumed session, which keeps its id and its board but runs under new
/// processes, possibly in another window, to the terminal it runs in now. Sessions without a
/// board are left alone.
///
/// # Errors
///
/// Fails with the exit status of `jq` when the hook input is not a JSON object, and when the
/// session's registry file cannot be rewritten.
pub fn run(ctx: &Context) -> Result<ExitCode, Failure> {
    let sid = hook_input::read_session_id(io::stdin().lock())?;
    let Some(sid) = sid.filter(|sid| is_valid_id(sid)) else {
        return Ok(ExitCode::SUCCESS);
    };
    if registry::is_registered(ctx, &sid) {
        liveness::keep_alive(ctx, &sid);
        registry::relink(ctx, &sid)?;
    }
    Ok(ExitCode::SUCCESS)
}
