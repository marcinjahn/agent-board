use board_core::board::{Board, Fields, SESSION_DERIVED, SESSION_PRIVATE, without};
use board_core::json::is_truthy;
use board_core::store::LoadError;
use board_core::views::DEPLOYMENTS;
use serde_json::Value;

use crate::error::Error;
use crate::handlers::new_board;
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

/// Writes the fields of a session that the server neither derives nor keeps for itself, on a board
/// that is created for the session if it has none.
pub(crate) fn patch(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let mut board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => new_board(),
        Err(error) => return Err(error.into()),
    };
    // A hub may have been declared by the view's name, also by its session under an earlier id. The
    // field alone could not take that back.
    if body
        .get("acceptsDeployRequests")
        .is_some_and(|accepts| !is_truthy(accepts))
        && board.session().lists_view(DEPLOYMENTS.name)
    {
        board.take_back_view(DEPLOYMENTS.name);
    }
    let mut session = board.session_mut();
    for (key, value) in without(&without(body, &SESSION_DERIVED), &SESSION_PRIVATE) {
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

pub(super) fn view(locked: &Locked<'_>, sid: &Id, board: &Board) -> Result<Value, Error> {
    Ok(Value::Object(locked.view(sid.as_str(), board)?))
}
