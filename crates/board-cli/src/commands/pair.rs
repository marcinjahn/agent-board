//! The `pair` command: a pairing code for a new device, made over the owner's channel. It never
//! starts the board server.

use std::process::ExitCode;

use serde::Deserialize;
use serde_json::json;

use crate::client::Client;
use crate::commands::Failure;
use crate::commands::running_server::{TIMEOUT, owners_failure, printable, read, span};
use crate::context::Context;

/// The answer of `POST /api/pairing-codes`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairingCode {
    code: String,
    expires_in_seconds: u64,
}

/// Prints a new pairing code, for a device that will be called `name` when one is given.
///
/// # Errors
///
/// Fails when the server does not run, does not take the command over the owner's channel, or
/// makes no code.
pub fn run(name: Option<&str>) -> Result<ExitCode, Failure> {
    let ctx = Context::from_env().map_err(|error| Failure::new(error.to_string()))?;
    let client = Client::of_owner(&ctx);
    let request = name.map_or_else(|| json!({}), |name| json!({"name": name}));
    let reply = client
        .post_without_starting("pairing-codes", &request.to_string(), TIMEOUT)
        .map_err(|error| owners_failure(&client, &error))?;
    let made: PairingCode = read(&reply)?;
    println!("pairing code: {}", printable(&made.code));
    println!(
        "it pairs one device, within {}",
        span(made.expires_in_seconds)
    );
    Ok(ExitCode::SUCCESS)
}
