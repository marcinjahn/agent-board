//! The `devices` command: the paired devices, listed and revoked over the owner's channel. It never
//! starts the board server.

use std::process::ExitCode;

use clap::Subcommand;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde_json::json;

use crate::client::Client;
use crate::commands::running_server::{TIMEOUT, local_time, owners_failure, printable, read};
use crate::commands::{Failure, help};
use crate::context::Context;

const NO_DEVICE: &str = "no device is paired";

/// What `agent-board devices` is asked to do besides listing.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Verb {
    /// End the pairing of a device
    #[command(after_help = help::DEVICES_REVOKE_AFTER_HELP)]
    Revoke {
        /// The device's name, as `agent-board devices` prints it
        #[arg(allow_hyphen_values = true)]
        name: String,
    },
}

/// The answer of `GET /api/devices`.
#[derive(Deserialize)]
struct Paired {
    devices: Vec<Device>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    name: String,
    paired_on: String,
    last_use: Option<String>,
}

/// The answer of `POST /api/devices/revoke`.
#[derive(Deserialize)]
struct Revoked {
    name: String,
}

/// Lists the paired devices, or runs `verb`.
///
/// # Errors
///
/// Fails when the server does not run, does not take the command over the owner's channel, or
/// refuses the request.
pub fn run(verb: Option<Verb>) -> Result<ExitCode, Failure> {
    let ctx = Context::from_env().map_err(|error| Failure::new(error.to_string()))?;
    let client = Client::of_owner(&ctx);
    match verb {
        None => list(&client)?,
        Some(Verb::Revoke { name }) => revoke(&client, &name)?,
    }
    Ok(ExitCode::SUCCESS)
}

fn list(client: &Client) -> Result<(), Failure> {
    let reply = client
        .get_without_starting("devices", TIMEOUT)
        .map_err(|error| owners_failure(client, &error))?;
    let Paired { devices } = read(&reply)?;
    if devices.is_empty() {
        println!("{NO_DEVICE}");
    }
    let zone = TimeZone::system();
    for device in &devices {
        println!("{}", device_line(device, &zone));
    }
    Ok(())
}

fn revoke(client: &Client, name: &str) -> Result<(), Failure> {
    let reply = client
        .post_without_starting(
            "devices/revoke",
            &json!({"name": name}).to_string(),
            TIMEOUT,
        )
        .map_err(|error| owners_failure(client, &error))?;
    let revoked: Revoked = read(&reply)?;
    println!("revoked: {}", printable(&revoked.name));
    Ok(())
}

fn device_line(device: &Device, zone: &TimeZone) -> String {
    let last_use = device
        .last_use
        .as_deref()
        .map_or_else(|| "never".to_owned(), |time| local_time(time, zone));
    format!(
        "{}  paired: {}  last use: {last_use}",
        printable(&device.name),
        printable(&device.paired_on)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, last_use: Option<&str>) -> Device {
        Device {
            name: name.to_owned(),
            paired_on: "2026-07-14".to_owned(),
            last_use: last_use.map(str::to_owned),
        }
    }

    #[test]
    fn a_paired_device_is_one_line_with_its_last_use_in_local_time() {
        let zone = TimeZone::fixed(jiff::tz::offset(2));

        assert_eq!(
            device_line(&device("Phone", Some("2026-07-15T10:20:30Z")), &zone),
            "Phone  paired: 2026-07-14  last use: 2026-07-15 12:20"
        );
        assert_eq!(
            device_line(&device("Phone", None), &zone),
            "Phone  paired: 2026-07-14  last use: never"
        );
    }

    #[test]
    fn the_line_of_a_paired_device_has_no_control_characters() {
        let line = device_line(&device("a\u{1b}[2Jb\nc", Some("\u{7}now")), &TimeZone::UTC);

        assert_eq!(line, "a [2Jb c  paired: 2026-07-14  last use:  now");
    }
}
