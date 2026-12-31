//! What a session does with the deploy queue: it says that it is the deploy hub, or takes that
//! back, and as the accepted hub it works on the entries.

use board_core::board::Fields;
use board_core::delivery::Applied;
use board_core::deploy_queue::{Declared, DeployQueue, Outcome, QueueRefusal};
use board_core::deployments::{RowState, RunReport, RunState};
use board_core::views::DEPLOYMENTS;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::deploy_facts::settle_ended_hubs;
use crate::error::Error;
use crate::handlers::{optional_text, sessions, text};
use crate::routes::Id;
use crate::state::Locked;

/// Declares that the session is a deploy hub, or takes it back with `declared: false`, and answers
/// with the session. `notes` says that it reads deploy notes, `lines` that it takes the lines about
/// what GitHub was read to say, which the answer confirms. It gets deployments once the user has
/// accepted it.
pub(crate) fn declare(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let declared =
        optional_flag(body, "declared")?.ok_or_else(|| must_be_true_or_false("declared"))?;
    let reads_notes = optional_flag(body, "notes")?.unwrap_or_default();
    let takes_lines = optional_flag(body, "lines")?.unwrap_or_default();
    let mut board = locked.load(sid)?;
    settle_ended_hubs(locked);
    let at = locked.at();
    if declared {
        board.declare_view(DEPLOYMENTS.name);
        let declared = locked.change_deployments(|queue, lines, _| {
            let declared = queue.declare(sid.as_str(), reads_notes, at);
            lines.declare(sid.as_str(), takes_lines);
            Ok(declared)
        })?;
        if declared == Declared::Accepted {
            locked.app().hub_start().forget();
        }
    } else {
        board.take_back_view(DEPLOYMENTS.name);
        locked.change_queue(|queue| Ok(queue.hub_ended(sid.as_str(), at)))?;
    }
    board.session_mut().set_updated_at(&locked.stamp());
    locked.store().touch(&mut board)?;
    locked.save(sid.as_str(), &board)?;
    let mut answer = sessions::view(locked, sid, &board)?;
    if declared && takes_lines {
        answer["lines"] = Value::Bool(true);
    }
    Ok(answer)
}

/// Every entry of the queue in short, finished ones too.
pub(crate) fn list(locked: &mut Locked<'_>, sid: &Id) -> Result<Value, Error> {
    check_is_hub(locked, sid)?;
    Ok(json!({"rows": locked.deploy_queue().rows()}))
}

/// Adds a pull request or workflow run, or takes over the request of the user for it, and answers
/// with the entry's id and state, and whether its deployment was under way already.
pub(crate) fn add(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let url = text(body, "url")?;
    let title = optional_text(body, "title")?;
    let placed = change(locked, sid, |queue, at| queue.add(url, title, at))?;
    let entry = locked.deploy_queue().entry(&placed.id)?;
    Ok(json!({
        "id": placed.id,
        "state": entry.state.as_str(),
        "underWay": placed.outcome == Outcome::UnderWay,
    }))
}

/// An entry as text, with the deploy note and the signals the user gave.
pub(crate) fn show(locked: &mut Locked<'_>, sid: &Id, entry: &Id) -> Result<Value, Error> {
    check_is_hub(locked, sid)?;
    Ok(json!({"text": locked.deploy_queue().show(entry.as_str())?}))
}

/// Sets how far a deployment is, with a note if one is given, and answers with it as an item. For
/// `needs_you`, `question` can name the item of the hub's board that asks the user.
pub(crate) fn set_state(
    locked: &mut Locked<'_>,
    sid: &Id,
    entry: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let state: RowState = text(body, "state")?.parse()?;
    let note = optional_text(body, "note")?;
    let question = optional_text(body, "question")?;
    if question.is_some() && state != RowState::NeedsYou {
        return Err(Error::bad_request(
            "a question goes with the state needs_you alone",
        ));
    }
    change_item(locked, sid, entry, |queue, id, at| {
        let set = queue.set_state(id, state, note, at)?;
        if question.is_none() {
            return Ok(set);
        }
        let asked = queue.ask(id, question, at)?;
        let mut events = set.events;
        events.extend(asked.events);
        Ok(Applied { events, ..asked })
    })
}

/// Adds a workflow run to a deployment or updates it, and answers with the deployment as an item.
pub(crate) fn report_run(
    locked: &mut Locked<'_>,
    sid: &Id,
    entry: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let state: RunState = text(body, "state")?.parse()?;
    let report = RunReport {
        url: text(body, "url")?,
        state,
        label: optional_text(body, "label")?,
        stage: optional_text(body, "stage")?,
    };
    change_item(locked, sid, entry, |queue, id, at| {
        queue.report_run(id, &report, at)
    })
}

/// Sets the hub's note on a deployment, or removes it with an empty one, and answers with the
/// deployment as an item.
pub(crate) fn set_note(
    locked: &mut Locked<'_>,
    sid: &Id,
    entry: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let note = text(body, "note")?;
    change_item(locked, sid, entry, |queue, id, at| {
        queue.set_hub_note(id, note, at)
    })
}

/// Holds a deployment before what `before` says, until the user lets the hub go on, and answers
/// with the deployment as an item.
pub(crate) fn hold(
    locked: &mut Locked<'_>,
    sid: &Id,
    entry: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let before = text(body, "before")?;
    change_item(locked, sid, entry, |queue, id, at| {
        queue.hold(id, before, at)
    })
}

fn change_item(
    locked: &mut Locked<'_>,
    sid: &Id,
    entry: &Id,
    operation: impl FnOnce(&mut DeployQueue, &str, Timestamp) -> Result<Applied, QueueRefusal>,
) -> Result<Value, Error> {
    change(locked, sid, |queue, at| {
        operation(queue, entry.as_str(), at)
    })?;
    let item = locked.deploy_queue().item(entry.as_str(), locked.at())?;
    Ok(Value::Object(item))
}

/// Changes the queue for the accepted hub, and for no other session.
fn change<T>(
    locked: &mut Locked<'_>,
    sid: &Id,
    operation: impl FnOnce(&mut DeployQueue, Timestamp) -> Result<Applied<T>, QueueRefusal>,
) -> Result<T, Error> {
    check_is_hub(locked, sid)?;
    let at = locked.at();
    locked.change_queue(|queue| operation(queue, at))
}

fn check_is_hub(locked: &mut Locked<'_>, sid: &Id) -> Result<(), Error> {
    locked.load(sid)?;
    Ok(locked.deploy_queue().check_hub(sid.as_str())?)
}

/// The flag under `key` of a request's body, if it has one.
fn optional_flag(body: &Fields, key: &str) -> Result<Option<bool>, Error> {
    body.get(key)
        .map(|value| value.as_bool().ok_or_else(|| must_be_true_or_false(key)))
        .transpose()
}

fn must_be_true_or_false(key: &str) -> Error {
    Error::bad_request(format!("{key} must be true or false"))
}
