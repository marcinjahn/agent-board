//! The board through `sb`, as the sessions use it.

use serde_json::{Value, json};

use super::Board;

impl Board {
    /// What `sb` printed, for a run that must succeed.
    pub fn sb_ok(&self, args: &[&str]) -> String {
        self.sb_ok_with(args, "")
    }

    fn sb_ok_with(&self, args: &[&str], stdin: &str) -> String {
        let output = self.sb_with(args, stdin, &[]);
        assert!(output.success(), "sb {args:?}: {}", output.stderr);
        output.stdout
    }

    pub fn session(&self, sid: &str, fields: &Value) {
        self.sb_ok(&["session", sid, &fields.to_string()]);
    }

    pub fn item(&self, sid: &str, item_id: &str, fields: &Value) {
        self.sb_ok(&["item", "--session", sid, item_id, &fields.to_string()]);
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
        self.sb_ok_with(&["ended"], &json!({"session_id": sid}).to_string());
    }
}
