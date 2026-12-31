//! One function per route, each answering with the JSON value of its reply.

pub(crate) mod addresses;
pub(crate) mod board;
pub(crate) mod callers;
pub(crate) mod cleanup;
pub(crate) mod deploy;
pub(crate) mod deployment_waits;
pub(crate) mod deployments;
pub(crate) mod devices;
pub(crate) mod directories;
pub(crate) mod ending;
pub(crate) mod events;
pub(crate) mod hub_start;
pub(crate) mod images;
pub(crate) mod initiative;
pub(crate) mod items;
pub(crate) mod machine;
pub(crate) mod messages;
pub(crate) mod pause;
pub(crate) mod push;
pub(crate) mod qr;
pub(crate) mod registration;
pub(crate) mod resumed_start;
pub(crate) mod session_window;
pub(crate) mod sessions;
pub(crate) mod shutdown;
pub(crate) mod start;
pub(crate) mod task_changes;
pub(crate) mod usage;
pub(crate) mod waiting;

use board_core::board::{Board, Fields};
use board_core::store::BOARD_VERSION;
use serde_json::{Value, json};

use crate::error::Error;

/// The text under `key` of a request's body.
fn text<'a>(body: &'a Fields, key: &str) -> Result<&'a str, Error> {
    optional_text(body, key)?.ok_or_else(|| must_be_text(key))
}

/// The text under `key`, where `null` counts as none.
fn optional_text<'a>(body: &'a Fields, key: &str) -> Result<Option<&'a str>, Error> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(must_be_text(key)),
    }
}

fn must_be_text(key: &str) -> Error {
    Error::bad_request(format!("{key} must be a text"))
}

/// The board of a session that has none yet.
pub(crate) fn new_board() -> Board {
    Board::from_value(json!({
        "version": BOARD_VERSION,
        "session": {"archived": false},
        "items": {},
        "deliveries": {},
    }))
    .unwrap_or_else(|_| unreachable!("the value is a board"))
}
