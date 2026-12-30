//! Typed delivery: handing an input to its session as a message its session host types, for a
//! session whose [`Link`](crate::board::Link) says it takes deliveries.
//!
//! What is kept of it stands in the input's [`Delivery`]: `{ref, confirmed, typed?, typedAt?}`.
//! `typed` is `sent` or `failed`, and `typedAt` when it was sent, in epoch seconds.
//!
//! 1. Due is a hand-back or a deploy request that is unconfirmed and was not typed.
//! 2. A send is recorded before its first byte is written, so that nothing is typed twice,
//!    whatever stops in between. One that then fails is recorded as failed. Neither is sent again
//!    unless the user asks for it.
//! 3. The message ends in the input's [delivery mark](crate::delivery_mark). A prompt that holds
//!    the mark confirms the input, however late and even if the send seemed to fail, and closes
//!    the item of a hand-back. The row of a request stays open and `requested` until its session
//!    takes it up. The mark of an input the item no longer holds does nothing.
//! 4. The message of a request names only the address of a pull request as the server parsed it,
//!    and the row that address belongs to. A request whose row holds no such address is not due.
//!
//! The operations follow the conventions of [`delivery`](crate::delivery): the caller holds the
//! board-write lock, saves a changed board and only then records the events, and passes the time.

use std::borrow::Borrow;
use std::time::Duration;

use serde_json::Value;

use crate::board::{
    Board, Delivery, Fields, Input, InputKind, Item, MalformedItem, NoSuchItem, TypedRecord,
    without,
};
use crate::delivery::{Applied, Seen, confirm_as_seen, reference};
use crate::delivery_mark::{mark, without_marks};
use crate::deployments;
use crate::events::PendingEvent;
use crate::json::to_compact_text;
use crate::pull_request::PullRequest;

/// How long a message may be on its way before it stands as unconfirmed.
pub const CONFIRMED_WITHIN: Duration = Duration::from_secs(30);

/// What the message of a deploy request says of its deployment.
pub(crate) const DEPLOY_REQUESTED: &str = "deploy requested";

const CLOSED_BY_USER: &str = "closed by the user";

/// The fields of a delivery that tell of its typed message.
const RECORD: [&str; 2] = ["typed", "typedAt"];

/// How far the typed delivery of an input got, as the API shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedState {
    Sending,
    Delivered,
    Failed,
    /// Sent, and not confirmed within [`CONFIRMED_WITHIN`].
    Unconfirmed,
}

impl TypedState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sending => "sending",
            Self::Delivered => "delivered",
            Self::Failed => "failed",
            Self::Unconfirmed => "unconfirmed",
        }
    }
}

impl<F: Borrow<Fields>> Delivery<F> {
    /// How far the input's typed delivery got at `now`, in epoch seconds, or `None` if it was
    /// not typed.
    #[must_use]
    pub fn typed_state(&self, now: f64) -> Option<TypedState> {
        let typed = self.typed()?;
        Some(if self.confirmed() {
            TypedState::Delivered
        } else if typed == TypedRecord::Failed {
            TypedState::Failed
        } else if now - self.typed_at() < CONFIRMED_WITHIN.as_secs_f64() {
            TypedState::Sending
        } else {
            TypedState::Unconfirmed
        })
    }

    /// The delivery as if the input had not been typed.
    #[must_use]
    pub(crate) fn untyped(&self) -> Delivery {
        Delivery::new(without(self.fields(), &RECORD))
    }
}

/// The inputs due for typed delivery, in the order the user gave them. None are while the session
/// takes no deliveries.
///
/// # Errors
///
/// Returns [`MalformedItem`] when the input of an item cannot be told.
pub fn due(board: &Board) -> Result<Vec<Input>, MalformedItem> {
    if !board.link().is_some_and(|link| link.takes_deliveries) {
        return Ok(Vec::new());
    }
    let mut due: Vec<Input> = board
        .pending_inputs()?
        .into_iter()
        .filter(|(input, delivery)| {
            // Without a number the input has no mark that could confirm it.
            input.reference.is_some()
                // One without a message would hold up those behind it.
                && (input.kind == InputKind::HandBack || requested_pull(board, input).is_some())
                && delivery.typed().is_none()
        })
        .map(|(input, _)| input)
        .collect();
    due.sort_by_key(|input| input.reference);
    Ok(due)
}

/// The pull request a deploy request asks for.
fn requested_pull(board: &Board, request: &Input) -> Option<PullRequest> {
    deployments::pull_request_of(&request.item, &board.item(&request.item)?)
}

/// The message that gives the session `sid` an input its item holds, with the input's mark at the
/// end. `None` for any other input, and for a request that names no pull request.
///
/// # Errors
///
/// Returns [`MalformedItem`] when the input of the item cannot be told.
pub fn message(board: &Board, sid: &str, input: &Input) -> Result<Option<String>, MalformedItem> {
    let Some(item) = board.item(&input.item) else {
        return Ok(None);
    };
    if item.held_input(&input.item)?.as_ref() != Some(input) {
        return Ok(None);
    }
    let text = match input.kind {
        InputKind::HandBack => hand_back_text(&input.item, &item),
        InputKind::Request => requested_pull(board, input)
            .map(|pull| deployment_text(DEPLOY_REQUESTED, &pull.url(), &input.item)),
    };
    Ok(text
        .zip(input.reference)
        .map(|(text, reference)| format!("{text} {}", mark(sid, reference))))
}

/// What a message about one deployment says: `what`, which is fixed words, the address as the
/// server parsed it and the deployment's id.
pub(crate) fn deployment_text(what: &str, url: &str, id: &str) -> String {
    format!("Board: {what}: {url} (deployment {id})")
}

