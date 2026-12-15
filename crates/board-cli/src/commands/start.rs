//! The `start` command: starting the board server unless it runs.

use std::process::ExitCode;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;

/// Starts the board server unless it runs, and prints its address.
///
/// # Errors
///
/// Fails silently when the server does not start, as the reason has been printed already.
pub fn run(ctx: &Context) -> Result<ExitCode, Failure> {
    Client::new(ctx)
        .ensure_server()
        .map_err(|_| Failure::silent(1))?;
    println!("http://127.0.0.1:{}/", ctx.endpoint.port);
    Ok(ExitCode::SUCCESS)
}
