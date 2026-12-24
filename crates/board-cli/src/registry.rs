//! The session registry kept in the state directory: one file per session that ties its board to
//! the terminal window the session runs in, which is how `toggle` finds the board of a window.

use std::path::PathBuf;

use board_core::state_directory::SESSIONS;

use crate::context::Context;

/// The directory of the registry files.
pub(crate) fn sessions_dir(ctx: &Context) -> PathBuf {
    ctx.endpoint.state_dir.join(SESSIONS)
}
