//! The `start` command: making sure the board server answers.

use std::process::ExitCode;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;

/// Starts the board service unless a server answers, and prints the server's address. Where the
/// service is not started from here, it only checks that a server answers.
///
/// # Errors
///
/// Fails with the reason when no server answers and none can be started.
pub fn run(ctx: &Context) -> Result<ExitCode, Failure> {
    Client::new(ctx)
        .ensure_server()
        .map_err(|error| Failure::new(error.to_string()))?;
    println!("http://127.0.0.1:{}/", ctx.endpoint.port);
    Ok(ExitCode::SUCCESS)
}
