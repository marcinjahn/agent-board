//! What every write of a session to one of its items does besides the fields it is about: when the
//! item closed, when it and its session were written last, the number of the write, and the
//! confirmation of the input the item held. Whatever writes an item for its session goes through
//! [`write`] or, with the fields the session gave, [`write_fields`], so that an item looks the same
//! however it was written.
//!
//! An item the session opens again asks the user anew, so what they handed back on it before goes.
//! That holds for a closed item, and for an open one whose hand-back was typed: the session says
//! `open` because what the user did was not enough. A hand-back that never went out stays, since
//! the session cannot mean one it was never told of.

use serde_json::Value;

use crate::automatic_pr;
use crate::board::{Board, Fields, Input, Item, MalformedItem};
use crate::delivery;
use crate::events::PendingEvents;

/// One write to a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Write<'a> {
    /// The session whose board it is.
    pub sid: &'a str,
    /// The time of the write, as the board stores it.
    pub at: &'a str,
    /// The number `Store::touch` gave the write.
    pub seq: i64,
}

/// Changes the item with `change` and settles what follows from it. An item the board does not
/// have is added as an open one first. Returns the events to record once the board is saved.
///
/// # Errors
///
/// Returns [`MalformedItem`] when the input the item holds before or after the change cannot be
/// told. The board may have changed by then and is not to be saved.
pub fn write(
    board: &mut Board,
    write: &Write<'_>,
    item_id: &str,
    change: impl FnOnce(&mut Item<&mut Fields>),
) -> Result<PendingEvents, MalformedItem> {
    settle(board, write, item_id, false, change)
}

/// Stores `fields`, which the session gave, on the item as [`write`] does. A `status` of `open`
/// among them opens the item again also while it is open: see the module documentation.
///
/// # Errors
///
/// As [`write`].
pub fn write_fields(
    board: &mut Board,
    write: &Write<'_>,
    item_id: &str,
    fields: Fields,
) -> Result<PendingEvents, MalformedItem> {
    let says_open = fields.get("status").and_then(Value::as_str) == Some("open");
    settle(board, write, item_id, says_open, |item| {
        for (key, value) in fields {
            item.set(&key, value);
        }
    })
}

fn settle(
    board: &mut Board,
    write: &Write<'_>,
    item_id: &str,
    says_open: bool,
    change: impl FnOnce(&mut Item<&mut Fields>),
) -> Result<PendingEvents, MalformedItem> {
    let before = item_or_new(board, item_id, write.at);
    let was_open = before.is_open();
    let held = before.held_input(item_id)?;
    let opened_again =
        !was_open || (says_open && held.as_ref().is_some_and(|held| went_out(board, held)));

    let mut item = item_or_new(board, item_id, write.at);
    change(&mut item);
    if item.is_open() {
        item.remove("resolvedAt");
        if opened_again {
            item.remove("user");
        }
    } else if was_open {
        item.set("resolvedAt", write.at);
    }
    item.set_updated_at(write.at);
    item.set_seq(write.seq);
    let held_now = item.held_input(item_id)?;
    board.session_mut().set_updated_at(write.at);
    automatic_pr::give_way(board, item_id);

    Ok(held.map_or_else(PendingEvents::new, |held| {
        delivery::confirm(board, write.sid, &held, held_now.as_ref()).events
    }))
}

/// Whether the session was sent the input or has confirmed it.
fn went_out(board: &Board, input: &Input) -> bool {
    let delivery = board.delivery(input);
    delivery.confirmed() || delivery.how_seen().is_some()
}

fn item_or_new<'a>(board: &'a mut Board, item_id: &str, at: &str) -> Item<&'a mut Fields> {
    if board.item(item_id).is_none() {
        let mut fresh = Item::new(Fields::new());
        fresh.set_status("open");
        board.add_item(item_id, fresh, at);
    }
    board
        .item_mut(item_id)
        .unwrap_or_else(|| unreachable!("the item is on the board"))
}
