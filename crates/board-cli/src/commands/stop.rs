//! The `stop` command: stopping the board server.

use std::process::ExitCode;

use crate::client::Client;
use crate::commands::Failure;
use crate::context::Context;
use crate::service::ServerControl;

/// Stops the board service, or the board server somebody runs by hand for this endpoint, if one
/// runs.
///
/// # Errors
///
/// Fails when the service cannot be stopped, inside a cage, which cannot stop it, and, for a
/// server run by hand, with the exit status `curl` would have given when the server does not
/// accept the request.
pub fn run(ctx: &Context) -> Result<ExitCode, Failure> {
    match &ctx.control {
        ServerControl::Unit(service) => {
            ctx.systemctl.stop(service).map_err(|error| {
                Failure::new(format!("cannot stop the board service {service}: {error}"))
            })?;
        }
        ServerControl::Cage(service) => {
            return Err(Failure::new(format!(
                "stop runs on the host, not inside a cage: the board server is the systemd user \
                 service {service}; run `systemctl --user stop {service}` on the host"
            )));
        }
        ServerControl::Manual => {
            let client = Client::new(ctx);
            if client.server_running() {
                client
                    .shutdown()
                    .map_err(|error| Failure::with_code(error.to_string(), error.curl_exit()))?;
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