/// What the message of a hand-back says.
fn hand_back_text(item_id: &str, item: &Item<&Fields>) -> Option<String> {
    let user = item.user()?;
    let title = item
        .title()
        .map(one_line)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| item_id.to_owned());
    let named = format!("\"{title}\" (item {item_id})");
    let answer = || user.get("answer").map_or_default(typed_text);
    Some(if item.kind() == Some("decision") {
        format!("Board: my answer to {named}: {}", answer())
    } else if item.kind() == Some("report") {
        format!("Board: my reply to {named}: {}", answer())
    } else if user.get("by").and_then(Value::as_str) == Some("agent") {
        let note = user.get("note").map_or_default(typed_text);
        if note.trim().is_empty() {
            format!("Board: an agent marked {named} as done.")
        } else {
            format!("Board: an agent marked {named} as done: {note}")
        }
    } else {
        format!("Board: I have done {named}.")
    })
}

/// The text of a value without the control characters that would end the paste it is typed as or
/// act on the terminal.
fn typed_text(value: &Value) -> String {
    value.as_str().map_or_else(
        || without_control_characters(&to_compact_text(value)),
        without_control_characters,
    )
}

fn without_control_characters(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

/// What is typed for a message the user wrote in the message box of a session, with `mark` at the
/// end. It does not begin as the answer to an item does, since the session is to answer it.
#[must_use]
pub fn user_message(text: &str, mark: &str) -> String {
    // The filter first, as a control character inside a mark would hide it.
    let text = without_marks(&without_control_characters(text));
    format!("Message from the user, sent from the board (answer with a report): {text} {mark}")
}

fn one_line(text: &str) -> String {
    let printable: String = text
        .chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .collect();
    printable.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Records that `input` is sent at `now`, in epoch seconds, as `typed_sent`. The board is
/// unchanged, and nothing may be sent, when the input is not [`due`] any more.
///
/// # Errors
///
/// Returns [`MalformedItem`] when the input of an item cannot be told.
pub fn record_sent(
    board: &mut Board,
    sid: &str,
    input: &Input,
    now: f64,
) -> Result<Applied, MalformedItem> {
    if !due(board)?.contains(input) {
        return Ok(Applied::unchanged(()));
    }
    let mut sent = board.delivery(input);
    sent.set("typed", TypedRecord::Sent.as_str());
    sent.set("typedAt", now);
    board.set_delivery(&input.key(), sent);
    Ok(Applied::changed(event("typed_sent", sid, input)))
}

/// Records that sending `input` failed, as `typed_failed`. The board is unchanged unless the
/// input stands as sent and unconfirmed: its mark may have come back all the same.
pub fn record_failed(board: &mut Board, sid: &str, input: &Input) -> Applied {
    let mut failed = board.delivery(input);
    if failed.typed() != Some(TypedRecord::Sent) || failed.confirmed() {
        return Applied::unchanged(());
    }
    failed.set("typed", TypedRecord::Failed.as_str());
    board.set_delivery(&input.key(), failed);
    Applied::changed(event("typed_failed", sid, input))
}

/// Confirms the typed inputs whose mark is among `marks`, which a prompt of the session `sid`
/// held, and closes the items of the hand-backs among them. `at` is the ISO time of the write and
/// `seq` the number `Store::touch` gave it. Each is recorded as `confirmed`.
///
/// # Errors
///
/// Returns [`MalformedItem`] when the input of an item cannot be told; the board is unchanged.
pub fn confirm_by_marks(
    board: &mut Board,
    sid: &str,
    marks: &[String],
    at: &str,
    seq: i64,
) -> Result<Applied, MalformedItem> {
    let marked: Vec<(Input, Delivery)> = board
        .pending_inputs()?
        .into_iter()
        .filter(|(input, delivery)| {
            delivery.typed().is_some()
                && input
                    .reference
                    .is_some_and(|reference| marks.contains(&mark(sid, reference)))
        })
        .collect();
    let mut applied = Applied::unchanged(());
    for (input, delivery) in marked {
        if input.kind == InputKind::HandBack {
            close(board, &input.item, at, seq);
        }
        applied.events.push(confirm_as_seen(
            board,
            sid,
            &input,
            delivery,
            Some(Seen::Typed),
        ));
        applied.changed = true;
    }
    Ok(applied)
}

/// Marks an item done, if the board holds it.
fn close(board: &mut Board, item_id: &str, at: &str, seq: i64) {
    if let Some(mut item) = board.item_mut(item_id) {
        item.set_status("done");
        item.set("resolvedAt", at);
        item.set_updated_at(at);
        item.set_seq(seq);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloseError {
    #[error(transparent)]
    NoSuchItem(#[from] NoSuchItem),
    #[error("item {0} is no open decision or report, so it cannot be closed")]
    NotClosable(String),
}

/// Closes a decision the user gives no answer to, or a report they have read: its session is told
/// nothing. `at` is the ISO time of the write and `seq` the number `Store::touch` gave it. It is
/// recorded as `closed_by_user` or `report_read`, with the `ref` of the answer the item held, if
/// any. Only the decision is given a note, since a report is meant to end this way.
///
/// # Errors
///
/// Returns [`CloseError`] unless the board holds the item and it is an open decision or report.
pub fn close_by_user(
    board: &mut Board,
    sid: &str,
    item_id: &str,
    at: &str,
    seq: i64,
) -> Result<Applied, CloseError> {
    let item = board
        .item(item_id)
        .ok_or_else(|| NoSuchItem(item_id.to_owned()))?;
    let (recorded_as, note) = match item.kind() {
        Some("decision") if item.is_open() => ("closed_by_user", Some(CLOSED_BY_USER)),
        Some("report") if item.is_open() => ("report_read", None),
        _ => return Err(CloseError::NotClosable(item_id.to_owned())),
    };
    let input = Input {
        item: item_id.to_owned(),
        kind: InputKind::HandBack,
        reference: item.user().and_then(|user| user.seq()),
    };
    close(board, item_id, at, seq);
    if let Some((mut item, note)) = board.item_mut(item_id).zip(note) {
        item.set("note", note);
    }
    Ok(Applied::changed(event(recorded_as, sid, &input)))
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendAgainError {
    #[error(transparent)]
    NoSuchItem(#[from] NoSuchItem),
    #[error(transparent)]
    Malformed(#[from] MalformedItem),
    #[error("item {0} has no failed or unconfirmed message to send again")]
    NothingToSendAgain(String),
}

/// Forgets that the input of an item was typed, so that it is due again under the same `ref`.
/// `now` is in epoch seconds. It is recorded as `sent_again`.
///
/// # Errors
///
/// Returns [`SendAgainError`] unless the message with the item's input failed or is unconfirmed
/// at `now`.
pub fn send_again(
    board: &mut Board,
    sid: &str,
    item_id: &str,
    now: f64,
) -> Result<Applied, SendAgainError> {
    let input = board
        .item(item_id)
        .ok_or_else(|| NoSuchItem(item_id.to_owned()))?
        .held_input(item_id)?
        .ok_or_else(|| SendAgainError::NothingToSendAgain(item_id.to_owned()))?;
    let delivery = board.delivery(&input);
    if !matches!(
        delivery.typed_state(now),
        Some(TypedState::Failed | TypedState::Unconfirmed)
    ) {
        return Err(SendAgainError::NothingToSendAgain(item_id.to_owned()));
    }
    board.set_delivery(&input.key(), delivery.untyped());
    Ok(Applied::changed(event("sent_again", sid, &input)))
}

fn event(name: &'static str, sid: &str, input: &Input) -> PendingEvent {
    PendingEvent::new(
        name,
        [
            ("session", sid.into()),
            ("item", input.item.as_str().into()),
            ("ref", reference(input.reference)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::board::Link;
    use crate::delivery::{confirm, hand_back};
    use crate::delivery_mark::find;
    use crate::events::PendingEvents;
    use crate::item_write::{Write, write_fields};

    const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
    const NOW: f64 = 1000.0;
    const STAMP: &str = "2026-12-15T10:05:00Z";
    const SEQ: i64 = 20;

    fn object(value: Value) -> Fields {
        let Value::Object(fields) = value else {
            panic!("test input is an object");
        };
        fields
    }

    fn hand_back_input(item: &str, reference: i64) -> Input {
        Input {
            item: item.to_owned(),
            kind: InputKind::HandBack,
            reference: Some(reference),
        }
    }

    /// The board of a session that takes deliveries, with those items.
    fn board_with(items: &Value) -> Board {
        let mut board = Board::from_value(json!({
            "version": 1, "seq": 9, "session": {"title": "S"}, "items": items, "deliveries": {},
        }))
        .expect("test input is a board");
        board.set_link(&Link {
            name: "work".to_owned(),
            program_pid: 1,
            location: "host".to_owned(),
            cwd: "/".to_owned(),
            takes_deliveries: true,
        });
        board
    }

    /// An action handed back before the decision that stands first, a deploy request and an item
    /// that still waits for the user.
    fn board() -> Board {
        board_with(&json!({
            "pick": {
                "kind": "decision", "status": "open", "title": "Which?",
                "user": {"answer": "A", "at": "2026-12-15T10:00:00Z", "seq": 4},
            },
            "todo": {
                "kind": "action", "status": "open", "title": "Log in",
                "user": {"done": true, "at": "2026-12-15T10:00:00Z", "seq": 3},
            },
            "deploy": {
                "kind": "deploy", "status": "open", "deployState": "requested", "requestSeq": 2,
            },
            "waiting": {"kind": "decision", "status": "open", "title": "Later?"},
        }))
    }

    fn pick() -> Input {
        hand_back_input("pick", 4)
    }

    fn send(board: &mut Board, input: &Input) {
        let applied = record_sent(board, SID, input, NOW).expect("well-formed items");
        assert!(applied.changed, "{input:?}");
    }

    fn give_mark(board: &mut Board, reference: i64) -> Applied {
        confirm_by_marks(board, SID, &[mark(SID, reference)], STAMP, SEQ)
            .expect("well-formed items")
    }

    fn typed(board: &Board, item: &str, now: f64) -> Option<String> {
        board
            .item_view(item, now)
            .expect("a well-formed item")
            .expect("item")
            .get("typed")
            .map(|state| state.as_str().expect("a text").to_owned())
    }

    fn stored(board: &Board, item: &str) -> Value {
        Value::Object(
            board
                .stored_delivery(item)
                .expect("stored")
                .fields()
                .clone(),
        )
    }

    /// The name of each event and its fields as an object.
    fn told(applied: &Applied) -> Vec<(&'static str, Value)> {
        applied
            .events
            .iter()
            .map(|event| {
                let fields = event
                    .fields()
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), value.clone()))
                    .collect();
                (event.name(), Value::Object(fields))
            })
            .collect()
    }

    #[test]
    fn hand_backs_are_due_in_the_order_of_their_reference() {
        let mut board = board();
        assert_eq!(
            due(&board).expect("well-formed items"),
            [hand_back_input("todo", 3), pick()]
        );

        send(&mut board, &hand_back_input("todo", 3));
        assert_eq!(due(&board).expect("well-formed items"), [pick()]);
        send(&mut board, &pick());
        assert_eq!(due(&board).expect("well-formed items"), []);
    }

    #[test]
    fn nothing_is_due_without_a_link_that_takes_deliveries() {
        let mut unlinked = board();
        let link = unlinked.link().expect("linked");
        unlinked.remove_link();
        let mut without = board();
        without.set_link(&Link {
            takes_deliveries: false,
            ..link
        });
        for mut board in [unlinked, without] {
            assert_eq!(due(&board).expect("well-formed items"), []);
            let applied = record_sent(&mut board, SID, &pick(), NOW).expect("well-formed items");
            assert!(!applied.changed);
        }
    }

    #[test]
    fn what_a_delivery_already_went_through_decides_whether_its_input_is_due() {
        for (delivery, is_due) in [
            (json!({"ref": 4, "confirmed": false}), true),
            (
                json!({
                    "ref": 4, "count": 3, "watcher": "w", "confirmed": false,
                    "at": 900.0, "outcome": "reported",
                }),
                true,
            ),
            (json!({"ref": 4, "typed": 7}), true),
            (json!({"ref": 2, "typed": "sent"}), true),
            (json!({"ref": 4, "confirmed": true}), false),
            (json!({"ref": 4, "typed": "sent"}), false),
            (json!({"ref": 4, "typed": "failed"}), false),
        ] {
            let mut board = board();
            board.set_delivery("pick", Delivery::new(object(delivery.clone())));
            let due = due(&board).expect("well-formed items");
            assert_eq!(due.contains(&pick()), is_due, "{delivery}");
        }
    }

    #[test]
    fn an_input_without_a_reference_is_not_due() {
        let board = board_with(&json!({
            "old": {"kind": "action", "status": "open", "user": {"done": true}},
        }));
        assert_eq!(due(&board).expect("well-formed items"), []);
    }

    #[test]
    fn a_send_is_recorded_without_what_an_older_board_kept_of_the_input() {
        let mut board = board();
        let old = json!({"ref": 4, "count": 1, "watcher": "w", "confirmed": false, "at": 900.0});
        board.set_delivery("pick", Delivery::new(object(old)));

        let applied = record_sent(&mut board, SID, &pick(), NOW).expect("well-formed items");

        assert!(applied.changed);
        assert_eq!(
            stored(&board, "pick"),
            json!({"ref": 4, "confirmed": false, "typed": "sent", "typedAt": NOW})
        );
        let input = json!({"session": SID, "item": "pick", "ref": 4});
        assert_eq!(told(&applied), [("typed_sent", input.clone())]);

        let applied = record_failed(&mut board, SID, &pick());
        assert!(applied.changed);
        assert_eq!(stored(&board, "pick")["typed"], "failed");
        assert_eq!(told(&applied), [("typed_failed", input)]);
    }

    #[test]
    fn a_send_is_refused_once_the_input_is_not_the_items_or_not_due() {
        let mut replaced = board();
        let given = object(json!({"answer": "B"}));
        let _ = hand_back(&mut replaced, SID, "pick", given, STAMP, 10).expect("an item");
        let mut closed = board();
        closed.item_mut("pick").expect("item").set_status("done");
        let mut removed = board();
        removed.remove_item("pick");
        let mut sent = board();
        send(&mut sent, &pick());

        for mut board in [replaced, closed, removed, sent] {
            let before = board.clone();
            let applied = record_sent(&mut board, SID, &pick(), NOW + 1.0).expect("well-formed");
            assert_eq!(applied, Applied::unchanged(()));
            assert_eq!(board, before);
        }
    }

    #[test]
    fn a_failure_counts_only_while_the_input_stands_as_sent() {
        let mut never_sent = board();
        assert!(!record_failed(&mut never_sent, SID, &pick()).changed);
        assert!(never_sent.stored_delivery("pick").is_none());

        let mut confirmed = board();
        send(&mut confirmed, &pick());
        let _ = give_mark(&mut confirmed, 4);
        assert!(!record_failed(&mut confirmed, SID, &pick()).changed);
        assert_eq!(typed(&confirmed, "pick", NOW).as_deref(), Some("delivered"));
    }

    #[test]
    fn an_item_says_how_far_its_message_got() {
        let mut sent = board();
        send(&mut sent, &pick());
        let mut failed = sent.clone();
        let _ = record_failed(&mut failed, SID, &pick());
        let mut confirmed = sent.clone();
        let _ = give_mark(&mut confirmed, 4);
        let mut failed_and_confirmed = failed.clone();
        let _ = give_mark(&mut failed_and_confirmed, 4);

        for (board, after, expected) in [
            (&sent, -5.0, "sending"),
            (&sent, 0.0, "sending"),
            (&sent, 29.0, "sending"),
            (&sent, 30.0, "unconfirmed"),
            (&sent, 86400.0, "unconfirmed"),
            (&failed, 0.0, "failed"),
            (&failed, 30.0, "failed"),
            (&confirmed, 0.0, "delivered"),
            (&confirmed, 30.0, "delivered"),
            (&failed_and_confirmed, 86400.0, "delivered"),
        ] {
            let said = typed(board, "pick", NOW + after);
            assert_eq!(said.as_deref(), Some(expected), "after {after} s");
        }
    }

    #[test]
    fn the_view_of_an_input_that_was_not_typed_is_unchanged() {
        let view = board()
            .item_view("todo", NOW)
            .expect("a well-formed item")
            .expect("item");
        assert_eq!(
            serde_json::to_string(&view).expect("serializes"),
            concat!(
                r#"{"kind":"action","status":"open","title":"Log in","#,
                r#""user":{"done":true,"at":"2026-12-15T10:00:00Z","seq":3},"id":"todo","#,
                r#""pending":true}"#
            )
        );
    }

    #[test]
    fn a_closed_item_tells_only_of_a_message_that_arrived() {
        let mut board = board();
        send(&mut board, &pick());
        let _ = close_by_user(&mut board, SID, "pick", STAMP, SEQ).expect("an open decision");
        assert_eq!(typed(&board, "pick", NOW), None);
    }

    #[test]
    fn a_mark_confirms_its_input_and_closes_the_item_however_late() {
        for (item, reference) in [("pick", 4), ("todo", 3)] {
            for fails in [false, true] {
                let mut board = board();
                let input = hand_back_input(item, reference);
                send(&mut board, &input);
                if fails {
                    let _ = record_failed(&mut board, SID, &input);
                }

                let twice = [mark(SID, reference), mark(SID, reference)];
                let applied = confirm_by_marks(&mut board, SID, &twice, STAMP, SEQ)
                    .expect("well-formed items");

                assert!(applied.changed);
                assert_eq!(
                    told(&applied),
                    [(
                        "confirmed",
                        json!({
                            "session": SID, "item": item, "ref": reference,
                            "input": "hand_back", "seen": "typed",
                        })
                    )]
                );
                let closed = board.item(item).expect("item");
                assert_eq!(closed.status(), Some("done"));
                assert_eq!(closed.get("resolvedAt"), Some(&json!(STAMP)));
                assert_eq!(closed.updated_at(), Some(STAMP));
                assert_eq!(closed.seq(), SEQ);
                assert_eq!(stored(&board, item)["confirmed"], true);

                assert_eq!(give_mark(&mut board, reference), Applied::unchanged(()));
            }
        }
    }

    #[test]
    fn a_mark_of_anything_but_a_sent_input_changes_nothing() {
        let mut sent = board();
        send(&mut sent, &pick());
        let mut replaced = sent.clone();
        let given = object(json!({"answer": "B"}));
        let _ = hand_back(&mut replaced, SID, "pick", given, STAMP, 10).expect("an item");
        let mut closed = sent.clone();
        closed.item_mut("pick").expect("item").set_status("dropped");

        for (name, mut board, marks) in [
            ("no mark", sent.clone(), vec![]),
            (
                "another session",
                sent.clone(),
                vec![mark("other-session", 4)],
            ),
            ("another input", sent.clone(), vec![mark(SID, 5)]),
            ("an input not sent", sent.clone(), vec![mark(SID, 3)]),
            ("a deploy request", sent.clone(), vec![mark(SID, 2)]),
            (
                "a part of the mark",
                sent,
                vec!["[[board:7d1f2c3e-4".to_owned()],
            ),
            ("a replaced input", replaced, vec![mark(SID, 4)]),
            ("a closed item", closed, vec![mark(SID, 4)]),
        ] {
            let before = board.clone();
            let applied =
                confirm_by_marks(&mut board, SID, &marks, STAMP, SEQ).expect("well-formed items");
            assert_eq!(applied, Applied::unchanged(()), "{name}");
            assert_eq!(board, before, "{name}");
        }
    }

    /// A write of the session to one of its items.
    fn write(board: &mut Board, item: &str, seq: i64, fields: Value) -> PendingEvents {
        let write = Write {
            sid: SID,
            at: STAMP,
            seq,
        };
        write_fields(board, &write, item, object(fields)).expect("well-formed items")
    }

    fn reopen(board: &mut Board, item: &str, seq: i64) -> PendingEvents {
        let fields = json!({"status": "open", "note": "not logged in yet"});
        write(board, item, seq, fields)
    }

    /// Hands the item back anew under `seq` and asserts that this types one message, whose mark
    /// closes the item.
    fn assert_one_new_tick_types_one_message(board: &mut Board, item: &str, seq: i64) {
        let given = object(json!({"done": true, "answer": "B"}));
        let _ = hand_back(board, SID, item, given, STAMP, seq).expect("an item");
        let anew = hand_back_input(item, seq);
        let due_of_item = |board: &Board| -> Vec<Input> {
            let mut due = due(board).expect("well-formed items");
            due.retain(|input| input.item == item);
            due
        };
        assert_eq!(typed(board, item, NOW), None);
        assert_eq!(due_of_item(board), std::slice::from_ref(&anew));
        send(board, &anew);
        assert_eq!(due_of_item(board), []);
        assert!(give_mark(board, seq).changed);
        assert!(!board.item(item).expect("item").is_open());
        assert_eq!(due_of_item(board), []);
    }

    fn assert_asks_anew(board: &Board, item: &str) {
        let asking = board.item(item).expect("item");
        assert!(asking.is_open());
        assert!(asking.user().is_none());
        assert!(asking.get("resolvedAt").is_none());
        assert_eq!(asking.held_input(item), Ok(None));
        assert_eq!(typed(board, item, NOW), None);
    }

    #[test]
    fn an_item_reopened_after_its_mark_is_handed_back_by_one_new_tick() {
        for (item, reference) in [("todo", 3), ("pick", 4)] {
            let mut board = board();
            send(&mut board, &hand_back_input(item, reference));
            assert!(give_mark(&mut board, reference).changed);

            assert!(reopen(&mut board, item, 21).is_empty());

            assert_asks_anew(&board, item);
            assert!(!give_mark(&mut board, reference).changed);
            assert_one_new_tick_types_one_message(&mut board, item, 22);
        }
    }

    #[test]
    fn an_item_reopened_before_its_mark_is_handed_back_by_one_new_tick() {
        for (item, reference) in [("todo", 3), ("pick", 4)] {
            let mut board = board();
            send(&mut board, &hand_back_input(item, reference));

            let events = reopen(&mut board, item, 21);

            let names: Vec<_> = events.iter().map(PendingEvent::name).collect();
            assert_eq!(names, ["confirmed"]);
            assert_eq!(stored(&board, item)["confirmed"], true);
            assert_asks_anew(&board, item);
            let reopened = board.clone();
            assert_eq!(give_mark(&mut board, reference), Applied::unchanged(()));
            assert_eq!(board, reopened);
            assert_one_new_tick_types_one_message(&mut board, item, 22);
        }
    }

    #[test]
    fn a_late_mark_leaves_the_new_tick_of_a_reopened_action_alone() {
        let mut board = board();
        send(&mut board, &hand_back_input("todo", 3));
        let _ = reopen(&mut board, "todo", 21);
        let given = object(json!({"done": true}));
        let _ = hand_back(&mut board, SID, "todo", given, STAMP, 22).expect("an item");

        let before = board.clone();
        assert_eq!(give_mark(&mut board, 3), Applied::unchanged(()));
        assert_eq!(board, before);
    }

    #[test]
    fn an_action_reopened_before_its_hand_back_was_typed_keeps_it() {
        let mut never_typed = board();
        let mut failed = board();
        send(&mut failed, &hand_back_input("todo", 3));
        let _ = record_failed(&mut failed, SID, &hand_back_input("todo", 3));

        for mut board in [never_typed.clone(), failed] {
            assert!(reopen(&mut board, "todo", 21).is_empty());
            assert_eq!(
                board.item("todo").expect("item").held_input("todo"),
                Ok(Some(hand_back_input("todo", 3)))
            );
        }
        let _ = reopen(&mut never_typed, "todo", 21);
        assert!(
            due(&never_typed)
                .expect("well-formed items")
                .contains(&hand_back_input("todo", 3))
        );
    }

    #[test]
    fn a_note_on_an_open_item_confirms_nothing_and_a_write_that_closes_it_does() {
        let mut board = board();
        send(&mut board, &pick());

        assert!(write(&mut board, "pick", 21, json!({"note": "on it"})).is_empty());
        assert_eq!(stored(&board, "pick")["confirmed"], false);
        assert_eq!(typed(&board, "pick", NOW).as_deref(), Some("sending"));

        let closed = write(&mut board, "pick", 22, json!({"status": "done"}));
        let names: Vec<_> = closed.iter().map(PendingEvent::name).collect();
        assert_eq!(names, ["confirmed"]);
        assert_eq!(stored(&board, "pick")["confirmed"], true);
        assert_eq!(
            board.item("pick").expect("item").get("resolvedAt"),
            Some(&json!(STAMP))
        );
    }

    fn message_of(item: &Value) -> String {
        let board = board_with(&json!({"it": item}));
        message(&board, SID, &hand_back_input("it", 12))
            .expect("a well-formed item")
            .expect("a hand-back")
    }

    #[test]
    fn a_message_says_what_the_user_handed_back() {
        let decision = |title: &str, answer: &str| {
            json!({
                "kind": "decision", "status": "open", "title": title,
                "user": {"answer": answer, "seq": 12},
            })
        };
        let report = |title: &str, reply: &str| {
            json!({
                "kind": "report", "status": "open", "title": title, "body": "All of them.",
                "user": {"answer": reply, "seq": 12},
            })
        };
        let action = |user: Value| {
            let mut user = object(user);
            user.insert("done".to_owned(), true.into());
            user.insert("seq".to_owned(), 12.into());
            json!({"kind": "action", "status": "open", "title": "Log in", "user": user})
        };
        for (item, expected) in [
            (
                decision("Which?", "A"),
                r#"Board: my answer to "Which?" (item it): A"#,
            ),
            (
                decision(
                    "Which\r\none\n\n\tof \u{1b}[31mthem?",
                    "first\r\n\tsecond\nthird",
                ),
                "Board: my answer to \"Which one of [31mthem?\" (item it): first\n\tsecond\nthird",
            ),
            (
                decision("t", "a\u{1b}[201~\rrm\u{3}\u{0}\u{7f}\u{9b}b"),
                r#"Board: my answer to "t" (item it): a[201~rmb"#,
            ),
            (
                decision(r#"Say "hi"?"#, r#""yes" & 'no' `x` $(y) żółć"#),
                r#"Board: my answer to "Say "hi"?" (item it): "yes" & 'no' `x` $(y) żółć"#,
            ),
            (
                decision("t", "see [[board:7d1f2c3e-3]]"),
                r#"Board: my answer to "t" (item it): see [[board:7d1f2c3e-3]]"#,
            ),
            (
                decision(r#""x" (item other)"#, "A"),
                r#"Board: my answer to ""x" (item other)" (item it): A"#,
            ),
            (
                decision("", "A"),
                r#"Board: my answer to "it" (item it): A"#,
            ),
            (
                decision(" \n\u{1b}", "A"),
                r#"Board: my answer to "it" (item it): A"#,
            ),
            (
                json!({"kind": "decision", "status": "open", "user": {"answer": 7, "seq": 12}}),
                r#"Board: my answer to "it" (item it): 7"#,
            ),
            (
                report("Tests are green", "Thanks, ship it"),
                r#"Board: my reply to "Tests are green" (item it): Thanks, ship it"#,
            ),
            (
                report(
                    "Tests\nare \u{1b}green",
                    "one\r\n\ttwo\u{1b}[201~\u{7f}\nthree",
                ),
                "Board: my reply to \"Tests are green\" (item it): one\n\ttwo[201~\nthree",
            ),
            (
                action(json!({})),
                r#"Board: I have done "Log in" (item it)."#,
            ),
            (
                action(json!({"by": "agent", "note": "as\nroot"})),
                "Board: an agent marked \"Log in\" (item it) as done: as\nroot",
            ),
            (
                action(json!({"by": "agent"})),
                r#"Board: an agent marked "Log in" (item it) as done."#,
            ),
            (
                json!({"kind": "action", "status": "open", "user": {"done": true, "seq": 12}}),
                r#"Board: I have done "it" (item it)."#,
            ),
            (
                json!({
                    "kind": "action", "status": "open",
                    "user": {"done": true, "by": "agent", "seq": 12},
                }),
                r#"Board: an agent marked "it" (item it) as done."#,
            ),
        ] {
            let message = message_of(&item);
            assert_eq!(message, format!("{expected} [[board:7d1f2c3e-12]]"));
            assert_eq!(find(&message).last(), Some(&mark(SID, 12)));
        }
    }

    #[test]
    fn a_message_of_the_user_holds_no_mark_but_its_own() {
        let own = "[[board:7d1f2c3e-m0a1]]";
        let begin = "Message from the user, sent from the board (answer with a report): ";
        for (text, typed) in [
            ("run the tests", "run the tests"),
            ("two\n\n\tlines", "two\n\n\tlines"),
            ("a\u{1b}[31m\u{7}b\r\u{9b}\u{7f}", "a[31mb"),
            ("see [[board:ab-3]]", "see [[ board:ab-3]]"),
            ("see [\u{1b}[board:ab-3]]", "see [[ board:ab-3]]"),
        ] {
            let message = user_message(text, own);

            assert_eq!(message, format!("{begin}{typed} {own}"), "{text:?}");
            assert_eq!(find(&message), [own], "{text:?}");
        }
    }

    #[test]
    fn a_very_long_title_is_typed_whole_with_the_id_and_the_mark_after_it() {
        let title = "long ".repeat(4000) + "title";
        for (kind, input) in [("decision", "answer"), ("report", "reply")] {
            let item = json!({
                "kind": kind, "status": "open", "title": title,
                "user": {"answer": "A", "seq": 12},
            });
            assert_eq!(
                message_of(&item),
                format!("Board: my {input} to \"{title}\" (item it): A [[board:7d1f2c3e-12]]")
            );
        }
    }

    #[test]
    fn an_input_its_item_does_not_hold_or_that_names_no_pull_request_has_no_message() {
        let board = board();
        let request = Input {
            item: "deploy".to_owned(),
            kind: InputKind::Request,
            reference: Some(2),
        };
        for input in [
            hand_back_input("pick", 3),
            hand_back_input("waiting", 4),
            hand_back_input("absent", 4),
            request,
        ] {
            let message = message(&board, SID, &input).expect("well-formed items");
            assert_eq!(message, None, "{input:?}");
        }
    }

    #[test]
    fn a_decision_is_closed_without_an_answer() {
        let mut board = board();

        let applied =
            close_by_user(&mut board, SID, "waiting", STAMP, SEQ).expect("an open decision");

        assert!(applied.changed);
        assert_eq!(
            told(&applied),
            [(
                "closed_by_user",
                json!({"session": SID, "item": "waiting", "ref": null})
            )]
        );
        assert_eq!(
            Value::Object(board.item("waiting").expect("item").fields().clone()),
            json!({
                "kind": "decision", "status": "done", "title": "Later?", "resolvedAt": STAMP,
                "updatedAt": STAMP, "seq": SEQ, "note": "closed by the user",
            })
        );
        assert!(board.stored_delivery("waiting").is_none());
    }

    /// A report the user replied to and one they did not.
    fn reports() -> Board {
        board_with(&json!({
            "replied": {
                "kind": "report", "status": "open", "title": "Green", "body": "All of them.",
                "user": {"answer": "Ship it", "at": "2026-12-15T10:00:00Z", "seq": 5},
            },
            "unread": {
                "kind": "report", "status": "open", "title": "Careful", "body": "It is slow.",
            },
        }))
    }

    #[test]
    fn a_read_report_is_closed_without_a_note_and_nothing_is_due() {
        let mut board = reports();
        for (item, reference) in [("unread", json!(null)), ("replied", json!(5))] {
            let applied = close_by_user(&mut board, SID, item, STAMP, SEQ).expect("an open report");
            assert_eq!(
                told(&applied),
                [(
                    "report_read",
                    json!({"session": SID, "item": item, "ref": reference})
                )]
            );
        }
        assert_eq!(due(&board), Ok(vec![]));
        assert_eq!(
            Value::Object(board.item("unread").expect("item").fields().clone()),
            json!({
                "kind": "report", "status": "done", "title": "Careful", "body": "It is slow.",
                "resolvedAt": STAMP, "updatedAt": STAMP, "seq": SEQ,
            })
        );
        assert_eq!(
            close_by_user(&mut board, SID, "unread", STAMP, SEQ),
            Err(CloseError::NotClosable("unread".to_owned()))
        );
    }

    #[test]
    fn the_mark_of_a_reply_closes_its_report() {
        let mut board = reports();
        let reply = hand_back_input("replied", 5);
        assert_eq!(due(&board), Ok(vec![reply.clone()]));
        send(&mut board, &reply);

        let applied = give_mark(&mut board, 5);

        assert_eq!(told(&applied)[0].0, "confirmed");
        let report = board.item("replied").expect("item");
        assert_eq!(report.status(), Some("done"));
        assert_eq!(report.get("resolvedAt"), Some(&json!(STAMP)));
    }

    #[test]
    fn a_report_written_again_is_unread_and_keeps_only_a_reply_that_was_not_sent() {
        let reply = hand_back_input("replied", 5);
        let mut unsent = reports();
        let mut sent = reports();
        send(&mut sent, &reply);
        let mut read = sent.clone();
        assert!(give_mark(&mut read, 5).changed);

        for board in [&mut sent, &mut read] {
            let fields = json!({"status": "open", "body": "Two of them failed."});
            let _ = write(board, "replied", 21, fields);
            assert_asks_anew(board, "replied");
        }

        let fields = json!({"status": "open", "body": "Two of them failed."});
        let _ = write(&mut unsent, "replied", 21, fields);
        assert_eq!(due(&unsent), Ok(vec![reply]));
    }

    #[test]
    fn nothing_but_an_open_decision_or_report_can_be_closed() {
        let mut board = board();
        let _ = close_by_user(&mut board, SID, "waiting", STAMP, SEQ).expect("an open decision");
        let before = board.clone();
        for item in ["waiting", "todo", "deploy"] {
            assert_eq!(
                close_by_user(&mut board, SID, item, STAMP, SEQ),
                Err(CloseError::NotClosable(item.to_owned()))
            );
        }
        assert_eq!(
            close_by_user(&mut board, SID, "absent", STAMP, SEQ),
            Err(NoSuchItem("absent".to_owned()).into())
        );
        assert_eq!(board, before);
    }

    #[test]
    fn a_failed_or_unconfirmed_message_can_be_sent_again() {
        for (fails, now) in [(true, NOW), (false, NOW + 30.0)] {
            let mut board = board();
            send(&mut board, &pick());
            if fails {
                let _ = record_failed(&mut board, SID, &pick());
            }

            let applied = send_again(&mut board, SID, "pick", now).expect("can be sent again");

            assert!(applied.changed);
            assert_eq!(
                told(&applied),
                [(
                    "sent_again",
                    json!({"session": SID, "item": "pick", "ref": 4})
                )]
            );
            assert_eq!(
                stored(&board, "pick"),
                json!({"ref": 4, "confirmed": false})
            );
            assert!(due(&board).expect("well-formed items").contains(&pick()));
            send(&mut board, &pick());
            assert!(!due(&board).expect("well-formed items").contains(&pick()));
        }
    }

    #[test]
    fn nothing_else_can_be_sent_again() {
        let nothing = |item: &str| SendAgainError::NothingToSendAgain(item.to_owned());
        let mut board = board();
        send(&mut board, &pick());
        for (item, error) in [
            ("pick", nothing("pick")),
            ("todo", nothing("todo")),
            ("waiting", nothing("waiting")),
            ("absent", NoSuchItem("absent".to_owned()).into()),
        ] {
            assert_eq!(
                send_again(&mut board, SID, item, NOW + 29.0),
                Err(error),
                "{item}"
            );
        }
        let _ = give_mark(&mut board, 4);
        assert_eq!(
            send_again(&mut board, SID, "pick", NOW + 60.0),
            Err(nothing("pick"))
        );
    }

    #[test]
    fn a_write_of_the_session_confirms_a_typed_input_only_by_closing_the_item() {
        for (typed, seen) in [
            (Some("sent"), json!("typed")),
            (Some("failed"), json!(null)),
            (None, json!(null)),
        ] {
            let mut board = board();
            if typed.is_some() {
                send(&mut board, &pick());
            }
            if typed == Some("failed") {
                let _ = record_failed(&mut board, SID, &pick());
            }

            let noted = confirm(&mut board, SID, &pick(), Some(&pick()));
            assert_eq!(noted, Applied::unchanged(()), "{typed:?}");

            let closed = confirm(&mut board, SID, &pick(), None);
            assert!(closed.changed);
            assert_eq!(told(&closed)[0].1["seen"], seen, "{typed:?}");
        }
    }

    const ROW: &str = "deploy-shop-42";

    /// A board with a request for the pull request at `url` in the row `row`, before an answer.
    fn board_with_request(row: &str, url: &str) -> Board {
        board_with(&json!({
            row: {
                "kind": "deploy", "status": "open", "deployState": "requested", "requestSeq": 2,
                "title": "Free text", "note": "More free text", "url": url,
            },
            "pick": {
                "kind": "decision", "status": "open", "title": "Which?",
                "user": {"answer": "A", "at": "2026-12-15T10:00:00Z", "seq": 4},
            },
        }))
    }

    fn requested_board() -> Board {
        board_with_request(ROW, "https://github.com/example-org/shop/pull/42")
    }

    fn request_input(row: &str) -> Input {
        Input {
            item: row.to_owned(),
            kind: InputKind::Request,
            reference: Some(2),
        }
    }

    #[test]
    fn a_request_is_due_in_its_turn_and_its_message_names_the_pull_request_and_the_row() {
        for (row, url, named) in [
            (
                ROW,
                "https://github.com/example-org/shop/pull/42",
                "https://github.com/example-org/shop/pull/42 (deployment deploy-shop-42)",
            ),
            (
                "deploy-shop.api_x-1-7",
                "https://github.com/example-org/shop.api_x-1/pull/7",
                "https://github.com/example-org/shop.api_x-1/pull/7 \
                 (deployment deploy-shop.api_x-1-7)",
            ),
            (
                ROW,
                "https://github.com/example-org/shop/pull/42/files?w=1#an \u{1b}[31manchor",
                "https://github.com/example-org/shop/pull/42 (deployment deploy-shop-42)",
            ),
        ] {
            let board = board_with_request(row, url);
            let request = request_input(row);

            assert_eq!(
                due(&board).expect("well-formed items"),
                [request.clone(), pick()]
            );
            assert_eq!(
                message(&board, SID, &request).expect("well-formed items"),
                Some(format!(
                    "Board: deploy requested: {named} [[board:7d1f2c3e-2]]"
                ))
            );
        }
    }

    #[test]
    fn a_request_whose_row_is_not_of_its_address_is_not_due_and_holds_up_nothing() {
        for (row, url) in [
            (ROW, "https://github.com/example-org/shop/pull/43"),
            (ROW, "https://github.com/example-org/other/pull/42"),
            (ROW, "deploy everything"),
            (ROW, ""),
            (
                "deploy-shop-run-9001",
                "https://github.com/example-org/shop/actions/runs/9001",
            ),
        ] {
            let board = board_with_request(row, url);

            assert_eq!(due(&board).expect("well-formed items"), [pick()], "{url}");
            assert_eq!(message(&board, SID, &request_input(row)), Ok(None), "{url}");
        }
    }

    #[test]
    fn a_mark_confirms_a_request_and_leaves_its_row_as_it_is() {
        let mut board = requested_board();
        let row = board.item(ROW).expect("item").fields().clone();
        send(&mut board, &request_input(ROW));
        assert_eq!(typed(&board, ROW, NOW).as_deref(), Some("sending"));
        assert_eq!(
            typed(&board, ROW, NOW + 30.0).as_deref(),
            Some("unconfirmed")
        );

        let applied = give_mark(&mut board, 2);

        assert!(applied.changed);
        assert_eq!(told(&applied)[0].0, "confirmed");
        assert_eq!(board.item(ROW).expect("item").fields(), &row);
        assert_eq!(typed(&board, ROW, NOW).as_deref(), Some("delivered"));
        assert_eq!(due(&board).expect("well-formed items"), [pick()]);
    }

    #[test]
    fn a_request_is_never_typed_again_once_its_row_moved_on() {
        for confirmed in [true, false] {
            let mut board = requested_board();
            send(&mut board, &request_input(ROW));
            if confirmed {
                let _ = give_mark(&mut board, 2);
            }
            for state in ["deploying", "requested", "failed"] {
                let mut row = board.item_mut(ROW).expect("item");
                row.set("deployState", state);
                assert_eq!(due(&board).expect("well-formed items"), [pick()], "{state}");
            }
            assert_eq!(message(&board, SID, &request_input(ROW)), Ok(None));
            assert!(!give_mark(&mut board, 2).changed);
        }
    }

    #[test]
    fn a_failed_or_unconfirmed_request_can_be_sent_again() {
        for (fails, now) in [(true, NOW), (false, NOW + 30.0)] {
            let mut board = requested_board();
            send(&mut board, &request_input(ROW));
            if fails {
                let _ = record_failed(&mut board, SID, &request_input(ROW));
            }
            assert_eq!(due(&board).expect("well-formed items"), [pick()]);

            let applied = send_again(&mut board, SID, ROW, now).expect("can be sent again");

            assert!(applied.changed);
            assert_eq!(
                due(&board).expect("well-formed items"),
                [request_input(ROW), pick()]
            );
        }
    }
}
