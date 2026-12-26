//! `GET /api/machine`: the CPU and memory of the machine and of each running session, as
//! the server holds them.

use serde_json::Value;

use crate::machine::answer;
use crate::state::AppState;

pub(crate) fn get(app: &AppState) -> Value {
    answer::build(&app.machine.ask())
}
