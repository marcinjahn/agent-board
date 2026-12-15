//! Reading the session id from the JSON a hook receives on stdin.

use std::io::Read;

use serde_json::Value;

use crate::commands::Failure;

/// `jq`'s exit status for input that is not JSON.
const NOT_JSON: u8 = 2;
/// `jq`'s exit status for indexing something that is not an object.
const NOT_AN_OBJECT: u8 = 5;

/// The `session_id` of the hook input, which is `jq -r '.session_id // empty'`: nothing for input
/// that is empty, `null`, or without a session id other than `false`, and the text of any other
/// value.
///
/// # Errors
///
/// Fails with the exit status of `jq` when the input cannot be read, is not JSON, or is JSON
/// other than an object or `null`.
pub fn read_session_id(mut stdin: impl Read) -> Result<Option<String>, Failure> {
    let mut input = Vec::new();
    stdin
        .read_to_end(&mut input)
        .map_err(|error| Failure::new(format!("cannot read the hook input: {error}")))?;
    // `jq` reads what is not valid UTF-8 as the replacement character.
    let input = String::from_utf8_lossy(&input);
    if input.trim().is_empty() {
        return Ok(None);
    }
    let value: Value = serde_json::from_str(&input)
        .map_err(|_| Failure::with_code("the hook input is not JSON", NOT_JSON))?;
    match value {
        Value::Null => Ok(None),
        Value::Object(mut fields) => Ok(match fields.remove("session_id") {
            None | Some(Value::Null | Value::Bool(false)) => None,
            Some(Value::String(text)) => Some(text),
            Some(other) => Some(other.to_string()),
        }),
        _ => Err(Failure::with_code(
            "the hook input is not a JSON object",
            NOT_AN_OBJECT,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(input: &str) -> Result<Option<String>, Failure> {
        read_session_id(input.as_bytes())
    }

    fn session_id(input: &str) -> Option<String> {
        read(input).expect("a readable input")
    }

    fn failure(input: &str) -> (Option<String>, u8) {
        let failure = read(input).expect_err("a failure");
        (failure.message().map(str::to_owned), failure.code())
    }

    #[test]
    fn empty_input_has_no_session_id() {
        assert_eq!(session_id(""), None);
        assert_eq!(session_id(" \n\t"), None);
    }

    #[test]
    fn input_that_is_not_json_fails_like_jq() {
        for input in ["{", "nope", "{\"session_id\": }", "{} x"] {
            assert_eq!(
                failure(input),
                (Some("the hook input is not JSON".to_owned()), 2),
                "{input}"
            );
        }
    }

    #[test]
    fn null_has_no_session_id() {
        assert_eq!(session_id("null"), None);
    }

    #[test]
    fn json_other_than_an_object_fails_like_jq() {
        for input in ["[1]", "[]", "\"s1\"", "7", "true", "false"] {
            assert_eq!(
                failure(input),
                (Some("the hook input is not a JSON object".to_owned()), 5),
                "{input}"
            );
        }
    }

    #[test]
    fn a_missing_null_or_false_session_id_is_none() {
        for input in [
            "{}",
            r#"{"other": "s1"}"#,
            r#"{"session_id": null}"#,
            r#"{"session_id": false}"#,
        ] {
            assert_eq!(session_id(input), None, "{input}");
        }
    }

    #[test]
    fn a_string_session_id_is_itself() {
        assert_eq!(session_id(r#"{"session_id": "s1"}"#), Some("s1".to_owned()));
        assert_eq!(session_id(r#"{"session_id": ""}"#), Some(String::new()));
        assert_eq!(
            session_id(r#"{"session_id": "a\"bé"}"#),
            Some("a\"bé".to_owned())
        );
    }

    #[test]
    fn any_other_session_id_is_its_compact_json() {
        for (input, expected) in [
            (r#"{"session_id": 42}"#, "42"),
            (r#"{"session_id": true}"#, "true"),
            (r#"{"session_id": [1, "a"]}"#, r#"[1,"a"]"#),
            (r#"{"session_id": {"a": 1, "b": [ ]}}"#, r#"{"a":1,"b":[]}"#),
        ] {
            assert_eq!(session_id(input), Some(expected.to_owned()), "{input}");
        }
    }

    #[test]
    fn invalid_utf8_is_replaced() {
        assert_eq!(
            read_session_id(&b"{\"session_id\": \"a\xffb\"}"[..]).expect("readable"),
            Some("a\u{fffd}b".to_owned())
        );
    }
}
