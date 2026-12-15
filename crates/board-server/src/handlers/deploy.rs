use board_core::board::Fields;
use serde_json::Value;

use crate::error::Error;
use crate::state::Locked;

/// Where the deployment of a pull request stands.
pub(crate) fn get(locked: &Locked<'_>, query: &Fields) -> Result<Value, Error> {
    let url = query.get("url").and_then(Value::as_str);
    let status = locked.deploys().status(url)?;
    Ok(serde_json::to_value(status)?)
}

/// Puts a pull request on the board of the deploy hub as requested, unless its deployment is
/// under way or done.
pub(crate) fn request(locked: &Locked<'_>, body: &Fields) -> Result<Value, Error> {
    let placed = locked.deploys().request(body.get("url"), locked.at());
    // The request saves the boards it changes itself, and they are not known from outside.
    locked.wake_all();
    Ok(serde_json::to_value(placed?)?)
}
