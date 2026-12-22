//! A session event, from which the board derives what the session is doing.

use std::time::Instant;

use board_core::board::Fields;
use board_core::events::{PendingEvent, PendingEvents};
use board_core::session_event::{EventResult, SessionEvent, SessionEventReply};
use board_core::store::LoadError;
use serde::Deserialize;
use serde_json::Value;

use crate::error::Error;
use crate::routes::Id;
use crate::state::Locked;

const EVENT: &str = "session_event";
const DERIVED_STATE: &str = "derivedState";

/// Takes in an event of a linked session. Any other is refused in the reply and leaves no trace.
pub(crate) fn take(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let event = SessionEvent::deserialize(body)
        .map_err(|error| Error::bad_request(format!("not a session event: {error}")))?;
    let result = apply(locked, sid, &event)?;
    Ok(serde_json::to_value(SessionEventReply { result })?)
}

fn apply(locked: &mut Locked<'_>, sid: &Id, event: &SessionEvent) -> Result<EventResult, Error> {
    // A late event of a session that moved on, whose board may be kept or gone.
    if locked.moves().is_moved(sid.as_str(), Instant::now()) {
        return Ok(EventResult::Dropped);
    }
    let mut board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => return Ok(EventResult::NoLink),
        Err(error) => return Err(error.into()),
    };
    let Some(link) = board.link() else {
        return Ok(EventResult::NoLink);
    };
    if link.name != event.name {
        return Ok(EventResult::Dropped);
    }

    let stored = board.session().get(DERIVED_STATE).cloned();
    let derived = locked
        .activities()
        .apply(sid.as_str(), event, stored.as_ref())
        .map(serde_json::to_value)
        .transpose()?;
    // Compared with the file, not with the state before the event, so that a state whose save
    // failed is saved with the next event.
    if derived != stored {
        let mut session = board.session_mut();
        match derived {
            Some(derived) => session.set(DERIVED_STATE, derived),
            None => {
                session.remove(DERIVED_STATE);
            }
        }
        locked.save(sid.as_str(), &board)?;
    }
    locked.record(PendingEvents::from(log_entry(sid, event)));
    Ok(EventResult::Taken)
}

/// The entry of a taken event, without the texts it carries: those are in memory only.
fn log_entry(sid: &Id, event: &SessionEvent) -> PendingEvent {
    let mut fields = vec![
        ("session", sid.as_str().into()),
        // The log keeps the name of the entry itself under `event`.
        ("hook_event", event.event.as_str().into()),
    ];
    if let Some(tool) = &event.tool {
        fields.push(("tool", tool.as_str().into()));
    }
    PendingEvent::new(EVENT, fields)
}
