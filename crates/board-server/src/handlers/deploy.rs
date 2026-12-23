use std::sync::Arc;

use board_core::board::Fields;
use serde_json::Value;

use crate::error::Error;
use crate::routes::Id;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Where the deployment of a pull request stands.
pub(crate) fn get(locked: &Locked<'_>, query: &Fields) -> Result<Value, Error> {
    let url = query.get("url").and_then(Value::as_str);
    let status = locked.deploys().status(url, locked.at())?;
    Ok(serde_json::to_value(status)?)
}

/// Puts a pull request on the board of the deploy hub as requested, unless its deployment is
/// under way or done. A request that no watcher takes is then typed into the hub's session.
pub(crate) async fn request(app: Arc<AppState>, body: Fields) -> Result<Value, Error> {
    let placed = app
        .with_lock(move |locked| {
            let placed = locked.deploys().request(body.get("url"), locked.at());
            // The request saves the boards it changes itself, and they are not known from outside.
            locked.wake_all();
            Ok(placed?)
        })
        .await?;
    if let Some(hub) = placed.session.as_deref().and_then(Id::parse) {
        typed_delivery::start(&app, hub);
    }
    Ok(serde_json::to_value(placed)?)
}
