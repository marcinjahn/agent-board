use board_core::board::{Board, Fields, ITEM_DERIVED, Item, NoSuchItem, without};
use board_core::commands;
use board_core::delivery;
use board_core::deployments::ITEM_WRITE_REFUSAL;
use board_core::item_write::{self, Write};
use board_core::json::{is_truthy, python_repr};
use board_core::reports;
use board_core::time::epoch_seconds;
use board_core::typed_delivery;
use board_core::views::DEPLOYMENTS;
use serde_json::Value;

use crate::error::Error;
use crate::python;
use crate::routes::Id;
use crate::state::Locked;

/// How much of an agent's note on an action it marked done is kept, in characters.
const AGENT_NOTE_MAX_CHARS: usize = 500;

/// The fields of an item that name a part of an initiative's plan, each with what its id is of.
const PLAN_ID_FIELDS: [(&str, &str); 2] = [("phase", "a phase"), ("task", "a task")];

/// The longest phase or task id an item can name, in characters.
const PLAN_ID_MAX_CHARS: usize = 80;

/// The item with everything the board stores of it, or the deployment that is shown as one.
pub(crate) fn get(locked: &mut Locked<'_>, sid: &Id, item_id: &Id) -> Result<Value, Error> {
    let board = locked.load(sid)?;
    if let Some(deployment) = locked.deployment_item(sid.as_str(), item_id.as_str()) {
        return Ok(Value::Object(deployment));
    }
    ensure_item(&board, item_id)?;
    item_view(locked, &board, item_id)
}

/// Writes the fields of an item that the server does not derive, on an item that is created if
/// the board has none by this id. The write confirms the input the item held, if it ends it. An
/// item that is or would become a row of the deployments view is refused.
pub(crate) fn patch(
    locked: &mut Locked<'_>,
    sid: &Id,
    item_id: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    if let Some(options) = body.get("options").filter(|options| !options.is_null()) {
        check_options(options)?;
    }
    if let Some(value) = body.get("commands") {
        commands::check(value).map_err(|error| Error::bad_request(error.to_string()))?;
    }
    let plan_ids = plan_ids_to_store(body)?;
    let mut board = locked.load(sid)?;
    if locked
        .deployment_item(sid.as_str(), item_id.as_str())
        .is_some()
    {
        return Err(Error::bad_request(ITEM_WRITE_REFUSAL));
    }
    check_is_no_deployment(&board, item_id, body)?;
    let written = item_as_written(&board, item_id, body);
    check_link_is_named(&written, body)?;
    check_offer(&written, item_id, body)?;
    reports::check(&written).map_err(|error| Error::bad_request(error.to_string()))?;

    let stamp = locked.stamp();
    let write = Write {
        sid: sid.as_str(),
        at: &stamp,
        seq: locked.store().touch(&mut board)?,
    };
    let mut fields = without(body, &ITEM_DERIVED);
    for (field, id) in &plan_ids {
        fields.insert((*field).to_owned(), id.clone());
    }
    let events = item_write::write_fields(&mut board, &write, item_id.as_str(), fields)?;
    if let Some(mut item) = board.item_mut(item_id.as_str()) {
        for (field, _) in plan_ids.iter().filter(|(_, id)| id.is_null()) {
            item.remove(field);
        }
    }
    locked.save(sid.as_str(), &board)?;
    locked.record(events);
    item_view(locked, &board, item_id)
}

/// What the user asks of an item on their route.
enum UserRequest {
    /// An answer to a decision, a reply to a report or a done mark on an action, or one of them
    /// taken back.
    HandBack(Fields),
    /// To close a decision without answering it, or a report as read.
    Close,
    /// To type an input again whose message failed or was not confirmed.
    SendAgain,
}

impl UserRequest {
    fn from_body(body: &Fields) -> Result<Self, Error> {
        const HAND_BACK: [&str; 2] = ["done", "answer"];
        const CALLS: [&str; 2] = ["close", "sendAgain"];

        let Some((call, value)) = CALLS
            .into_iter()
            .find_map(|call| Some((call, body.get(call)?)))
        else {
            let given = HAND_BACK
                .into_iter()
                .filter_map(|key| Some((key.to_owned(), body.get(key)?.clone())))
                .collect();
            return Ok(Self::HandBack(given));
        };
        if HAND_BACK
            .into_iter()
            .chain(CALLS)
            .any(|key| key != call && body.contains_key(key))
        {
            return Err(Error::bad_request(format!(
                "{call} stands alone, so send it without done, answer, close or sendAgain"
            )));
        }
        if *value != Value::Bool(true) {
            return Err(Error::bad_request(format!("{call} can only be true")));
        }
        Ok(if call == "close" {
            Self::Close
        } else {
            Self::SendAgain
        })
    }
}

