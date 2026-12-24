//! What the user hands back to a session, and how the session confirms it.
//!
//! The board keeps, for every input a session was sent or has confirmed, how far it got as a
//! [`Delivery`] filed under the input's key. Input with another `ref` on the same item starts a
//! fresh delivery. An input reaches the session as a typed message; see
//! [`typed_delivery`](crate::typed_delivery). It is confirmed in one of two ways:
//!
//! 1. A write of the session confirms the input its item held when the write ends that input, so
//!    that the item no longer holds it. See [`confirm`].
//! 2. While the item still holds the input, only the mark of its message confirms it, or the
//!    user, who closes the item.
//!
//! Every operation here changes a loaded board and returns an [`Applied`], which says whether the
//! board changed and lists the events that tell of it. The caller holds the board-write lock,
//! saves a changed board and only then records the events. Nothing here reads a clock: the caller
//! passes the time.

use std::borrow::Borrow;

use serde_json::Value;

use crate::board::{Board, Delivery, Fields, Input, NoSuchItem, TypedRecord, User};
use crate::events::{PendingEvent, PendingEvents};

/// What an operation did to a board: its result, whether the board changed and must be saved,
/// and the events to record once it is.
#[derive(Debug, Clone, PartialEq)]
#[must_use = "a changed board must be saved, and its events recorded after that"]
pub struct Applied<T = ()> {
    pub value: T,
    pub changed: bool,
    pub events: PendingEvents,
}

impl<T> Applied<T> {
    pub(crate) const fn unchanged(value: T) -> Self {
        Self {
            value,
            changed: false,
            events: PendingEvents::new(),
        }
    }
}

impl Applied {
    /// An operation that changed the board, which `event` tells of.
    pub(crate) fn changed(event: PendingEvent) -> Self {
        Self {
            value: (),
            changed: true,
            events: event.into(),
        }
    }
}

/// How the session can have seen an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// It was typed into the session as a message.
    Typed,
}

impl Seen {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Typed => "typed",
        }
    }
}

impl<F: Borrow<Fields>> Delivery<F> {
    /// How the session can have seen the input, if it can have.
    #[must_use]
    pub fn how_seen(&self) -> Option<Seen> {
        (self.typed() == Some(TypedRecord::Sent)).then_some(Seen::Typed)
    }
}

pub(crate) fn reference(reference: Option<i64>) -> Value {
    reference.map_or(Value::Null, Value::from)
}

/// Notes that a write of the session to an item confirmed the input the item held before it,
/// `held`; `held_now` is the input the item holds after it.
///
/// Only a write that ends the input confirms it: one that closes the item, opens an action or a
/// decision anew, or takes a deploy request out of `requested`. A write that leaves the input in
/// place, such as one of a `note`, is no sign that the session knows of it: its message may still
/// wait behind other work, and the mark of the message tells when it arrived.
pub fn confirm(board: &mut Board, sid: &str, held: &Input, held_now: Option<&Input>) -> Applied {
    let delivered = board.delivery(held);
    if delivered.confirmed() || held_now == Some(held) {
        return Applied::unchanged(());
    }
    let seen = delivered.how_seen();
    Applied::changed(confirm_as_seen(board, sid, held, delivered, seen))
}

/// Files `delivered`, the delivery of `input`, as confirmed, and returns the event that tells of
/// it.
pub(crate) fn confirm_as_seen(
    board: &mut Board,
    sid: &str,
    input: &Input,
    delivered: Delivery,
    seen: Option<Seen>,
) -> PendingEvent {
    let mut confirmed = delivered;
    confirmed.set("confirmed", true);
    board.set_delivery(&input.key(), confirmed);
    PendingEvent::new(
        "confirmed",
        [
            ("session", sid.into()),
            ("item", input.item.as_str().into()),
            ("ref", reference(input.reference)),
            ("input", input.kind.as_str().into()),
            (
                "seen",
                seen.map_or(Value::Null, |seen| seen.as_str().into()),
            ),
        ],
    )
}

