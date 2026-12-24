//! The `register` command: the `SessionStart` hook that reports a session to the board server.

use std::io;
use std::process::ExitCode;

use crate::context::Context;
use crate::hook_input::{current_dir, read_session};
use crate::liveness;
use crate::registration::{REPORT_TIMEOUT, send_registration};

/// Reports the session to a running board server, which links it to the session host it runs
/// under, if any, and starts the session's lifeline when it does.
///
/// A hook must not disturb its session: this prints nothing, never starts the board server and
/// exits successfully whatever goes wrong.
pub fn run() -> ExitCode {
    report();
    ExitCode::SUCCESS
}

/// The steps of [`run`], each of which gives up silently by returning `None`.
fn report() -> Option<()> {
    let session = read_session(io::stdin().lock(), current_dir)?;
    let host_pid = liveness::session_pid_on_host()?;
    let ctx = Context::from_env().ok()?;
    send_registration(&ctx, &session.sid, host_pid, &session.cwd, REPORT_TIMEOUT)
}
