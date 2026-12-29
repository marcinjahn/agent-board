//! What is known beside an initiative's planning files when a session's plan is told.

use std::sync::Arc;

use board_core::board::{Board, Fields, Item};
use board_core::derived_state::DerivedState;
use board_core::initiative::{
    GithubAnswers, HandedBackItem, OpenItem, Plan, SessionFacts, ToldPlan, UserAct,
};
use board_core::task_activity::PlanSummary;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::handlers::events::DERIVED_STATE;
use crate::plan_answers::PlanAnswers;
use crate::python;

/// The facts of one session at one moment. The summary and the whole plan are both told from
/// these, so that they agree.
pub(crate) struct PlanFacts {
    session: SessionFacts,
    github: GithubAnswers,
    at: Timestamp,
}

impl PlanFacts {
    /// `live` says whether the session of the board runs right now, which is `at`. `activity` is
    /// what its agents did for the tasks of the plan, `activity_is_off` whether the setting has
    /// the files and commands of that dropped.
    pub fn gather(
        board: &Board,
        live: bool,
        answers: &PlanAnswers,
        activity: Arc<PlanSummary>,
        activity_is_off: bool,
        at: Timestamp,
    ) -> Self {
        let derived = board
            .session()
            .get(DERIVED_STATE)
            .and_then(|stored| DerivedState::deserialize(stored).ok());
        let open_items = board
            .items()
            .filter_map(|(id, item)| open_item(id, &item))
            .collect();
        let handed_back = board
            .items()
            .filter_map(|(id, item)| handed_back_item(id, &item))
            .collect();
        Self {
            session: SessionFacts {
                live,
                condition: derived.map(|derived| derived.condition),
                since: derived.map(|derived| derived.since),
                open_items,
                handed_back,
                activity,
                activity_is_off,
                zone: TimeZone::system(),
            },
            github: answers.known(),
            at,
        }
    }

    pub fn tell<'a>(&self, plan: &'a Plan) -> ToldPlan<'a> {
        plan.told(&self.session, &self.github, self.at)
    }
}

/// The item, if it waits for the user and names a phase. One of which cannot be told whether the
/// user handed it back is left out.
fn open_item(id: &str, item: &Item<&Fields>) -> Option<OpenItem> {
    if !item.awaits_user() || item.handed_back(id) != Ok(false) {
        return None;
    }
    let phase = plan_id(item.phase())?;
    let title = item.title().filter(|title| !title.trim().is_empty());
    Some(OpenItem {
        phase: phase.to_owned(),
        task: plan_id(item.task()).map(str::to_owned),
        title: title.unwrap_or(id).to_owned(),
    })
}

/// The item, if the user themselves handed it back and it names a task of a phase.
fn handed_back_item(id: &str, item: &Item<&Fields>) -> Option<HandedBackItem> {
    let act = match item.kind()? {
        "action" => UserAct::Did,
        "decision" => UserAct::Answered,
        _ => return None,
    };
    if item.status() == Some("dropped")
        || item.handed_back(id) != Ok(true)
        || item.user().is_some_and(|user| user.is_by_agent())
    {
        return None;
    }
    Some(HandedBackItem {
        phase: plan_id(item.phase())?.to_owned(),
        task: plan_id(item.task())?.to_owned(),
        act,
        is_open: item.is_open(),
    })
}

