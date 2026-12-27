//! The `push` command: the devices subscribed to push notifications, seen and managed from the
//! board's own computer.
//!
//! Its output is made to be shared, so it names no key and no more of a push address than the
//! service's host. Only `list` shows the address a device has the board at. No verb starts the
//! board server.

use std::process::ExitCode;
use std::time::Duration;

use board_server::MAX_PUSH_SUBSCRIPTIONS;
use clap::Subcommand;
use serde::Deserialize;
use serde_json::json;

use crate::client::Client;
use crate::commands::running_server::{self, TIMEOUT, failure, printable, read, shareable};
use crate::commands::{Failure, help};
use crate::context::Context;

/// The server answers a test once every send has ended, and each may take 10 seconds.
const TEST_TIMEOUT: Duration = Duration::from_secs(60);

const NO_DEVICE: &str = "no device is subscribed";

/// What `agent-board push` is asked to do.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Verb {
    /// List the subscribed devices, with the address each has the board at
    #[command(after_help = help::PUSH_LIST_AFTER_HELP)]
    List,
    /// End the subscription of a device
    #[command(after_help = help::PUSH_REMOVE_AFTER_HELP)]
    Remove {
        /// The subscription's id, as list and status print it
        #[arg(allow_hyphen_values = true)]
        id: String,
    },
    /// Send the test notification to one subscribed device, or to every one
    Test {
        /// The subscription's id; every subscription when left out
        #[arg(allow_hyphen_values = true)]
        id: Option<String>,
    },
    /// Say whether devices can be notified, and why not, for sharing as it is
    Status,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Host {
    on: bool,
    reason: Option<String>,
    cannot_send_reason: Option<String>,
    presence: Option<String>,
    signal: Option<String>,
    away_after_seconds: u64,
    /// `None` when the server cannot read them.
    subscriptions: Option<Vec<Device>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    service: String,
    browser: String,
    origin: String,
    needs_you: bool,
    turn_ended: bool,
    reports: bool,
    last_send: Option<LastSend>,
}

#[derive(Deserialize)]
struct LastSend {
    at: String,
    result: String,
}

#[derive(Deserialize)]
struct Removed {
    id: String,
}

#[derive(Deserialize)]
struct Tested {
    results: Vec<TestResult>,
}

#[derive(Deserialize)]
struct TestResult {
    id: String,
    accepted: bool,
    result: String,
}

/// Runs one verb.
///
/// # Errors
///
/// Fails when the server does not run, is older than the command or refuses the request, and when
/// a test finds no device to send to. A test that no push service accepted ends with status 1.
pub fn run(verb: Verb) -> Result<ExitCode, Failure> {
    let ctx = Context::from_env().map_err(|error| Failure::new(error.to_string()))?;
    let client = Client::of_owner(&ctx);
    match verb {
        Verb::List => list(&host(&client)?)?,
        Verb::Status => status(&host(&client)?),
        Verb::Remove { id } => remove(&client, &id)?,
        Verb::Test { id } => return test(&client, id.as_deref()),
    }
    Ok(ExitCode::SUCCESS)
}

fn host(client: &Client) -> Result<Host, Failure> {
    running_server::get(client, "push/host")
}

fn list(host: &Host) -> Result<(), Failure> {
    let Some(subscriptions) = &host.subscriptions else {
        let why = host.reason.as_deref().map_or_default(shareable);
        return Err(Failure::new(format!(
            "the subscriptions cannot be read: {why}"
        )));
    };
    if subscriptions.is_empty() {
        println!("{NO_DEVICE}");
    }
    for device in subscriptions {
        println!(
            "{}  origin: {}",
            device_line(device),
            printable(&device.origin)
        );
    }
    Ok(())
}

fn status(host: &Host) {
    let reason = |reason: &Option<String>| reason.as_deref().map(shareable);
    match (
        host.on,
        reason(&host.reason),
        reason(&host.cannot_send_reason),
    ) {
        (true, _, None) => println!("push notifications: on"),
        (true, _, Some(why)) => println!("push notifications: on, but none can be sent: {why}"),
        (false, why, _) => println!("push notifications: off: {}", why.unwrap_or_default()),
    }
    if host.on {
        match &host.signal {
            Some(signal) => println!("presence signal: {}", printable(signal)),
            None => println!("presence signal: none, so you count as away"),
        }
        let presence = host.presence.as_deref().unwrap_or("away");
        println!("you are: {}", printable(presence));
    } else {
        println!("presence: not watched while push notifications are off");
    }
    println!("away after: {} s without input", host.away_after_seconds);
    let Some(subscriptions) = &host.subscriptions else {
        println!("subscriptions: cannot be read");
        return;
    };
    println!(
        "subscriptions: {} of {MAX_PUSH_SUBSCRIPTIONS}",
        subscriptions.len()
    );
    for device in subscriptions {
        println!("{}", device_line(device));
    }
}

fn remove(client: &Client, id: &str) -> Result<(), Failure> {
    let body = json!({"id": id}).to_string();
    let reply = client
        .post_without_starting("push/subscriptions/remove", &body, TIMEOUT)
        .map_err(|error| failure(client, &error))?;
    let removed: Removed = read(&reply)?;
    println!(
        "removed {}\nA device whose switch is still on subscribes again when it next opens the board.",
        printable(&removed.id)
    );
    Ok(())
}

fn test(client: &Client, id: Option<&str>) -> Result<ExitCode, Failure> {
    let body = id.map_or_else(|| json!({}), |id| json!({"id": id}));
    let reply = client
        .post_without_starting("push/test", &body.to_string(), TEST_TIMEOUT)
        .map_err(|error| failure(client, &error))?;
    let results = read::<Tested>(&reply)?.results;
    if results.is_empty() {
        return Err(Failure::new(NO_DEVICE));
    }
    for each in &results {
        println!("{}: {}", printable(&each.id), shareable(&each.result));
    }
    Ok(if results.iter().any(|each| each.accepted) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Everything `list` and `status` both show of a subscription.
fn device_line(device: &Device) -> String {
    let switch = |on| if on { "on" } else { "off" };
    let last_send = device.last_send.as_ref().map_or_else(
        || "none since the server started".to_owned(),
        |last| format!("{} {}", last.at, shareable(&last.result)),
    );
    [
        printable(&device.id),
        printable(&device.service),
        printable(&device.browser),
        format!("needs you: {}", switch(device.needs_you)),
        format!("turn ended: {}", switch(device.turn_ended)),
        format!("reports: {}", switch(device.reports)),
        format!("last send: {}", printable(&last_send)),
    ]
    .join("  ")
}