/// Stores what the user `given` back on an item, at `at`, the ISO time of the write, under `seq`,
/// the number `Store::touch` gave the write. The board always changes; it is recorded as
/// `handed_back` when it answers a decision or marks an action done.
///
/// # Errors
///
/// Returns [`NoSuchItem`] when the board holds no such item.
pub fn hand_back(
    board: &mut Board,
    sid: &str,
    item_id: &str,
    given: Fields,
    at: &str,
    seq: i64,
) -> Result<Applied, NoSuchItem> {
    let mut item = board
        .item_mut(item_id)
        .ok_or_else(|| NoSuchItem(item_id.to_owned()))?;
    let by = given.get("by").cloned();
    let mut user = given;
    user.insert("at".to_owned(), at.into());
    user.insert("seq".to_owned(), seq.into());
    let user = User::new(user);
    let completes = user.completes(item.kind());
    item.set("user", Value::Object(user.into_fields()));

    let mut events = PendingEvents::new();
    if completes {
        let mut fields = vec![
            ("session", sid.into()),
            ("item", item_id.into()),
            ("ref", seq.into()),
            ("kind", item.get("kind").cloned().unwrap_or(Value::Null)),
        ];
        fields.extend(by.map(|by| ("by", by)));
        events.push(PendingEvent::new("handed_back", fields));
    }
    Ok(Applied {
        value: (),
        changed: true,
        events,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::board::InputKind;

    fn board(value: Value) -> Board {
        Board::from_value(value).expect("test input is a session board")
    }

    fn object(value: Value) -> Fields {
        let Value::Object(fields) = value else {
            panic!("test input is an object");
        };
        fields
    }

    fn stored(board: &Board, key: &str) -> Value {
        Value::Object(board.stored_delivery(key).expect("stored").fields().clone())
    }

    fn hand_back_input(item: &str, reference: i64) -> Input {
        Input {
            item: item.into(),
            kind: InputKind::HandBack,
            reference: Some(reference),
        }
    }

    fn board_with_input() -> Board {
        board(json!({
            "version": 1,
            "seq": 9,
            "session": {"title": "S"},
            "items": {
                "pick": {
                    "kind": "decision", "status": "open",
                    "user": {"answer": "A", "at": "2026-12-15T10:00:00Z", "seq": 3},
                },
                "deploy-r-1": {
                    "kind": "deploy", "status": "open", "deployState": "requested",
                    "requestSeq": 5, "url": "https://github.com/example-org/r/pull/1",
                },
            },
            "deliveries": {},
        }))
    }

    #[test]
    fn a_hand_back_never_seen_is_confirmed_only_by_a_write_that_ends_it() {
        let mut board = board_with_input();
        let held = hand_back_input("pick", 3);

        let note = confirm(&mut board, "s1", &held, Some(&held));
        assert_eq!(note, Applied::unchanged(()));
        assert!(board.stored_delivery("pick").is_none());

        let closed = confirm(&mut board, "s1", &held, None);
        assert!(closed.changed);
        assert_eq!(stored(&board, "pick"), json!({"ref": 3, "confirmed": true}));
        assert_eq!(
            closed.events,
            PendingEvent::new(
                "confirmed",
                [
                    ("session", json!("s1")),
                    ("item", json!("pick")),
                    ("ref", json!(3)),
                    ("input", json!("hand_back")),
                    ("seen", Value::Null),
                ],
            )
            .into()
        );
        assert_eq!(
            confirm(&mut board, "s1", &held, None),
            Applied::unchanged(())
        );
    }

    #[test]
    fn a_typed_hand_back_is_confirmed_only_by_a_write_that_ends_it() {
        let mut board = board_with_input();
        let held = hand_back_input("pick", 3);
        let typed = json!({"ref": 3, "confirmed": false, "typed": "sent", "typedAt": 1000.0});
        board.set_delivery("pick", Delivery::new(object(typed.clone())));

        let note = confirm(&mut board, "s1", &held, Some(&held));
        assert_eq!(note, Applied::unchanged(()));
        assert_eq!(stored(&board, "pick"), typed);

        let closed = confirm(&mut board, "s1", &held, None);
        assert_eq!(stored(&board, "pick")["confirmed"], true);
        let event = closed.events.iter().next().expect("event");
        assert_eq!(event.fields()[4], ("seen", json!("typed")));
    }

    #[test]
    fn a_deploy_request_is_confirmed_only_by_a_write_that_ends_it() {
        let mut board = board_with_input();
        let held = Input {
            item: "deploy-r-1".into(),
            kind: InputKind::Request,
            reference: Some(5),
        };

        assert!(!confirm(&mut board, "s1", &held, Some(&held)).changed);
        assert!(board.stored_delivery("deploy-r-1#request").is_none());

        let ended = confirm(&mut board, "s1", &held, None);
        assert!(ended.changed);
        assert_eq!(
            stored(&board, "deploy-r-1#request"),
            json!({"ref": 5, "confirmed": true})
        );
        let event = ended.events.iter().next().expect("event");
        assert_eq!(event.fields()[3], ("input", json!("request")));
    }

    #[test]
    fn a_hand_back_is_stored_with_its_time_and_number_and_recorded() {
        let mut board = board(json!({
            "session": {},
            "items": {"todo": {"kind": "action", "status": "open", "user": {"done": false}, "title": "T"}},
        }));
        let given = object(json!({"done": true, "by": "agent", "note": "n"}));

        let applied = hand_back(&mut board, "s1", "todo", given, "2026-12-15T10:00:00Z", 12)
            .expect("item exists");

        assert!(applied.changed);
        let item = board.item("todo").expect("item");
        assert_eq!(
            Value::Object(item.fields().clone()),
            json!({
                "kind": "action", "status": "open",
                "user": {"done": true, "by": "agent", "note": "n", "at": "2026-12-15T10:00:00Z", "seq": 12},
                "title": "T",
            })
        );
        assert_eq!(
            applied.events,
            PendingEvent::new(
                "handed_back",
                [
                    ("session", json!("s1")),
                    ("item", json!("todo")),
                    ("ref", json!(12)),
                    ("kind", json!("action")),
                    ("by", json!("agent")),
                ],
            )
            .into()
        );
    }

    #[test]
    fn taking_a_hand_back_back_is_stored_but_not_recorded() {
        let mut board = board(json!({
            "session": {},
            "items": {"pick": {"kind": "decision", "status": "open"}},
        }));

        let applied = hand_back(
            &mut board,
            "s1",
            "pick",
            object(json!({"answer": ""})),
            "2026-12-15T10:00:00Z",
            3,
        )
        .expect("item exists");

        assert!(applied.changed);
        assert!(applied.events.is_empty());
        assert_eq!(
            board
                .item("pick")
                .expect("item")
                .user()
                .expect("user")
                .seq(),
            Some(3)
        );
        assert_eq!(
            hand_back(&mut board, "s1", "missing", Fields::new(), "t", 4),
            Err(NoSuchItem("missing".into()))
        );
    }
}
