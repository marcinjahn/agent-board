//! `GET /api/usage`: the last reading of the usage, as the server holds it.

use serde_json::Value;

use crate::state::AppState;
use crate::usage::answer;

pub(crate) fn get(app: &AppState) -> Value {
    // The snapshot is taken first, so that no reading in it is later than the time of asking.
    let snapshot = app.usage.snapshot();
    answer::build(&snapshot, &app.config.usage, app.usage.now())
}
