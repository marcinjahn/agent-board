//! What a reply of the server to the watcher means: an end of the watcher, with the lines the
//! session reads, or nothing yet.

use serde_json::{Map, Value};

/// Why the watcher ended without an error, as the server's event log names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reason {
    HandedBack,
    Requested,
    NothingLeft,
    Superseded,
}

impl Reason {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::HandedBack => "handed_back",
            Self::Requested => "requested",
            Self::NothingLeft => "nothing_left",
            Self::Superseded => "superseded",
        }
    }
}

/// How a reply ended the watcher: the lines it prints, and the reason and detail it reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Ending {
    pub lines: Vec<String>,
    pub reason: Reason,
    pub detail: String,
}

impl Ending {
    /// The end that `reply` calls for, or `None` while the watcher is to keep holding.
    pub(super) fn of(reply: &Map<String, Value>) -> Option<Self> {
        if reply.get("superseded").is_some_and(is_truthy) {
            return Some(Self::without_detail(
                "superseded by a newer watcher",
                Reason::Superseded,
            ));
        }
        let handed_back = entries(reply, "handedBack");
        let requests = entries(reply, "requests");
        if !handed_back.is_empty() || !requests.is_empty() {
            let lines = handed_back
                .iter()
                .map(handed_back_line)
                .chain(requests.iter().map(|request| {
                    format!(
                        "{}: requested {}",
                        interpolated(request.get("id")),
                        interpolated(request.get("url"))
                    )
                }))
                .collect();
            let detail = handed_back
                .iter()
                .chain(requests)
                .map(|entry| interpolated(entry.get("id")))
                .collect::<Vec<_>>()
                .join(", ");
            let reason = if handed_back.is_empty() {
                Reason::Requested
            } else {
                Reason::HandedBack
            };
            return Some(Self {
                lines,
                reason,
                detail,
            });
        }
        if reply.get("watching").and_then(Value::as_f64) == Some(0.0) {
            return Some(Self::without_detail(
                "nothing left to watch",
                Reason::NothingLeft,
            ));
        }
        None
    }

    fn without_detail(line: &str, reason: Reason) -> Self {
        Self {
            lines: vec![line.to_owned()],
            reason,
            detail: String::new(),
        }
    }
}

/// The entries of a list in the reply. A list the server left out has none.
fn entries<'a>(reply: &'a Map<String, Value>, name: &str) -> &'a [Value] {
    reply
        .get(name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// `<id>: done[ by an agent[ <note>]]`, or `<id>: answer <answer>`.
fn handed_back_line(entry: &Value) -> String {
    let id = interpolated(entry.get("id"));
    if !entry.get("done").is_some_and(is_truthy) {
        return format!("{id}: answer {}", to_json(entry.get("answer")));
    }
    let mut line = format!("{id}: done");
    if entry.get("by").and_then(Value::as_str) == Some("agent") {
        line.push_str(" by an agent");
        if let Some(note) = entry.get("note").filter(|note| is_truthy(note)) {
            line.push(' ');
            line.push_str(&to_json(Some(note)));
        }
    }
    line
}

/// jq's truthiness, in which only `null` and `false` are false.
fn is_truthy(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
}

/// A value as jq interpolates it into a string: a string as it is, anything else as JSON.
fn interpolated(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        other => to_json(other),
    }
}

