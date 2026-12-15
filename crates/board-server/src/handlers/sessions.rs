use board_core::board::{Board, Fields, SESSION_DERIVED, without};
use board_core::json::is_truthy;
use board_core::store::{BOARD_VERSION, LoadError};
use serde_json::{Value, json};

use crate::error::Error;
use crate::routes::Id;
use crate::state::Locked;

pub(crate) fn get(locked: &mut Locked<'_>, sid: &Id) -> Result<Value, Error> {
    let board = locked.load(sid)?;
    view(locked, sid, &board)
}

/// The session's board for the session itself, as `sb show` prints it: the input it holds counts
/// as shown to the session from here on.
pub(crate) fn show(locked: &mut Locked<'_>, sid: &Id) -> Result<Value, Error> {
    let mut board = locked.load(sid)?;
    let unseen: Vec<_> = board
        .pending_inputs()?
        .into_iter()
        .filter(|(_, delivery)| !delivery.get("shown").is_some_and(is_truthy))
        .collect();
    let any_unseen = !unseen.is_empty();
    for (input, mut delivery) in unseen {
        delivery.set("shown", true);
        board.set_delivery(&input.key(), delivery);
    }
    if any_unseen {
        locked.save(sid.as_str(), &board)?;
    }
    view(locked, sid, &board)
}

/// Writes the fields of a session that the server does not derive, on a board that is created
/// for the session if it has none.
pub(crate) fn patch(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let mut board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => new_board(),
        Err(error) => return Err(error.into()),
    };
    let mut session = board.session_mut();
    for (key, value) in without(body, &SESSION_DERIVED) {
        session.set(&key, value);
    }
    session.set_updated_at(&locked.stamp());
    locked.store().touch(&mut board)?;
    locked.save(sid.as_str(), &board)?;
    view(locked, sid, &board)
}

/// Archives the session, or brings it back with `archived: false`.
pub(crate) fn set_archived(
    locked: &mut Locked<'_>,
    sid: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let mut board = locked.load(sid)?;
    let archived = body.get("archived").is_none_or(is_truthy);
    board.session_mut().set("archived", archived);
    locked.save(sid.as_str(), &board)?;
    view(locked, sid, &board)
}

fn view(locked: &Locked<'_>, sid: &Id, board: &Board) -> Result<Value, Error> {
    Ok(Value::Object(locked.view(sid.as_str(), board)?))
}

fn new_board() -> Board {
    Board::from_value(json!({
        "version": BOARD_VERSION,
        "session": {"archived": false},
        "items": {},
        "deliveries": {},
    }))
    .unwrap_or_else(|_| unreachable!("the value is a session board"))
}
