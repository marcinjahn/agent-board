//! The messages the user writes in a session's message box.

use axum::http::StatusCode;
use board_core::board::Fields;
use board_core::events::PendingEvent;
use board_core::pause;
use serde_json::{Value, json};

use crate::error::Error;
use crate::handlers::pause::FROM;
use crate::routes::Id;
use crate::session_messages::MessageId;
use crate::state::Locked;

const TEXT_MAX_BYTES: usize = 100_000;

/// Queues a message for the session, `{"text": "…"}`, and answers its id. It takes the session
/// back to work, so it ends the session's pause, before anything is typed.
///
/// Neither the text nor a part of it is in an error or an event.
pub(crate) fn send(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let text = text_of(body)?;
    match accept(locked, sid, text) {
        Ok(id) => Ok(json!({ "id": id })),
        Err(refusal) => {
            if let Some((status @ StatusCode::CONFLICT, message)) = refusal.reply() {
                let refused = [
                    ("from", FROM.into()),
                    ("outcome", "refused".into()),
                    ("error", message.into()),
                    ("status", status.as_u16().into()),
                ];
                locked.record(event(sid, refused).into());
            }
            Err(refusal)
        }
    }
}

fn accept(locked: &mut Locked<'_>, sid: &Id, text: &str) -> Result<MessageId, Error> {
    let mut board = locked.load(sid)?;
    if !locked.store().is_live(sid.as_str())? {
        return Err(Error::conflict("this session is not running"));
    }
    if !board.link().is_some_and(|link| link.takes_deliveries) {
        return Err(Error::conflict(
            "the board cannot type messages into this session",
        ));
    }
    let messages = &locked.app().messages;
    if !messages.has_room(sid.as_str()) {
        return Err(Error::conflict(
            "too many messages already wait to be typed into this session",
        ));
    }
    let id = MessageId::random().map_err(Error::MessageId)?;
    let ended = pause::end(&mut board, sid.as_str());
    if ended.changed {
        locked.save(sid.as_str(), &board)?;
    }
    messages.accept(sid.as_str(), id.clone(), text, board.seq());
    let accepted = [
        ("message", id.as_str().into()),
        ("from", FROM.into()),
        ("outcome", "accepted".into()),
    ];
    locked.record(event(sid, accepted).into());
    locked.record(ended.events);
    Ok(id)
}

fn text_of(body: &Fields) -> Result<&str, Error> {
    let text = body
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::bad_request("text must be a string"))?;
    // Control characters are not typed, so a text of them alone is empty too.
    if text.chars().all(|c| c.is_whitespace() || c.is_control()) {
        return Err(Error::bad_request("the message is empty"));
    }
    if text.len() > TEXT_MAX_BYTES {
        return Err(Error::bad_request(format!(
            "the message is longer than {TEXT_MAX_BYTES} bytes"
        )));
    }
    Ok(text)
}

fn event(sid: &Id, more: impl IntoIterator<Item = (&'static str, Value)>) -> PendingEvent {
    let session = ("session", sid.as_str().into());
    PendingEvent::new("message_requested", [session].into_iter().chain(more))
}
