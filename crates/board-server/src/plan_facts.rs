//! What is known beside an initiative's planning files when a session's plan is told.

use board_core::board::{Board, Fields, Item};
use board_core::derived_state::DerivedState;
use board_core::initiative::{GithubAnswers, OpenItem, Plan, SessionFacts, ToldPlan};
use serde::Deserialize;

use crate::handlers::events::DERIVED_STATE;
use crate::plan_answers::PlanAnswers;
use crate::python;

/// The facts of one session at one moment. The summary and the whole plan are both told from
/// these, so that they agree.
pub(crate) struct PlanFacts {
    session: SessionFacts,
    github: GithubAnswers,
}

impl PlanFacts {
    /// `live` says whether the session of the board runs right now.
    pub fn gather(board: &Board, live: bool, answers: &PlanAnswers) -> Self {
        let condition = board
            .session()
            .get(DERIVED_STATE)
            .and_then(|stored| DerivedState::deserialize(stored).ok())
            .map(|derived| derived.condition);
        let open_items = board
            .items()
            .filter_map(|(id, item)| open_item(id, &item))
            .collect();
        Self {
            session: SessionFacts {
                live,
                condition,
                open_items,
            },
            github: answers.known(),
        }
    }

    pub fn tell<'a>(&self, plan: &'a Plan) -> ToldPlan<'a> {
        plan.told(&self.session, &self.github)
    }
}

/// The item, if it waits for the user and names a phase. One of which cannot be told whether the
/// user handed it back is left out.
fn open_item(id: &str, item: &Item<&Fields>) -> Option<OpenItem> {
    if !item.awaits_user() || item.handed_back(id) != Ok(false) {
        return None;
    }
    // A board file edited by hand may hold what no write would store.
    let phase = item.phase().map(python::strip)?;
    if phase.is_empty() {
        return None;
    }
    let title = item.title().filter(|title| !title.trim().is_empty());
    Some(OpenItem {
        phase: phase.to_owned(),
        title: title.unwrap_or(id).to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use board_core::derived_state::{Condition, YourTurnReason};
    use serde_json::{Value, json};

    use super::*;

    fn facts(session: &Value, items: &Value) -> SessionFacts {
        let board = json!({"session": session, "items": items});
        let board = Board::from_value(board).unwrap();
        PlanFacts::gather(&board, true, &PlanAnswers::default()).session
    }

    #[test]
    fn only_items_that_wait_for_the_user_and_name_a_phase_count() {
        let facts = facts(
            &json!({}),
            &json!({
                "decision": {"kind": "decision", "title": "Pick", "phase": "2"},
                "padded": {"kind": "action", "title": "Do", "phase": " 3\n"},
                "untitled": {"kind": "action", "phase": "4"},
                "task": {"kind": "task", "title": "T", "phase": "2"},
                "closed": {"kind": "action", "title": "T", "phase": "2", "status": "done"},
                "answered": {
                    "kind": "decision", "title": "T", "phase": "2", "user": {"answer": "A"},
                },
                "malformed": {"kind": "action", "title": "T", "phase": "2", "user": "done"},
                "no-phase": {"kind": "action", "title": "T"},
                "blank": {"kind": "action", "title": "T", "phase": " "},
                "number": {"kind": "action", "title": "T", "phase": 2},
            }),
        );

        let named: Vec<_> = facts
            .open_items
            .iter()
            .map(|item| (item.phase.as_str(), item.title.as_str()))
            .collect();
        assert_eq!(named, [("2", "Pick"), ("3", "Do"), ("4", "untitled")]);
    }

    #[test]
    fn a_stored_state_that_cannot_be_read_counts_as_none() {
        let since = "2025-12-15T07:00:00.000Z";
        let stored = json!({"state": "your_turn", "reason": "finished", "since": since});
        let condition = |derived: &Value| {
            let session = json!({"derivedState": derived});
            facts(&session, &json!({})).condition
        };

        assert_eq!(
            condition(&stored),
            Some(Condition::YourTurn(YourTurnReason::Finished))
        );
        assert_eq!(condition(&json!({"state": "asleep", "since": since})), None);
        assert_eq!(condition(&json!("your_turn")), None);
        assert_eq!(facts(&json!({}), &json!({})).condition, None);
    }
}
