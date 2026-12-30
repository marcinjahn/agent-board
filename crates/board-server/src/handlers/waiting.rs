use board_core::waiting_summary::WaitingSummary;
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::Error;
use crate::handlers::{board, usage};
use crate::state::Locked;
use crate::usage::widget::WidgetUsage;

#[derive(Serialize)]
struct Answer {
    #[serde(flatten)]
    summary: WaitingSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage: Option<WidgetUsage>,
}

/// The waiting summary, and the usage of the subscriptions where the board reads it. The summary
/// names every session, the unreadable ones included, and shows none of them to a page, so it says
/// of no notice that the user saw it.
pub(crate) fn get(locked: &mut Locked<'_>) -> Result<Value, Error> {
    let mut sessions = Vec::new();
    for (sid, board) in locked.all_boards()? {
        let shown = match board {
            Ok(board) => board::session(locked, &sid, &board).map_err(|error| error.to_string()),
            Err(unreadable) => Err(unreadable.reason),
        };
        sessions.push(match shown {
            Ok(session) => session,
            Err(reason) => {
                json!({"id": sid, "error": reason, "live": locked.store().is_live(&sid)?})
            }
        });
    }
    Ok(serde_json::to_value(Answer {
        summary: WaitingSummary::of(&sessions, locked.at()),
        usage: usage::for_widget(locked.app()),
    })?)
}