/// Takes what the user asks of an item: what they hand back on it, the closing of a decision or a
/// report, or that its input be typed again.
pub(crate) fn set_user_input(
    locked: &mut Locked<'_>,
    sid: &Id,
    item_id: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let request = UserRequest::from_body(body)?;
    let mut board = locked.load(sid)?;
    let item = ensure_item(&board, item_id)?;
    match request {
        UserRequest::HandBack(given) => {
            if item.kind() == Some("report") {
                check_is_reply(&item, item_id, &given)?;
            }
            hand_back(locked, sid, &mut board, item_id, given)
        }
        UserRequest::Close => close(locked, sid, &mut board, item_id),
        UserRequest::SendAgain => send_again(locked, sid, &mut board, item_id),
    }
}

/// Refuses what a report cannot be handed back with: all it takes is a reply, while it is open.
fn check_is_reply(report: &Item<&Fields>, item_id: &Id, given: &Fields) -> Result<(), Error> {
    if !report.is_open() {
        return Err(Error::conflict(format!(
            "item {item_id} is no open report, so it takes no reply"
        )));
    }
    if given.contains_key("done") {
        return Err(Error::conflict(format!(
            "item {item_id} is a report, so it cannot be marked done"
        )));
    }
    Ok(())
}

fn close(
    locked: &mut Locked<'_>,
    sid: &Id,
    board: &mut Board,
    item_id: &Id,
) -> Result<Value, Error> {
    let seq = locked.store().touch(board)?;
    let closed =
        typed_delivery::close_by_user(board, sid.as_str(), item_id.as_str(), &locked.stamp(), seq)?;
    locked.save(sid.as_str(), board)?;
    locked.record(closed.events);
    item_view(locked, board, item_id)
}

/// Makes the item's input due again. It is typed once the request is served.
fn send_again(
    locked: &mut Locked<'_>,
    sid: &Id,
    board: &mut Board,
    item_id: &Id,
) -> Result<Value, Error> {
    let now = epoch_seconds(locked.at());
    let again = typed_delivery::send_again(board, sid.as_str(), item_id.as_str(), now)?;
    locked.save(sid.as_str(), board)?;
    locked.record(again.events);
    item_view(locked, board, item_id)
}

/// Hands an action back as done for the user, on the word of an agent they gave the task to.
///
/// The agent may belong to any session or to none, so this is all it can do to a board: the
/// session that owns the item is given the hand-back as with a tick on the page, and checks
/// and closes the item itself.
pub(crate) fn mark_done_by_agent(
    locked: &mut Locked<'_>,
    sid: &Id,
    item_id: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let mut board = locked.load(sid)?;
    let item = ensure_item(&board, item_id)?;
    if item.kind() != Some("action") {
        return Err(Error::conflict(format!(
            "item {item_id} is no action, so it cannot be marked done"
        )));
    }
    if !item.is_open() {
        let status = item.status().unwrap_or_default();
        return Err(Error::conflict(format!(
            "item {item_id} is already {status}"
        )));
    }
    let note = body
        .get("note")
        .filter(|note| is_truthy(note))
        .map_or_else(String::new, |note| {
            let text = note
                .as_str()
                .map_or_else(|| python_repr(note), str::to_owned);
            python::strip(&text)
                .chars()
                .take(AGENT_NOTE_MAX_CHARS)
                .collect()
        });
    let mut given = Fields::new();
    given.insert("done".to_owned(), true.into());
    given.insert("by".to_owned(), "agent".into());
    if !note.is_empty() {
        given.insert("note".to_owned(), note.into());
    }
    hand_back(locked, sid, &mut board, item_id, given)
}

fn hand_back(
    locked: &mut Locked<'_>,
    sid: &Id,
    board: &mut Board,
    item_id: &Id,
    given: Fields,
) -> Result<Value, Error> {
    let seq = locked.store().touch(board)?;
    let handed = delivery::hand_back(
        board,
        sid.as_str(),
        item_id.as_str(),
        given,
        &locked.stamp(),
        seq,
    )?;
    locked.save(sid.as_str(), board)?;
    locked.record(handed.events);
    item_view(locked, board, item_id)
}

pub(super) fn item_view(locked: &Locked<'_>, board: &Board, item_id: &Id) -> Result<Value, Error> {
    locked
        .item_view(board, item_id.as_str())?
        .map(Value::Object)
        .ok_or_else(|| NoSuchItem(item_id.to_string()).into())
}

