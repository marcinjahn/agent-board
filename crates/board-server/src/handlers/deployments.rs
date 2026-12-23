//! The `deployments` view of a session: declaring it or taking it back, and the operations on its
//! rows, which are items.

use board_core::board::{Board, Fields};
use board_core::delivery::Applied;
use board_core::deployments::{self, DeploymentError, RowState, RunReport, RunState};
use board_core::item_write::Write;
use board_core::views::DEPLOYMENTS;
use serde_json::{Value, json};

use crate::error::Error;
use crate::handlers::{items, sessions};
use crate::routes::Id;
use crate::state::Locked;

/// Declares that the session is a deploy hub, or takes it back with `declared: false`, and answers
/// with the session.
pub(crate) fn declare(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let declared = body
        .get("declared")
        .and_then(Value::as_bool)
        .ok_or_else(|| Error::bad_request("declared must be true or false"))?;
    let mut board = locked.load(sid)?;
    if declared {
        board.declare_view(DEPLOYMENTS.name);
    } else {
        board.take_back_view(DEPLOYMENTS.name);
    }
    board.session_mut().set_updated_at(&locked.stamp());
    locked.store().touch(&mut board)?;
    locked.save(sid.as_str(), &board)?;
    sessions::view(locked, sid, &board)
}

/// Every row, finished ones too.
pub(crate) fn list(locked: &mut Locked<'_>, sid: &Id) -> Result<Value, Error> {
    let board = locked.load(sid)?;
    Ok(json!({"rows": deployments::rows(&board)}))
}

/// Adds the row of a pull request or workflow run and answers with its id.
pub(crate) fn add(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let url = text(body, "url")?;
    let title = optional_text(body, "title")?;
    let (_, row_id) = apply(locked, sid, |board, write| {
        deployments::add(board, write, url, title)
    })?;
    Ok(json!({"id": row_id}))
}

/// Sets the state of a row, with a note if one is given, and answers with the item.
pub(crate) fn set_state(
    locked: &mut Locked<'_>,
    sid: &Id,
    row_id: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let state: RowState = text(body, "state")?.parse()?;
    let note = optional_text(body, "note")?;
    change(locked, sid, row_id, |board, write| {
        deployments::state(board, write, row_id.as_str(), state, note)
    })
}

/// Adds a workflow run to a row or updates it, and answers with the item.
pub(crate) fn report_run(
    locked: &mut Locked<'_>,
    sid: &Id,
    row_id: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let state: RunState = text(body, "state")?.parse()?;
    let report = RunReport {
        url: text(body, "url")?,
        state,
        label: optional_text(body, "label")?,
        stage: optional_text(body, "stage")?,
    };
    change(locked, sid, row_id, |board, write| {
        deployments::run(board, write, row_id.as_str(), &report)
    })
}

/// Sets the note of a row, or removes it with an empty one, and answers with the item.
pub(crate) fn set_note(
    locked: &mut Locked<'_>,
    sid: &Id,
    row_id: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let note = text(body, "note")?;
    change(locked, sid, row_id, |board, write| {
        deployments::note(board, write, row_id.as_str(), note)
    })
}

fn change(
    locked: &mut Locked<'_>,
    sid: &Id,
    row_id: &Id,
    operation: impl FnOnce(&mut Board, &Write<'_>) -> Result<Applied, DeploymentError>,
) -> Result<Value, Error> {
    let (board, ()) = apply(locked, sid, operation)?;
    items::item_view(locked, &board, row_id)
}

/// Runs an operation on the session's board, and saves the board and records the events if the
/// operation changed it.
fn apply<T>(
    locked: &mut Locked<'_>,
    sid: &Id,
    operation: impl FnOnce(&mut Board, &Write<'_>) -> Result<Applied<T>, DeploymentError>,
) -> Result<(Board, T), Error> {
    let mut board = locked.load(sid)?;
    let stamp = locked.stamp();
    let write = Write {
        sid: sid.as_str(),
        at: &stamp,
        seq: locked.store().touch(&mut board)?,
    };
    let applied = operation(&mut board, &write)?;
    if applied.changed {
        locked.save(sid.as_str(), &board)?;
        locked.record(applied.events);
    }
    Ok((board, applied.value))
}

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
