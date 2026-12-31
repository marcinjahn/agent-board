//! The JSON text of the state files and of the server's replies.

use serde::Serialize;

/// Renders a board file: one field to a line, so that it can be read and compared.
#[must_use]
pub fn to_file_text(value: &impl Serialize) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|error| {
        unreachable!("a JSON document always serializes into memory: {error}")
    })
}

/// Renders an HTTP reply or an event-log line, on one line.
#[must_use]
pub fn to_compact_text(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|error| {
        unreachable!("a JSON document always serializes into memory: {error}")
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_board_file_keeps_the_order_of_its_keys() {
        let board = json!({"z": "ż", "a": []});

        assert_eq!(to_file_text(&board), "{\n  \"z\": \"ż\",\n  \"a\": []\n}");
        assert_eq!(to_compact_text(&board), r#"{"z":"ż","a":[]}"#);
    }
}