/// The id of a phase or a task as an item names it.
fn plan_id(field: Option<&str>) -> Option<&str> {
    // A board file edited by hand may hold what no write would store.
    field.map(python::strip).filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use board_core::derived_state::{Condition, YourTurnReason};
    use serde_json::{Value, json};

    use super::*;

    fn facts(session: &Value, items: &Value) -> SessionFacts {
        let board = json!({"session": session, "items": items});
        let board = Board::from_value(board).unwrap();
        let answers = PlanAnswers::default();
        PlanFacts::gather(
            &board,
            true,
            &answers,
            Arc::default(),
            false,
            Timestamp::UNIX_EPOCH,
        )
        .session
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
    fn an_open_item_names_its_task_if_it_holds_the_id_of_one() {
        let item = |task: Value| json!({"kind": "action", "phase": "2", "task": task});
        let facts = facts(
            &json!({}),
            &json!({
                "padded": item(json!(" 13\n")),
                "blank": item(json!(" ")),
                "number": item(json!(13)),
                "null": item(Value::Null),
                "without": {"kind": "action", "phase": "2"},
            }),
        );

        let tasks: Vec<_> = facts
            .open_items
            .iter()
            .map(|item| item.task.as_deref())
            .collect();
        assert_eq!(tasks, [Some("13"), None, None, None, None]);
    }

    #[test]
    fn ticked_actions_and_answered_decisions_are_handed_back_open_or_closed() {
        let ticked = json!({"done": true});
        let answered = json!({"answer": "A"});
        let facts = facts(
            &json!({}),
            &json!({
                "ticked": {"kind": "action", "phase": "2", "task": "1", "user": ticked},
                "answered": {"kind": "decision", "phase": " 2 ", "task": " 2\n", "user": answered},
                "ticked-closed": {
                    "kind": "action", "phase": "3", "task": "3", "user": ticked, "status": "done",
                },
                "answered-closed": {
                    "kind": "decision", "phase": "3", "task": "4", "user": answered,
                    "status": "done",
                },
            }),
        );

        let item = |phase: &str, task: &str, act, is_open| HandedBackItem {
            phase: phase.to_owned(),
            task: task.to_owned(),
            act,
            is_open,
        };
        assert_eq!(
            facts.handed_back,
            [
                item("2", "1", UserAct::Did, true),
                item("2", "2", UserAct::Answered, true),
                item("3", "3", UserAct::Did, false),
                item("3", "4", UserAct::Answered, false),
            ]
        );
        assert_eq!(facts.open_items, []);
    }

    #[test]
    fn only_what_the_user_handed_back_on_an_item_that_names_a_task_counts() {
        let action = |changed: Value| {
            let mut item = json!({
                "kind": "action", "phase": "2", "task": "1", "user": {"done": true},
            });
            for (field, value) in changed.as_object().unwrap() {
                item[field] = value.clone();
            }
            item
        };
        let facts = facts(
            &json!({}),
            &json!({
                "dropped": action(json!({"status": "dropped"})),
                "by-agent": action(json!({"user": {"done": true, "by": "agent"}})),
                "by-agent-closed": action(json!({
                    "user": {"done": true, "by": "agent"}, "status": "done",
                })),
                "malformed": action(json!({"user": "done"})),
                "another-kind": action(json!({"kind": "task"})),
                "no-phase": action(json!({"phase": null})),
                "blank-phase": action(json!({"phase": " "})),
                "no-task": action(json!({"task": null})),
                "number-task": action(json!({"task": 1})),
                "blank-task": action(json!({"task": " "})),
                "not-handed-back": action(json!({"user": null})),
                "closed-by-the-session": action(json!({"user": null, "status": "done"})),
                "unanswered": action(json!({"kind": "decision"})),
            }),
        );

        assert_eq!(facts.handed_back, []);
    }

    #[test]
    fn a_stored_state_that_cannot_be_read_counts_as_none() {
        let since = "2025-12-15T07:00:00.000Z";
        let stored = json!({"state": "your_turn", "reason": "finished", "since": since});
        let state = |session: &Value| {
            let facts = facts(session, &json!({}));
            (facts.condition, facts.since)
        };
        let derived = |stored: &Value| state(&json!({"derivedState": stored}));

        assert_eq!(
            derived(&stored),
            (
                Some(Condition::YourTurn(YourTurnReason::Finished)),
                Some(since.parse().unwrap()),
            )
        );
        let asleep = json!({"state": "asleep", "since": since});
        assert_eq!(derived(&asleep), (None, None));
        assert_eq!(derived(&json!("your_turn")), (None, None));
        assert_eq!(state(&json!({})), (None, None));
    }
}
