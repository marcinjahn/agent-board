use std::sync::Arc;

use board_core::board::{Board, Fields};
use board_core::events::{PendingEvent, PendingEvents};
use board_core::json::is_truthy;
use board_core::paused_and_silenced;
use board_core::session_tag::{self, SessionTag};
use serde_json::Value;

use crate::error::Error;
use crate::handlers::pause;
use crate::python;
use crate::routes::Id;
use crate::state::{AppState, Locked};
use crate::tag_edge;

const FINISHED_EVENT: &str = "session_finished";
/// The most characters of the line a session says its work is complete with.
const FINISHED_NOTE_MAX_CHARS: usize = 500;

pub(crate) fn get(locked: &mut Locked<'_>, sid: &Id) -> Result<Value, Error> {
    let board = locked.load(sid)?;
    view(locked, sid, &board)
}

/// Stores that the session's work is complete, with the line `note` if it holds one, until the
/// session's next turn begins.
pub(crate) fn finish(locked: &mut Locked<'_>, sid: &Id, body: &Fields) -> Result<Value, Error> {
    let note = match body.get("note") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => one_line(text),
        Some(_) => return Err(Error::bad_request("note must be a text")),
    };
    let mut board = locked.load(sid)?;
    let mut session = board.session_mut();
    session.set_finished(&locked.stamp_millis(), note.as_deref());
    session.set_updated_at(&locked.stamp());
    locked.store().touch(&mut board)?;
    locked.save(sid.as_str(), &board)?;
    locked.record(PendingEvents::from(PendingEvent::new(
        FINISHED_EVENT,
        [("session", sid.as_str().into())],
    )));
    view(locked, sid, &board)
}

/// `text` as one line, cut to [`FINISHED_NOTE_MAX_CHARS`]; `None` when it is blank.
fn one_line(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .split(['\r', '\n'])
        .filter(|line| !line.is_empty())
        .collect();
    let line: String = python::strip(&lines.join(" "))
        .chars()
        .take(FINISHED_NOTE_MAX_CHARS)
        .collect();
    (!line.is_empty()).then_some(line)
}

/// Archives the session, or brings it back with `archived: false`.
pub(crate) fn set_archived(
    locked: &mut Locked<'_>,
    sid: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let mut board = locked.load(sid)?;
    let archived = body.get("archived").is_none_or(is_truthy);
    board.session_mut().set("archived", archived);
    locked.save(sid.as_str(), &board)?;
    view(locked, sid, &board)
}

/// Drops what the board says of the session's window, for every device.
pub(crate) fn dismiss_window_notice(
    locked: &mut Locked<'_>,
    sid: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    if body.len() != 1 || body.get("dismissed") != Some(&Value::Bool(true)) {
        return Err(Error::bad_request(
            "the request must be {\"dismissed\": true}",
        ));
    }
    let board = locked.load(sid)?;
    if let Some(link) = board.link() {
        locked.app().starting.dismiss_window_notice(&link);
    }
    view(locked, sid, &board)
}

/// Silences the session, or ends that with `silenced: false`.
pub(crate) fn set_silenced(
    locked: &mut Locked<'_>,
    sid: &Id,
    body: &Fields,
) -> Result<Value, Error> {
    let silenced = pause::flag(body, "silenced")?;
    let mut board = locked.load(sid)?;
    let set = paused_and_silenced::set_silenced(&mut board, sid.as_str(), silenced, locked.at());
    if set.changed {
        locked.save(sid.as_str(), &board)?;
        locked.record(
            PendingEvent::new(
                "silence_changed",
                [
                    ("session", sid.as_str().into()),
                    ("from", pause::FROM.into()),
                    (
                        "outcome",
                        if silenced { "silenced" } else { "ended" }.into(),
                    ),
                ],
            )
            .into(),
        );
    }
    view(locked, sid, &board)
}

/// Gives the session a session tag, or takes it away with `tag: null`. Its session host is told of
/// a change in the background, so the answer does not depend on it.
pub(crate) async fn set_tag(app: Arc<AppState>, sid: Id, body: &Fields) -> Result<Value, Error> {
    let tag = asked_tag(body)?;
    let tagged = sid.clone();
    let (changed, reply) = app
        .with_lock(move |locked| {
            let mut board = locked.load(&tagged)?;
            let changed = store_tag(locked, &tagged, &mut board, tag)?;
            Ok((changed, view(locked, &tagged, &board)))
        })
        .await?;
    if changed {
        tag_edge::start(&app, sid);
    }
    reply
}

/// Tells whether that changed the board.
fn store_tag(
    locked: &Locked<'_>,
    sid: &Id,
    board: &mut Board,
    tag: Option<SessionTag>,
) -> Result<bool, Error> {
    let changed = session_tag::set(board, tag);
    if changed {
        locked.save(sid.as_str(), board)?;
        locked.record(
            PendingEvent::new(
                "tag_changed",
                [
                    ("session", sid.as_str().into()),
                    ("from", pause::FROM.into()),
                    ("tag", tag.map(SessionTag::word).into()),
                ],
            )
            .into(),
        );
    }
    Ok(changed)
}

fn asked_tag(body: &Fields) -> Result<Option<SessionTag>, Error> {
    let asked = match body.get("tag") {
        Some(Value::Null) => Some(None),
        Some(Value::String(word)) => SessionTag::from_word(word).map(Some),
        _ => None,
    };
    asked.filter(|_| body.len() == 1).ok_or_else(|| {
        Error::bad_request(
            "the request must be {\"tag\": \"<a session tag>\"} or {\"tag\": null}",
        )
    })
}

pub(super) fn view(locked: &Locked<'_>, sid: &Id, board: &Board) -> Result<Value, Error> {
    Ok(Value::Object(locked.view(sid.as_str(), board)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_note_is_one_line() {
        assert_eq!(
            one_line(" shipped\r\nand\n\ntested\r ").as_deref(),
            Some("shipped and tested")
        );
    }

    #[test]
    fn a_blank_finished_note_is_none() {
        for text in ["", "  ", "\n\r\n\t"] {
            assert_eq!(one_line(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_long_finished_note_is_cut_by_characters() {
        let longest = "ż".repeat(FINISHED_NOTE_MAX_CHARS);

        assert_eq!(one_line(&format!("{longest}é")), Some(longest));
    }
}
