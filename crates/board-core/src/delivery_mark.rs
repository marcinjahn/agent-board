//! The delivery mark, the token at the end of a message typed into a session, which the session
//! reports back once it has the message: `[[board:<session>-<reference>]]`.

use std::fmt::Display;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// The most marks one text or event gives.
pub const MARKS_MAX: usize = 20;

const OPENING: &str = "[[";
const NAMESPACE: &str = "board:";
const CLOSING: &str = "]]";
/// The longest text between the brackets of a mark.
const INSIDE_MAX_CHARS: usize = 48;
/// How much of a session's id its marks carry.
const SESSION_CHARS: usize = 8;

/// The mark of the input numbered `reference` on the board of the session `session_id`.
#[must_use]
pub fn mark(session_id: &str, reference: i64) -> String {
    ending_in(session_id, reference)
}

/// The mark of the message `message_id`, sent to the session `session_id` from its message box.
/// Such an id begins with a letter, so its mark is never that of an input.
#[must_use]
pub fn message_mark(session_id: &str, message_id: &str) -> String {
    ending_in(session_id, message_id)
}

fn ending_in(session_id: &str, reference: impl Display) -> String {
    let session: String = session_id.chars().take(SESSION_CHARS).collect();
    format!("{OPENING}{NAMESPACE}{session}-{reference}{CLOSING}")
}

/// `text` changed so that it holds no mark, and still reads the same.
pub(crate) fn without_marks(text: &str) -> String {
    text.replace(
        &format!("{OPENING}{NAMESPACE}"),
        &format!("{OPENING} {NAMESPACE}"),
    )
}

/// The marks anywhere in `text`, in the order they stand in, at most [`MARKS_MAX`] of them.
#[must_use]
pub fn find(text: &str) -> Vec<String> {
    text.match_indices(OPENING)
        .filter_map(|(start, _)| leading_mark(&text[start..]))
        .take(MARKS_MAX)
        .map(str::to_owned)
        .collect()
}

/// The mark `text` begins with.
fn leading_mark(text: &str) -> Option<&str> {
    let token = text.strip_prefix(OPENING)?.strip_prefix(NAMESPACE)?;
    let length =
        token.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')))?;
    let fits = length > 0 && NAMESPACE.len() + length <= INSIDE_MAX_CHARS;
    (fits && token[length..].starts_with(CLOSING))
        .then(|| &text[..OPENING.len() + NAMESPACE.len() + length + CLOSING.len()])
}

