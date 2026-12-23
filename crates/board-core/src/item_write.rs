//! What every write of a session to one of its items does besides the fields it is about: when the
//! item closed, when it and its session were written last, the number of the write, and the
//! confirmation of the input the item held. Whatever writes an item for its session goes through
//! [`write`], so that a row looks the same however it was written.

use crate::automatic_pr;
use crate::board::{Board, Fields, Item, MalformedItem};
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
    let mut item = item_or_new(board, item_id);
    let was_open = item.is_open();
    let held = item.held_input(item_id)?;
    change(&mut item);
    if was_open && !item.is_open() {
        item.set("resolvedAt", write.at);
    } else if item.is_open() {
        item.remove("resolvedAt");
        if !was_open {
            // The hand-back was dealt with when the item closed. Open again, it asks anew.
            item.remove("user");
        }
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

fn item_or_new<'a>(board: &'a mut Board, item_id: &str) -> Item<&'a mut Fields> {
    if board.item(item_id).is_none() {
        let mut fresh = Item::new(Fields::new());
        fresh.set_status("open");
        board.insert_item(item_id, fresh);
    }
    board
        .item_mut(item_id)
        .unwrap_or_else(|| unreachable!("the item is on the board"))
}
