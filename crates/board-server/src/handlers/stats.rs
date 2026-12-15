use board_core::board::Fields;
use board_core::stats;
use serde_json::Value;

use crate::error::Error;
use crate::state::AppState;

/// What the event log says about how the user's input reached the sessions, optionally of one
/// session only. It reads the log, which the board lock does not guard.
pub(crate) fn get(app: &AppState, query: &Fields) -> Result<Value, Error> {
    let session = query.get("session").and_then(Value::as_str);
    Ok(stats::report(&app.events().recorded_events()?, session)?)
}