fn ensure_item<'a>(board: &'a Board, item_id: &Id) -> Result<Item<&'a Fields>, NoSuchItem> {
    board
        .item(item_id.as_str())
        .filter(|item| !item.is_former_deployment())
        .ok_or_else(|| NoSuchItem(item_id.to_string()))
}

/// Refuses options of a decision that the page could not draw as buttons.
fn check_options(options: &Value) -> Result<(), Error> {
    let drawable = options.as_array().is_some_and(|options| {
        options.iter().all(|option| {
            option.as_object().is_some_and(|option| {
                option
                    .get("label")
                    .and_then(Value::as_str)
                    .is_some_and(|label| !python::strip(label).is_empty())
                    && option.get("detail").is_none_or(Value::is_string)
            })
        })
    });
    if drawable {
        Ok(())
    } else {
        Err(Error::bad_request(
            r#"options must be a list of {"label": "...", "detail": "..."} objects, each with a label; detail is optional"#,
        ))
    }
}

/// What a write stores in each of the [`PLAN_ID_FIELDS`] it names.
fn plan_ids_to_store(written: &Fields) -> Result<Vec<(&'static str, Value)>, Error> {
    PLAN_ID_FIELDS
        .into_iter()
        .filter_map(|(field, of)| Some((field, of, written.get(field)?)))
        .map(|(field, of, value)| plan_id_to_store(field, of, value).map(|id| (field, id)))
        .collect()
}

/// What a written id of the plan stores: the id without the space around it, or null, which takes
/// the field off. A number is refused, since these ids are compared as text.
fn plan_id_to_store(field: &str, of: &str, value: &Value) -> Result<Value, Error> {
    const LINE_BREAKS: [char; 7] = [
        '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
    ];
    if value.is_null() {
        return Ok(Value::Null);
    }
    value
        .as_str()
        .map(python::strip)
        .filter(|id| {
            !id.is_empty() && !id.contains(LINE_BREAKS) && id.chars().count() <= PLAN_ID_MAX_CHARS
        })
        .map(Value::from)
        .ok_or_else(|| {
            Error::bad_request(format!(
                "{field} must be the id of {of} as text, one line, not empty and at most \
                 {PLAN_ID_MAX_CHARS} characters, or null to take it off"
            ))
        })
}

/// Refuses the write of an item that is a row of the deployments view, or that the write would make
/// one.
fn check_is_no_deployment(board: &Board, item_id: &Id, written: &Fields) -> Result<(), Error> {
    let stored = board
        .item(item_id.as_str())
        .and_then(|item| item.kind().map(str::to_owned));
    let kinds = [
        stored.as_deref(),
        written.get("kind").and_then(Value::as_str),
    ];
    if kinds.contains(&DEPLOYMENTS.item_kind) {
        return Err(Error::bad_request(ITEM_WRITE_REFUSAL));
    }
    Ok(())
}

/// The fields of an item with those of a write over them.
fn item_as_written(board: &Board, item_id: &Id, written: &Fields) -> Fields {
    let mut item = board
        .item(item_id.as_str())
        .map_or_default(|item| item.fields().clone());
    item.extend(written.clone());
    item
}

/// Refuses a write that gives an item a link without saying what it leads to. The link of a pull
/// request needs no name: the page calls it by the pull request. `item` is the item as the write
/// leaves it.
fn check_link_is_named(item: &Fields, written: &Fields) -> Result<(), Error> {
    let named = item.get("linkLabel").is_some_and(is_truthy);
    let exempt = item.get("kind").and_then(Value::as_str) == Some("pr");
    if written.get("url").is_some_and(is_truthy) && !named && !exempt {
        return Err(Error::bad_request(
            "say in linkLabel what the url leads to, so the page can name its link",
        ));
    }
    Ok(())
}

/// Refuses a write that offers for deploy, or takes back, what is no open pull request. `item` is
/// the item as the write leaves it.
fn check_offer(item: &Fields, item_id: &Id, written: &Fields) -> Result<(), Error> {
    let Some(ready) = written.get("deployReady") else {
        return Ok(());
    };
    if !ready.is_boolean() {
        return Err(Error::bad_request("deployReady must be true or false"));
    }
    let item = Item::new(item);
    if !item.is_open() || item.pull_request().is_none() {
        return Err(Error::conflict(format!(
            "item {item_id} is no open pull request of this session, so it cannot be offered for \
             deploy"
        )));
    }
    Ok(())
}
