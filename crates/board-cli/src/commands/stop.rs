//! The `stop` command: stopping the board server.

use std::process::ExitCode;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;

/// Stops the board server, if one runs.
///
/// # Errors
///
/// Fails with the exit status `curl` would have given when the server does not accept the request.
pub fn run(ctx: &Context) -> Result<ExitCode, Failure> {
    let client = Client::new(ctx);
    if client.server_running() {
        client
            .shutdown()
            .map_err(|error| Failure::with_code(error.to_string(), error.curl_exit()))?;
    }
    Ok(ExitCode::SUCCESS)
}