/// Reads a list of marks, keeping only the entries that are one mark each, within the limit of
/// [`find`]. A value of any other shape holds none, rather than being a reason to refuse what it
/// is part of.
pub(crate) fn deserialize_marks<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let Value::Array(entries) = Value::deserialize(deserializer)? else {
        return Ok(Vec::new());
    };
    Ok(entries
        .iter()
        .filter_map(Value::as_str)
        .filter(|entry| leading_mark(entry) == Some(entry))
        .take(MARKS_MAX)
        .map(str::to_owned)
        .collect())
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use serde_json::json;

    use super::*;
    use crate::id::is_valid_id;
    use crate::session_event::SessionEvent;

    const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
    const MARK: &str = "[[board:7d1f2c3e-12]]";

    fn event_with(marks: &Value) -> SessionEvent {
        let body = json!({
            "name": "work",
            "event": "UserPromptSubmit",
            "at": "2025-12-15T07:05:45.123Z",
            "marks": marks,
        });
        SessionEvent::deserialize(body).expect("parses")
    }

    #[test]
    fn a_mark_names_the_start_of_the_session_id_and_the_reference() {
        assert_eq!(mark(SID, 12), MARK);
        assert_eq!(mark("ab", 3), "[[board:ab-3]]");
    }

    #[test]
    fn the_mark_of_a_message_fits_the_limit_and_is_never_that_of_an_input() {
        let id = format!("m{}", "f".repeat(32));

        let made = message_mark(SID, &id);

        assert_eq!(made, format!("[[board:7d1f2c3e-{id}]]"));
        assert_eq!(find(&made), std::slice::from_ref(&made));
        for reference in [0, 12, i64::MAX, i64::MIN] {
            assert_ne!(made, mark(SID, reference));
        }
    }

    #[test]
    fn a_text_made_free_of_marks_has_none() {
        for (text, changed) in [
            ("no mark".to_owned(), "no mark".to_owned()),
            (
                format!("see {MARK}"),
                "see [[ board:7d1f2c3e-12]]".to_owned(),
            ),
            (format!("[{MARK}{MARK}"), {
                let mark = "[[ board:7d1f2c3e-12]]";
                format!("[{mark}{mark}")
            }),
        ] {
            let without = without_marks(&text);

            assert_eq!(without, changed);
            assert_eq!(find(&without), Vec::<String>::new());
        }
    }

    #[test]
    fn a_made_mark_is_found_for_every_character_an_id_may_hold() {
        let characters = ('a'..='z')
            .chain('A'..='Z')
            .chain('0'..='9')
            .chain(['_', '.', '-']);
        for character in characters {
            let sid = format!("a{character}{character}");
            assert!(is_valid_id(&sid), "{sid}");

            let made = mark(&sid, i64::MAX);

            assert_eq!(find(&made), std::slice::from_ref(&made), "{sid}");
        }
    }

    #[test]
    fn marks_are_found_wherever_they_stand() {
        let other = "[[board:ab-3]]";
        for (text, found) in [
            (MARK.to_owned(), vec![MARK]),
            (
                format!("Board: I have done \"x\" (item x). {MARK}"),
                vec![MARK],
            ),
            (format!("a draft{MARK} and more"), vec![MARK]),
            (format!("one {MARK}two {other}"), vec![MARK, other]),
            (format!("{MARK}{MARK}"), vec![MARK, MARK]),
            (
                format!("line\n\nline\r\n{MARK}\n{other}"),
                vec![MARK, other],
            ),
            (format!("é🦀[[{MARK}]]"), vec![MARK]),
            (format!("[[board:{MARK}"), vec![MARK]),
        ] {
            assert_eq!(find(&text), found, "{text:?}");
        }
    }

    #[test]
    fn text_that_only_looks_like_a_mark_is_not_one() {
        let too_long = format!("[[board:{}]]", "a".repeat(INSIDE_MAX_CHARS - 5));
        for text in [
            "",
            "no mark here",
            "[[board:]]",
            "[[board:ab-3",
            "[[board:ab-3]",
            "[board:ab-3]]",
            "[[Board:ab-3]]",
            "[[run-mark-0001]]",
            "[[board:ab 3]]",
            "[[board:ab\n-3]]",
            "[[board:ab:3]]",
            "[[board:é-3]]",
            "⟦board:ab-3⟧",
            &too_long,
        ] {
            assert_eq!(find(text), Vec::<String>::new(), "{text:?}");
        }
    }

    #[test]
    fn a_mark_may_fill_the_brackets_to_their_limit() {
        let longest = format!("[[board:{}]]", "a".repeat(INSIDE_MAX_CHARS - 6));

        assert_eq!(find(&longest), std::slice::from_ref(&longest));
    }

    #[test]
    fn no_more_marks_are_found_or_read_than_the_limit() {
        let marks: Vec<String> = (0..25).map(|reference| mark(SID, reference)).collect();

        assert_eq!(find(&marks.join(" ")), marks[..MARKS_MAX]);
        assert_eq!(event_with(&json!(marks)).marks, marks[..MARKS_MAX]);
    }

    #[test]
    fn the_marks_of_an_event_are_written_and_read() {
        let event = SessionEvent {
            marks: vec![MARK.to_owned()],
            ..SessionEvent::new("work", "UserPromptSubmit", Timestamp::UNIX_EPOCH)
        };

        let body = serde_json::to_value(&event).expect("serialises");

        assert_eq!(body["marks"], json!([MARK]));
        assert_eq!(
            SessionEvent::deserialize(body).expect("parses").marks,
            event.marks
        );
    }

    #[test]
    fn an_event_reads_only_what_is_a_mark() {
        for (marks, read) in [
            (json!(null), vec![]),
            (json!(MARK), vec![]),
            (json!(7), vec![]),
            (json!({"mark": MARK}), vec![]),
            (json!([]), vec![]),
            (
                json!([
                    7,
                    null,
                    [MARK],
                    "private text",
                    format!("private {MARK}"),
                    format!("{MARK} private"),
                    MARK,
                ]),
                vec![MARK],
            ),
        ] {
            assert_eq!(event_with(&marks).marks, read, "{marks}");
        }
    }
}
