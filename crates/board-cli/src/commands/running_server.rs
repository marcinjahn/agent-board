//! What the commands share that ask a board server which is already running, and never start one.
//! What they print of its answer is made to be shared.

use std::env;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;

use crate::client::{Client, RequestError};
use crate::commands::Failure;

pub(super) const TIMEOUT: Duration = Duration::from_secs(10);

const OLDER_SERVER: &str = "the board server is older than this command: update the board";
const NO_OWNERS_CHANNEL: &str = "the board server does not take this command over the owner's \
                                 channel: update the board server or restart it";
const NOT_RUNNING: &str = "the board server is not running, and this command does not start it";

/// The answer of the server to `GET /api/<path>`.
pub(super) fn get<T: DeserializeOwned>(client: &Client, path: &str) -> Result<T, Failure> {
    let reply = client
        .get_without_starting(path, TIMEOUT)
        .map_err(|error| failure(client, &error))?;
    read(&reply)
}

/// Why a request that started no server failed.
pub(super) fn failure(client: &Client, error: &RequestError) -> Failure {
    if error.is_unknown_route() {
        Failure::new(OLDER_SERVER)
    } else if matches!(error, RequestError::NoAnswer(_)) && !client.server_running() {
        Failure::new(NOT_RUNNING)
    } else {
        Failure::new(shareable(&error.to_string()))
    }
}

/// Why a request that only the owner's channel answers failed. A server without the channel is asked
/// over the port, where such a request lacks a credential.
pub(super) fn owners_failure(client: &Client, error: &RequestError) -> Failure {
    if error.is_unknown_route() || matches!(error, RequestError::Rejected { status: 401, .. }) {
        Failure::new(NO_OWNERS_CHANNEL)
    } else {
        failure(client, error)
    }
}

pub(super) fn read<T: DeserializeOwned>(reply: &str) -> Result<T, Failure> {
    serde_json::from_str(reply).map_err(|_| unreadable())
}

pub(super) fn unreadable() -> Failure {
    Failure::new("the board server gave an answer this command cannot read")
}

/// A control character, which could be taken for the end of the line or steer the terminal,
/// becomes a space.
pub(super) fn printable(text: &str) -> String {
    text.replace(char::is_control, " ")
}

/// A sentence of the server as it can be shared: a file it names under the home directory would
/// otherwise tell the user's name.
pub(super) fn shareable(text: &str) -> String {
    let text = match env::var("HOME") {
        Ok(home) if home.len() > 1 => text.replace(&home, "~"),
        _ => text.to_owned(),
    };
    printable(&text)
}

/// `time` in the time zone `zone`, to the minute.
pub(super) fn local_time(time: &str, zone: &TimeZone) -> String {
    time.parse::<Timestamp>().map_or_else(
        |_| printable(time),
        |time| {
            time.to_zoned_datetime(zone.clone())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}

/// A length of time in its largest whole unit.
pub(super) fn span(seconds: u64) -> String {
    match seconds {
        0..60 => counted(seconds, "second"),
        60..3600 => counted(seconds / 60, "minute"),
        3600..86400 => counted(seconds / 3600, "hour"),
        _ => counted(seconds / 86400, "day"),
    }
}

pub(super) fn counted(count: u64, unit: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural}")
}
