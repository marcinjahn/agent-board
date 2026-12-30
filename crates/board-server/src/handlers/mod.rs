//! One function per route, each answering with the JSON value of its reply.

pub(crate) mod addresses;
pub(crate) mod board;
pub(crate) mod callers;
pub(crate) mod cleanup;
pub(crate) mod deploy;
pub(crate) mod deployments;
pub(crate) mod devices;
pub(crate) mod directories;
pub(crate) mod ending;
pub(crate) mod events;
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

use board_core::board::Board;
use board_core::store::BOARD_VERSION;
use serde_json::json;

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
