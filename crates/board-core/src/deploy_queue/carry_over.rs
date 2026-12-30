//! The queue of a board that had none: what the rows on the sessions' boards tell.

use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use super::DeployQueue;
use super::entry::{Entry, EntryState, Requester, is_id_of};
use super::hub::AcceptedHub;
use super::lines::{Line, LineKind, Progress};
use crate::board::{Board, Fields, Item, TypedRecord};
use crate::deployments::{
    Address, FoundRow, RowState, all_rows, is_finished, newest_row_of, stored_runs,
};
use crate::time;

impl DeployQueue {
    /// The queue the board has, or one [`carried_over`](Self::carried_over) from the boards when it
    /// has none yet, and whether it was, so that the caller saves it.
    #[must_use]
    pub fn or_carried_over(
        existing: Option<Self>,
        boards: &[(String, Board)],
        hub: Option<&str>,
        at: Timestamp,
    ) -> (Self, bool) {
        existing.map_or_else(
            || (Self::carried_over(boards, hub, at), true),
            |queue| (queue, false),
        )
    }

    /// The queue made of the newest row of each address on any board, in the order of the rows.
    /// `hub` is the session that takes requests now, which becomes the accepted hub. It counts as
    /// declared and as one that does not read notes until it says otherwise.
    #[must_use]
    pub fn carried_over(boards: &[(String, Board)], hub: Option<&str>, at: Timestamp) -> Self {
        let mut addresses: Vec<Address> = Vec::new();
        for address in all_rows(boards).filter_map(|found| Address::from_url(found.row.url()?)) {
            if !addresses.contains(&address) {
                addresses.push(address);
            }
        }
        let mut rows: Vec<(Address, FoundRow<'_>)> = addresses
            .into_iter()
            .filter_map(|address| newest_row_of(boards, &address).map(|found| (address, found)))
            .collect();
        rows.sort_by(|(_, one), (_, other)| {
            order(&one.row)
                .total_cmp(&order(&other.row))
                .then_with(|| one.id.cmp(other.id))
        });

        let mut queue = Self {
            seq: rows
                .iter()
                .map(|(_, found)| found.row.seq())
                .max()
                .unwrap_or(0),
            hub: hub.map(|sid| AcceptedHub {
                sid: sid.to_owned(),
                reads_notes: false,
                declared: true,
                since: at,
                unfinished: None,
            }),
            last_hub: hub.map(str::to_owned),
            ..Self::default()
        };
        for (address, found) in &rows {
            if let Some(id) = queue.carried_id(address, found.id) {
                let mut entry = carried(id, address, found, at);
                entry.order = queue.next_order();
                queue.entries.push(entry);
            }
        }
        queue
    }

    /// The id the row had, unless it is not one of its address or an entry has it already.
    fn carried_id(&self, address: &Address, row_id: &str) -> Option<String> {
        Some(row_id)
            .filter(|id| is_id_of(id, address))
            .map(str::to_owned)
            .into_iter()
            .chain([address.entry_id()])
            .find(|id| !self.has_id(id))
    }
}

fn order(row: &Item<&Fields>) -> f64 {
    row.get("order").and_then(Value::as_f64).unwrap_or(0.0)
}

fn carried(id: String, address: &Address, found: &FoundRow<'_>, at: Timestamp) -> Entry {
    let row = &found.row;
    let state = state_of(row);
    let updated_at = time_of(row, &["updatedAt"]).unwrap_or(at);
    let requested_at = time_of(row, &["requestedAt", "createdAt", "updatedAt"]).unwrap_or(at);
    let text = |key: &str| {
        row.get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let mut entry = Entry::new(id, address, state, Requester::Hub, requested_at);
    entry.title = text("title");
    entry.hub_note = text("note");
    entry.runs = stored_runs(row)
        .iter()
        .filter(|run| run.is_object())
        .cloned()
        .collect();
    entry.finished_at = state
        .is_finished()
        .then(|| time_of(row, &["resolvedAt", "updatedAt"]).unwrap_or(at));
    entry.state_since = updated_at;
    entry.updated_at = updated_at;
    entry.seq = row.seq();
    if state == EntryState::Requested {
        entry.lines.push(request_line(found, requested_at));
    }
    entry
}

/// The first of the row's times that is one.
fn time_of(row: &Item<&Fields>, keys: &[&str]) -> Option<Timestamp> {
    keys.iter()
        .find_map(|key| time::parse(row.get(key)?.as_str()?).ok())
}

/// A row can hold any text as its state, and be closed without a word on it.
fn state_of(row: &Item<&Fields>) -> EntryState {
    let stored = row
        .deploy_state()
        .and_then(|word| word.parse::<EntryState>().ok());
    if !is_finished(row) {
        return stored.unwrap_or(EntryState::Taken(RowState::Queued));
    }
    match stored {
        Some(state) if state.is_finished() => state,
        Some(EntryState::Taken(RowState::Failed)) => EntryState::Taken(RowState::Cancelled),
        _ if row.status() == Some("done") => EntryState::Taken(RowState::Succeeded),
        _ => EntryState::Taken(RowState::Cancelled),
    }
}

/// The line of a request, with what is known of its message, so that one which was typed already is
/// not typed again.
fn request_line(found: &FoundRow<'_>, at: Timestamp) -> Line {
    let mut line = Line::due(LineKind::Requested, at);
    let Some(input) = found.row.held_input(found.id).ok().flatten() else {
        return line;
    };
    let delivery = found.board.delivery(&input);
    line.progress = match delivery.typed() {
        _ if delivery.confirmed() => Progress::Confirmed,
        Some(TypedRecord::Sent) => Progress::Sent,
        Some(TypedRecord::Failed) => Progress::Failed,
        None => return line,
    };
    line.reference = input.reference;
    line.sid = Some(found.sid.to_owned());
    line.sent_at = SignedDuration::try_from_secs_f64(delivery.typed_at())
        .ok()
        .and_then(|since_epoch| Timestamp::from_duration(since_epoch).ok());
    line
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::test_support::{HUB, OTHER_PULL, PULL, RUN, RUNNING, at};
    use super::*;
    use crate::delivery_mark::mark;

    fn board(items: &Value) -> Board {
        Board::from_value(json!({"session": {}, "items": items})).unwrap()
    }

    fn row(url: &str, state: &str, seq: i64) -> Value {
        json!({
            "kind": "deploy",
            "url": url,
            "title": "Add a basket",
            "status": "open",
            "deployState": state,
            "order": seq,
            "seq": seq,
            "createdAt": "2030-01-02T03:04:05Z",
            "updatedAt": "2030-01-03T03:04:05Z",
        })
    }

    fn when(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn the_newest_row_of_each_address_is_carried_over_under_its_id() {
        let mut newest = row(PULL, "deploying", 9);
        newest["note"] = "second gate".into();
        newest["runs"] = json!([{"url": RUN, "state": "running"}, "no run"]);
        let boards = [
            (
                "old".to_owned(),
                board(&json!({"deploy-shop-42": row(PULL, "failed", 3)})),
            ),
            (
                HUB.to_owned(),
                board(&json!({
                    "deploy-shop-42": newest,
                    "deploy-depot-7": row(OTHER_PULL, "queued", 4),
                    "deploy-odd": row("no address", "queued", 5),
                    "some-pr": {"kind": "pr", "url": PULL, "seq": 99},
                })),
            ),
        ];
        let queue = DeployQueue::carried_over(&boards, Some(HUB), at(0));
        let ids: Vec<(&str, u64)> = queue
            .entries()
            .iter()
            .map(|entry| (entry.id.as_str(), entry.order))
            .collect();
        assert_eq!(ids, [("deploy-depot-7", 1), ("deploy-shop-42", 2)]);

        let entry = &queue.entries()[1];
        assert_eq!(entry.state, EntryState::Taken(RowState::Deploying));
        assert_eq!(entry.requested_by, Requester::Hub);
        assert_eq!(entry.hub_note.as_deref(), Some("second gate"));
        assert_eq!(entry.note, None);
        assert_eq!(entry.runs, [json!({"url": RUN, "state": "running"})]);
        assert_eq!(entry.requested_at, when("2030-01-02T03:04:05Z"));
        assert_eq!((entry.owner.as_str(), entry.seq), ("example-org", 9));

        let hub = queue.hub().unwrap();
        assert_eq!(hub.sid, HUB);
        assert!(hub.declared && !hub.reads_notes);
        assert_eq!(queue.last_hub(), Some(HUB));
        assert_eq!(queue.due(&RUNNING).len(), 0, "it knows of its own rows");
        assert_eq!(
            DeployQueue::decode(&queue.encode().unwrap()).unwrap(),
            queue
        );
    }

    #[test]
    fn a_second_start_carries_nothing_over() {
        let boards = [(
            HUB.to_owned(),
            board(&json!({"deploy-shop-42": row(PULL, "queued", 3)})),
        )];
        let (queue, carried) = DeployQueue::or_carried_over(None, &boards, None, at(0));
        assert!(carried);
        assert_eq!(queue.entries().len(), 1);
        assert_eq!(queue.hub(), None);
        let empty = DeployQueue::default();
        assert_eq!(
            DeployQueue::or_carried_over(Some(empty.clone()), &boards, Some(HUB), at(1)),
            (empty, false)
        );
    }

    #[test]
    fn repositories_of_one_name_are_told_apart() {
        let other = "https://github.com/other-org/shop/pull/42";
        let boards = [
            (
                "one".to_owned(),
                board(&json!({"deploy-shop-42": row(PULL, "queued", 1)})),
            ),
            (
                "two".to_owned(),
                board(&json!({"deploy-shop-42": row(other, "queued", 2)})),
            ),
        ];
        let queue = DeployQueue::carried_over(&boards, None, at(0));
        let ids: Vec<&str> = queue
            .entries()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        assert_eq!(ids, ["deploy-shop-42", "deploy-other-org-shop-42"]);
    }

    #[test]
    fn the_state_of_a_row_is_one_the_queue_knows() {
        for (word, status, state) in [
            ("queued", "open", "queued"),
            ("requested", "open", "requested"),
            ("any words", "open", "queued"),
            ("failed", "open", "failed"),
            ("succeeded", "open", "succeeded"),
            ("deploying", "done", "succeeded"),
            ("deploying", "dropped", "cancelled"),
            ("failed", "done", "cancelled"),
        ] {
            let mut stored = row(PULL, word, 1);
            stored["status"] = status.into();
            stored["resolvedAt"] = "2030-01-04T03:04:05Z".into();
            let boards = [("one".to_owned(), board(&json!({"deploy-shop-42": stored})))];
            let queue = DeployQueue::carried_over(&boards, None, at(0));
            let entry = &queue.entries()[0];
            assert_eq!(entry.state.as_str(), state, "{word} {status}");
            assert_eq!(
                entry.finished_at,
                entry
                    .state
                    .is_finished()
                    .then(|| when("2030-01-04T03:04:05Z"))
            );
        }
    }

    #[test]
    fn a_request_that_was_typed_is_not_typed_again() {
        let mut requested = row(PULL, "requested", 7);
        requested["requestSeq"] = 7.into();
        let mut one = board(&json!({"deploy-shop-42": requested}));
        let input = one
            .item("deploy-shop-42")
            .unwrap()
            .held_input("deploy-shop-42")
            .unwrap()
            .unwrap();

        let boards = [(HUB.to_owned(), one.clone())];
        let queue = DeployQueue::carried_over(&boards, Some(HUB), at(0));
        assert_eq!(queue.due(&RUNNING).len(), 1);

        let mut sent = one.delivery(&input);
        sent.set("typed", TypedRecord::Sent.as_str());
        sent.set("typedAt", 1_900_000_000.0);
        one.set_delivery(&input.key(), sent);
        let boards = [(HUB.to_owned(), one)];
        let mut queue = DeployQueue::carried_over(&boards, Some(HUB), at(0));
        assert_eq!(queue.due(&RUNNING).len(), 0);
        assert_eq!(queue.entries()[0].lines[0].sent_at, Some(at(0)));
        assert!(queue.confirm_by_marks(&[mark(HUB, 7)]).changed);
    }
}
