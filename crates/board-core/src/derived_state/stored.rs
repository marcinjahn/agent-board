//! The derived state as the board file has it, from which a restarted server goes on.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Asked, DerivedState, Dialog, DialogKind, Thread};
use crate::time;

const OPEN_DIALOGS: &str = "openDialogs";

/// The derived state with every open dialog, of which the state itself tells only the kind of the
/// earliest. The dialogs are stored and never shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredState {
    #[serde(flatten)]
    derived: DerivedState,
    /// The earliest opened first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    open_dialogs: Vec<StoredDialog>,
}

impl StoredState {
    pub(super) fn new(derived: DerivedState, dialogs: &[Dialog]) -> Self {
        let mut open_dialogs: Vec<_> = dialogs.iter().map(StoredDialog::of).collect();
        // Stable, so that dialogs of one instant keep the order in which the first is the shown one.
        open_dialogs.sort_by_key(|dialog| dialog.opened_at);
        if let [only] = open_dialogs.as_slice()
            && only.thread_unknown
            && only.opened_at == derived.since
        {
            // The state alone tells all that is known of it.
            open_dialogs.clear();
        }
        Self {
            derived,
            open_dialogs,
        }
    }
}

/// Takes the open dialogs out of `derived_state`, the stored one, which leaves what is shown.
pub fn remove_open_dialogs(derived_state: &mut Value) {
    if let Some(state) = derived_state.as_object_mut() {
        state.shift_remove(OPEN_DIALOGS);
    }
}

/// The dialogs that the stored derived state lists; none when the list cannot be read.
pub(super) fn open_dialogs(stored: &Value) -> Vec<Dialog> {
    stored
        .get(OPEN_DIALOGS)
        .and_then(|dialogs| Vec::<StoredDialog>::deserialize(dialogs).ok())
        .unwrap_or_default()
        .into_iter()
        .map(Dialog::from)
        .collect()
}

/// An open dialog: whose it is and what its call is known by, without any text of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDialog {
    kind: DialogKind,
    #[serde(with = "time::millis")]
    opened_at: Timestamp,
    /// The subagent whose dialog it is; `None` for the main thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    /// Whether it was itself restored from a state that did not say whose it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    thread_unknown: bool,
    /// The call a question or a plan is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    call_id: Option<String>,
    /// The tool a permission is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool: Option<String>,
}

impl StoredDialog {
    fn of(dialog: &Dialog) -> Self {
        let (call_id, tool) = match &dialog.asked {
            Asked::Shown(item) => (&item.call_id, &item.tool),
            Asked::Restored { call_id, tool } => (call_id, tool),
        };
        Self {
            kind: dialog.kind,
            opened_at: dialog.opened_at,
            agent_id: match &dialog.thread {
                Some(Thread::Subagent(id)) => Some(id.clone()),
                Some(Thread::Main) | None => None,
            },
            thread_unknown: dialog.thread.is_none(),
            call_id: call_id.clone(),
            tool: tool.clone(),
        }
    }
}

impl From<StoredDialog> for Dialog {
    fn from(stored: StoredDialog) -> Self {
        Self {
            thread: (!stored.thread_unknown)
                .then(|| stored.agent_id.map_or(Thread::Main, Thread::Subagent)),
            kind: stored.kind,
            opened_at: stored.opened_at,
            asked: Asked::Restored {
                call_id: stored.call_id,
                tool: stored.tool,
            },
        }
    }
}
