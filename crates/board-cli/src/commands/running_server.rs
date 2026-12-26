//! What the commands share that ask a board server which is already running, and never start one.
//! What they print of its answer is made to be shared.

use std::env;
use std::time::Duration;

use serde::de::DeserializeOwned;

use crate::client::{Client, RequestError};
use crate::commands::Failure;

pub(super) const TIMEOUT: Duration = Duration::from_secs(10);

const OLDER_SERVER: &str = "the board server is older than this command: update the board";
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
