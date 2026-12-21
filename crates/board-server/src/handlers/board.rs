use std::time::Instant;

use serde_json::{Value, json};

use crate::error::Error;
use crate::state::Locked;

/// Every session, and apart from them the boards that cannot be read or shown, so that one
/// broken board hides neither the others nor itself.
pub(crate) fn get(locked: &mut Locked<'_>) -> Result<Value, Error> {
    let mut sessions = Vec::new();
    let mut unreadable = Vec::new();
    for (sid, board) in locked.all_boards()? {
        let reason = match board {
            Ok(board) => match locked.view(&sid, &board) {
                Ok(view) => {
                    locked.forget_unreadable(&sid);
                    sessions.push(Value::Object(view));
                    continue;
                }
                Err(error) => {
                    locked.report_unshowable(&sid, &error);
                    error.to_string()
                }
            },
            Err(unreadable) => unreadable.reason,
        };
        let live = locked.store().is_live(&sid)?;
        unreadable.push(json!({"id": sid, "error": reason, "live": live}));
    }
    Ok(json!({
        "sessions": sessions,
        "unreadable": unreadable,
        "moved": locked.moves().moved(Instant::now()),
    }))
}
