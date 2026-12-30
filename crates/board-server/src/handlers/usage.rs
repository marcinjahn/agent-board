//! `GET /api/usage`, and the usage in the answer of `GET /api/waiting`: the last reading, as the
//! server holds it.

use jiff::Timestamp;
use serde_json::Value;

use crate::state::AppState;
use crate::usage::answer;
use crate::usage::collector::UsageSnapshot;
use crate::usage::widget::{self, WidgetUsage};

pub(crate) fn get(app: &AppState) -> Value {
    let (snapshot, now) = kept(app);
    answer::build(&snapshot, &app.config.usage, now)
}

/// What a bar widget shows of the usage; `None` while it is off.
pub(crate) fn for_widget(app: &AppState) -> Option<WidgetUsage> {
    let (snapshot, now) = kept(app);
    widget::build(&snapshot, &app.config.usage, now)
}

/// What is kept and the time of asking.
fn kept(app: &AppState) -> (UsageSnapshot, Timestamp) {
    // The snapshot is taken first, so that no reading in it is later than the time of asking.
    let snapshot = app.usage.snapshot();
    (snapshot, app.usage.now())
}
