//! The derived state as the board file has it, from which a restarted server goes on.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Condition, DerivedState, Dialog, DialogKind, Opening, Thread};
use crate::time;

const OPEN_DIALOGS: &str = "openDialogs";

/// The derived state with every dialog that is shown as open or not proven over, of which the state
/// itself tells only the kind of the earliest shown one. The dialogs are stored and never shown.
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
    pub(super) fn new(derived: DerivedState, shown: &[Dialog], standing: &[Opening]) -> Self {
        let is_shown = |opening: &Opening| shown.iter().any(|dialog| dialog.opening == *opening);
        let of_shown = shown.iter().map(|Dialog { opening, .. }| {
            let only = (!standing.contains(opening)).then_some(Only::Shown);
            StoredDialog::of(opening, only)
        });
        let of_others = standing
            .iter()
            .filter(|opening| !is_shown(opening))
            .map(|opening| StoredDialog::of(opening, Some(Only::Standing)));
        let mut open_dialogs: Vec<_> = of_shown.chain(of_others).collect();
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

/// The dialogs a stored derived state tells of.
#[derive(Debug, Default)]
pub(super) struct RestoredDialogs {
    pub shown: Vec<Dialog>,
    /// Those not proven over.
    pub standing: Vec<Opening>,
}

impl RestoredDialogs {
    /// The dialogs of `stored`, of which `derived` is the state. Shown ones count only while it is
    /// blocked, and then there is at least one, whatever the list says.
    pub fn of(stored: &Value, derived: &DerivedState) -> Self {
        let blocked = match derived.condition {
            Condition::Blocked(kind) => Some(kind),
            Condition::Working(_) | Condition::YourTurn(_) => None,
        };
        let mut restored = Self::default();
        for dialog in listed(stored) {
            let only = dialog.only;
            if only != Some(Only::Standing) && blocked.is_none() {
                continue;
            }
            let opening = Opening::from(dialog);
            if only != Some(Only::Shown) {
                restored.standing.push(opening.clone());
            }
            if only != Some(Only::Standing) {
                restored.shown.push(Dialog::restored(opening));
            }
        }
        if let Some(kind) = blocked
            && restored.shown.is_empty()
        {
            let opening = Opening::of_unknown_thread(kind, derived.since);
            restored.standing.push(opening.clone());
            restored.shown.push(Dialog::restored(opening));
        }
        restored
    }
}

/// The entries of the stored list; none when it cannot be read.
fn listed(stored: &Value) -> Vec<StoredDialog> {
    stored
        .get(OPEN_DIALOGS)
        .and_then(|dialogs| Vec::deserialize(dialogs).ok())
        .unwrap_or_default()
}

/// The one thing that a listed dialog is, where it is not both shown as open and not proven over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Only {
    /// It is shown, though it is proven over.
    Shown,
    /// It is not proven over, though it is no longer shown.
    Standing,
}

/// A listed dialog: whose it is and what its call is known by, without any text of it.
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    only: Option<Only>,
}

impl StoredDialog {
    fn of(opening: &Opening, only: Option<Only>) -> Self {
        Self {
            kind: opening.kind,
            opened_at: opening.opened_at,
            agent_id: match &opening.thread {
                Some(Thread::Subagent(id)) => Some(id.clone()),
                Some(Thread::Main) | None => None,
            },
            thread_unknown: opening.thread.is_none(),
            call_id: opening.call_id.clone(),
            tool: opening.tool.clone(),
            only,
        }
    }
}

impl From<StoredDialog> for Opening {
    fn from(stored: StoredDialog) -> Self {
        Self {
            thread: (!stored.thread_unknown)
                .then(|| stored.agent_id.map_or(Thread::Main, Thread::Subagent)),
            kind: stored.kind,
            opened_at: stored.opened_at,
            call_id: stored.call_id,
            tool: stored.tool,
        }
    }
}
