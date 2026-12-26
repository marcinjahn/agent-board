//! `GET /api/callers`: who called which route with which credential since the server started.

use serde_json::Value;

use crate::state::AppState;

pub(crate) fn get(app: &AppState) -> Value {
    app.callers.report()
}
