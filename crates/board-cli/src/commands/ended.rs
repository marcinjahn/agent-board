//! The `ended` command: the `SessionEnd` hook.

use std::fs;
use std::io;
use std::process::ExitCode;

use board_core::id::is_valid_id;
use board_core::store::Store;

use crate::commands::Failure;
use crate::context::Context;
use crate::hook_input;

/// Takes the session of the hook off the board's tabs by removing its lifeline file, which ends
/// the process that holds it. The session id stays with the conversation, so a session that ended
/// may come back.
///
/// # Errors
///
/// Fails when the hook input is not JSON, or is JSON other than an object.
pub fn run(ctx: &Context) -> Result<ExitCode, Failure> {
    let sid = hook_input::read_session_id(io::stdin().lock())?;
    if let Some(sid) = sid.filter(|sid| is_valid_id(sid)) {
        let _ = fs::remove_file(Store::new(&ctx.endpoint.state_dir).lifeline_file(&sid));
    }
    Ok(ExitCode::SUCCESS)
}
