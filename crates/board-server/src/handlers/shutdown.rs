use serde_json::{Value, json};

use crate::state::Locked;

/// Stops the server. It serves with a graceful shutdown, so the reply that announces this is
/// still sent.
pub(crate) fn stop(locked: &Locked<'_>) -> Value {
    locked.app().shutdown.cancel();
    json!({"stopping": true})
}
