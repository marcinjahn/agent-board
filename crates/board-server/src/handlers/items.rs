use board_core::automatic_pr;
use board_core::board::{Board, Fields, ITEM_DERIVED, Item, NoSuchItem, without};
use board_core::commands;
use board_core::delivery;
use board_core::json::{is_truthy, python_repr};
use board_core::time::epoch_seconds;
use board_core::typed_delivery;
use serde_json::Value;

use crate::error::Error;
use crate::python;
use crate::routes::Id;
use crate::state::Locked;

/// How much of an agent's note on an action it marked done is kept, in characters.
const AGENT_NOTE_MAX_CHARS: usize = 500;

/// Writes the fields of an item that the server does not derive, on an item that is created if
/// the board has none by this id. The write confirms the input the item held, if it ends it.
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
    let mut board = locked.load(sid)?;
    check_link_is_named(&board, item_id, body)?;

    let stamp = locked.stamp();
    let mut item = item_or_new(&mut board, item_id);
    let was_open = item.is_open();
    let held = item.held_input(item_id.as_str())?;
    for (key, value) in without(body, &ITEM_DERIVED) {
        item.set(&key, value);
    }
    if was_open && !item.is_open() {
        item.set("resolvedAt", stamp.as_str());
    } else if item.is_open() {
        item.remove("resolvedAt");
        if !was_open {
            // The hand-back was dealt with when the item closed. Open again, it asks anew.
            item.remove("user");
        }
    }
    item.set_updated_at(&stamp);
    let held_now = item.held_input(item_id.as_str())?;
    board.session_mut().set_updated_at(&stamp);
    let seq = locked.store().touch(&mut board)?;
    item_or_new(&mut board, item_id).set_seq(seq);
    automatic_pr::give_way(&mut board, item_id.as_str());

    let confirmed = held
        .map(|held| delivery::confirm(&mut board, sid.as_str(), &held, held_now.as_ref()).events);
    locked.save(sid.as_str(), &board)?;
    if let Some(events) = confirmed {
        locked.record(events);
    }
    item_view(locked, &board, item_id)
}

/// What the user asks of an item on their route.
enum UserRequest {
    /// An answer to a decision or a done mark on an action, or either taken back.
    HandBack(Fields),
    /// To close a decision without answering it.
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

/// Takes what the user asks of an item: what they hand back on it, the closing of a decision, or
/// that its input be typed again.
pub(crate) fn set_user_input(
    locked: &mut Locked<'_>,
    sid: &Id,
    item_id: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let request = UserRequest::from_body(body)?;
    let mut board = locked.load(sid)?;
    ensure_item(&board, item_id)?;
    match request {
        UserRequest::HandBack(given) => hand_back(locked, sid, &mut board, item_id, given),
        UserRequest::Close => close(locked, sid, &mut board, item_id),
        UserRequest::SendAgain => send_again(locked, sid, &mut board, item_id),
    }
}

fn close(
    locked: &mut Locked<'_>,
    sid: &Id,
    board: &mut Board,
    item_id: &Id,
) -> Result<Value, Error> {
    let seq = locked.store().touch(board)?;
    let closed = typed_delivery::close_decision(
        board,
        sid.as_str(),
        item_id.as_str(),
        &locked.stamp(),
        seq,
    )?;
    locked.save(sid.as_str(), board)?;
    locked.record(closed.events);
    item_view(locked, board, item_id)
}

/// Makes the item's input due again. It is typed once the request is served, unless a watcher
/// takes it by then.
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
/// session that owns the item is woken with the hand-back as with a tick on the page, and checks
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

fn item_view(locked: &Locked<'_>, board: &Board, item_id: &Id) -> Result<Value, Error> {
    locked
        .item_view(board, item_id.as_str())?
        .map(Value::Object)
        .ok_or_else(|| NoSuchItem(item_id.to_string()).into())
}

fn ensure_item<'a>(board: &'a Board, item_id: &Id) -> Result<Item<&'a Fields>, NoSuchItem> {
    board
        .item(item_id.as_str())
        .ok_or_else(|| NoSuchItem(item_id.to_string()))
}

/// The item of the board, which is added as an open one if the board has none by this id.
fn item_or_new<'a>(board: &'a mut Board, item_id: &Id) -> Item<&'a mut Fields> {
    if board.item(item_id.as_str()).is_none() {
        let mut fresh = Fields::new();
        fresh.insert("status".to_owned(), "open".into());
        board.insert_item(item_id.as_str(), Item::new(fresh));
    }
    board
        .item_mut(item_id.as_str())
        .unwrap_or_else(|| unreachable!("the item is on the board"))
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

/// Refuses a write that gives an item a link without saying what it leads to. The link of a pull
/// request or a deployment needs no name: the page calls it by the pull request.
fn check_link_is_named(board: &Board, item_id: &Id, written: &Fields) -> Result<(), Error> {
    let mut item = board
        .item(item_id.as_str())
        .map_or_default(|item| item.fields().clone());
    item.extend(written.clone());
    let named = item.get("linkLabel").is_some_and(is_truthy);
    let exempt = matches!(
        item.get("kind").and_then(Value::as_str),
        Some("pr" | "deploy")
    );
    if written.get("url").is_some_and(is_truthy) && !named && !exempt {
        return Err(Error::bad_request(
            "say in linkLabel what the url leads to, so the page can name its link",
        ));
    }
    Ok(())
}
