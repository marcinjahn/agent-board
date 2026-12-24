//! The board through `sb`, as the sessions use it.

use board_core::board::Board as StoredBoard;
use board_core::store::{BOARD_VERSION, LoadError, Store};
use board_core::time::format_seconds;
use jiff::Timestamp;
use serde_json::{Value, json};

use super::Board;

impl Board {
    /// What `sb` printed, for a run that must succeed.
    pub fn sb_ok(&self, args: &[&str]) -> String {
        let output = self.sb(args);
        assert!(output.success(), "sb {args:?}: {}", output.stderr);
        output.stdout
    }

    /// Sets `fields` on the session's board, which is created if there is none.
    ///
    /// No command makes a board with chosen fields, so the file is written directly. A server that
    /// runs reads it again at every request, but does not wait for this write: call this only
    /// while no request that writes the board is under way. The board gets no sequence number,
    /// which only the server gives out.
    pub fn session(&self, sid: &str, fields: &Value) {
        let store = self.store();
        let mut board = match store.load(sid) {
            Ok(board) => board,
            Err(LoadError::NoBoard { .. }) => StoredBoard::from_value(json!({
                "version": BOARD_VERSION,
                "session": {"archived": false},
                "items": {},
                "deliveries": {},
            }))
            .expect("a session board"),
            Err(error) => panic!("the board of {sid}: {error}"),
        };
        let mut session = board.session_mut();
        for (key, value) in fields.as_object().expect("the fields of a session") {
            session.set(key, value.clone());
        }
        session.set_updated_at(&format_seconds(Timestamp::now()));
        store.save(sid, &board).expect("the board is written");
    }

    pub fn item(&self, sid: &str, item_id: &str, fields: &Value) {
        self.sb_ok(&["item", "--session", sid, item_id, &fields.to_string()]);
    }

    /// Moves a row of the deploy hub `sid` on to `state`.
    pub fn deployment_state(&self, sid: &str, row: &str, state: &str) {
        self.sb_ok(&["deployment", "state", "--session", sid, row, state]);
    }

    pub fn show(&self, sid: &str) -> Value {
        let text = self.sb_ok(&["show", "--session", sid]);
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("JSON ({error}): {text}"))
    }

    pub fn board_item(&self, sid: &str, item_id: &str) -> Value {
        self.show(sid)["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["id"] == item_id)
            .unwrap_or_else(|| panic!("item {item_id} is not on the board of {sid}"))
            .clone()
    }

    /// Marks the session's Claude Code as ended, as the `SessionEnd` hook does.
    pub fn make_ended(&self, sid: &str) {
        self.store().end_lifeline(sid).expect("the lifeline ends");
    }

    pub(super) fn store(&self) -> Store {
        Store::new(self.state())
    }
}