/// A value as jq's `tojson` writes it, a missing one as `null`. jq escapes DEL, which
/// `serde_json` leaves as it is.
fn to_json(value: Option<&Value>) -> String {
    value
        .unwrap_or(&Value::Null)
        .to_string()
        .replace('\u{7f}', "\\u007f")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ending(reply: &Value) -> Option<Ending> {
        Ending::of(reply.as_object().expect("an object"))
    }

    fn lines(reply: &Value) -> Vec<String> {
        ending(reply).expect("an end").lines
    }

    #[test]
    fn a_reply_with_nothing_to_report_keeps_the_watcher_holding() {
        assert_eq!(
            ending(&json!({"handedBack": [], "requests": [], "watching": 2})),
            None
        );
        assert_eq!(ending(&json!({"superseded": false, "watching": 1})), None);
        assert_eq!(ending(&json!({})), None);
    }

    #[test]
    fn superseded_comes_first() {
        let reply = json!({
            "superseded": true,
            "handedBack": [{"id": "a", "answer": "x"}],
            "watching": 0
        });

        assert_eq!(
            ending(&reply),
            Some(Ending {
                lines: vec!["superseded by a newer watcher".to_owned()],
                reason: Reason::Superseded,
                detail: String::new(),
            })
        );
    }

    #[test]
    fn answers_are_written_as_json() {
        let reply = json!({
            "handedBack": [
                {"id": "pick-ttl", "answer": "5 \"minutes\""},
                {"id": "n", "answer": 5},
                {"id": "missing"},
                {"id": "del", "answer": "a\u{7f}b\u{1}é"}
            ],
            "requests": []
        });

        assert_eq!(
            lines(&reply),
            [
                r#"pick-ttl: answer "5 \"minutes\"""#,
                "n: answer 5",
                "missing: answer null",
                r#"del: answer "a\u007fb\u0001é""#,
            ]
        );
    }

    #[test]
    fn a_done_says_who_did_it_and_what_the_agent_noted() {
        let reply = json!({
            "handedBack": [
                {"id": "merge", "done": true},
                {"id": "user", "done": true, "by": "user", "note": "ignored"},
                {"id": "bare", "done": true, "by": "agent"},
                {"id": "noted", "done": true, "by": "agent", "note": "the \"old\" one"},
                {"id": "empty", "done": true, "by": "agent", "note": ""},
                {"id": "null", "done": true, "by": "agent", "note": null},
                {"id": "false", "done": true, "by": "agent", "note": false}
            ]
        });

        assert_eq!(
            lines(&reply),
            [
                "merge: done",
                "user: done",
                "bare: done by an agent",
                r#"noted: done by an agent "the \"old\" one""#,
                r#"empty: done by an agent """#,
                "null: done by an agent",
                "false: done by an agent",
            ]
        );
    }

    #[test]
    fn a_hand_back_that_is_not_done_is_an_answer() {
        assert_eq!(
            lines(&json!({"handedBack": [{"id": "a", "done": false, "answer": "y"}]})),
            [r#"a: answer "y""#]
        );
    }

    #[test]
    fn requests_follow_the_hand_backs_and_ids_and_urls_are_raw() {
        let reply = json!({
            "handedBack": [{"id": "a", "done": true}],
            "requests": [{"id": "deploy-x-1", "url": "https://example.com/x/pull/1"}],
            "watching": 0
        });

        assert_eq!(
            ending(&reply),
            Some(Ending {
                lines: vec![
                    "a: done".to_owned(),
                    "deploy-x-1: requested https://example.com/x/pull/1".to_owned(),
                ],
                reason: Reason::HandedBack,
                detail: "a, deploy-x-1".to_owned(),
            })
        );
    }

    #[test]
    fn requests_alone_end_the_watcher_as_requested() {
        let reply = json!({
            "handedBack": [],
            "requests": [{"id": "r1", "url": "u1"}, {"id": "r2", "url": "u2"}]
        });

        let ending = ending(&reply).expect("an end");

        assert_eq!(ending.reason, Reason::Requested);
        assert_eq!(ending.detail, "r1, r2");
    }

    #[test]
    fn nothing_left_once_no_item_is_watched() {
        for watching in [json!(0), json!(0.0)] {
            assert_eq!(
                ending(&json!({"handedBack": [], "requests": [], "watching": watching})),
                Some(Ending {
                    lines: vec!["nothing left to watch".to_owned()],
                    reason: Reason::NothingLeft,
                    detail: String::new(),
                })
            );
        }
    }

    #[test]
    fn reasons_have_the_names_of_the_event_log() {
        assert_eq!(
            [
                Reason::HandedBack,
                Reason::Requested,
                Reason::NothingLeft,
                Reason::Superseded
            ]
            .map(Reason::as_str),
            ["handed_back", "requested", "nothing_left", "superseded"]
        );
    }
}
