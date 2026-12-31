//! What a session says it waits for.

use board_core::board::Fields;
use board_core::deployment_wait::{WaitFor, add_wait, take_back_waits};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::Error;
use crate::handlers::text;
use crate::routes::Id;
use crate::state::Locked;

/// Takes a wait of the session for the pull request at `url` until the point `for` names, or takes
/// the waits for it back with `none: true`. `typed` tells whether the answer can be typed into the
/// session.
pub(crate) fn set(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let url = text(body, "url")?;
    let point = asked_point(body)?;
    let mut board = locked.load(sid)?;
    let changed = match point {
        Some(point) => add_wait(&mut board, url, point, locked.at()),
        None => take_back_waits(&mut board, url),
    }
    .map_err(|refusal| Error::bad_request(refusal.to_string()))?;
    if changed {
        locked.save(sid.as_str(), &board)?;
        let app = locked.app();
        app.deploy_follow.wake();
        if point.is_some() {
            app.pull_refresh_wanted.notify_one();
            app.waits_to_judge.notify_one();
        }
    }
    Ok(json!({
        "waiting": point.is_some(),
        "typed": board.link().is_some_and(|link| link.takes_deliveries),
    }))
}

/// The point that is waited for, `None` to wait no more.
fn asked_point(body: &Fields) -> Result<Option<WaitFor>, Error> {
    let is_known = |key: &str| matches!(key, "url" | "for" | "none");
    let point = match (body.get("for"), body.get("none")) {
        _ if !body.keys().all(|key| is_known(key)) => None,
        (Some(point), None) => WaitFor::deserialize(point).ok().map(Some),
        (None, Some(Value::Bool(true))) => Some(None),
        _ => None,
    };
    point.ok_or_else(|| {
        Error::bad_request(
            "give `url` and either `for`, which is merged or deployed, or `none: true`",
        )
    })
}
