//! Reading the session id from the JSON a hook receives on stdin.

use std::env;
use std::io::Read;

use board_core::id::is_valid_id;
use serde_json::{Map, Value};

use crate::commands::Failure;

/// `jq`'s exit status for input that is not JSON.
const NOT_JSON: u8 = 2;
/// `jq`'s exit status for indexing something that is not an object.
const NOT_AN_OBJECT: u8 = 5;
/// What a hook may send before its input counts as bad.
const INPUT_LIMIT: u64 = 1024 * 1024;

/// What the hook input says about the session.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Session {
    pub(crate) sid: String,
    pub(crate) cwd: String,
}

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

/// The session the hook input is about: its `session_id`, which must be a valid id, and its
/// `cwd`, or else the directory `current_dir` gives. `None` for input that is too long, is not a
/// JSON object or lacks either.
pub(crate) fn read_session(
    stdin: impl Read,
    current_dir: impl FnOnce() -> Option<String>,
) -> Option<Session> {
    let mut fields = read_fields(stdin)?;
    let sid = valid_session_id(&mut fields)?;
    let cwd = working_directory(&mut fields, current_dir)?;
    Some(Session { sid, cwd })
}

/// The `session_id` of the hook input, which must be a valid id. `None` for input that is too
/// long, is not a JSON object or lacks one.
pub(crate) fn read_valid_session_id(stdin: impl Read) -> Option<String> {
    valid_session_id(&mut read_fields(stdin)?)
}

/// The fields of the hook input. `None` for input that is too long or is not a JSON object.
pub(crate) fn read_fields(stdin: impl Read) -> Option<Map<String, Value>> {
    let mut input = Vec::new();
    let mut limited = stdin.take(INPUT_LIMIT + 1);
    limited.read_to_end(&mut input).ok()?;
    if limited.limit() == 0 {
        return None;
    }
    match serde_json::from_slice(&input).ok()? {
        Value::Object(fields) => Some(fields),
        _ => None,
    }
}

/// The working directory of this process, which stands in for a `cwd` the input does not give.
pub(crate) fn current_dir() -> Option<String> {
    env::current_dir().ok()?.into_os_string().into_string().ok()
}

/// Takes the `session_id` out of `fields`, which must be a valid id.
pub(crate) fn valid_session_id(fields: &mut Map<String, Value>) -> Option<String> {
    text(fields, "session_id").filter(|sid| is_valid_id(sid))
}

/// Takes the `cwd` out of `fields`, or else gives the directory `current_dir` gives.
pub(crate) fn working_directory(
    fields: &mut Map<String, Value>,
    current_dir: impl FnOnce() -> Option<String>,
) -> Option<String> {
    text(fields, "cwd")
        .filter(|cwd| !cwd.is_empty())
        .or_else(current_dir)
}

fn text(fields: &mut Map<String, Value>, name: &str) -> Option<String> {
    match fields.remove(name)? {
        Value::String(text) => Some(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::io;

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

    const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";

    fn session(input: &str) -> Option<Session> {
        read_session(input.as_bytes(), || Some("/here".to_owned()))
    }

    fn session_of(cwd: &str) -> Session {
        Session {
            sid: SID.to_owned(),
            cwd: cwd.to_owned(),
        }
    }

    #[test]
    fn the_session_id_and_the_working_directory_are_read() {
        let input = format!(r#"{{"session_id": "{SID}", "cwd": "/work/api", "other": 1}}"#);

        assert_eq!(session(&input), Some(session_of("/work/api")));
    }

    #[test]
    fn the_current_directory_stands_in_for_a_working_directory_that_is_not_text() {
        for cwd in [
            String::new(),
            r#""cwd": "","#.to_owned(),
            r#""cwd": null,"#.to_owned(),
            r#""cwd": 7,"#.to_owned(),
            r#""cwd": ["/a"],"#.to_owned(),
        ] {
            let input = format!(r#"{{{cwd} "session_id": "{SID}"}}"#);

            assert_eq!(session(&input), Some(session_of("/here")), "{input}");
        }
    }

    #[test]
    fn a_session_without_any_working_directory_is_given_up() {
        let input = format!(r#"{{"session_id": "{SID}"}}"#);

        assert_eq!(read_session(input.as_bytes(), || None), None);
    }

    #[test]
    fn input_that_is_not_a_json_object_is_given_up() {
        for input in [
            "",
            " \n",
            "nope",
            "{",
            "null",
            "[]",
            r#"[{"session_id": "s1"}]"#,
            r#""s1""#,
            "7",
            r#"{"session_id": "s1"} x"#,
        ] {
            assert_eq!(session(input), None, "{input}");
        }
    }

    #[test]
    fn a_session_id_that_is_not_a_valid_id_is_given_up() {
        for id in [
            r#""""#,
            r#"".hidden""#,
            r#""a/b""#,
            r#""a b""#,
            r#""../x""#,
            "null",
            "42",
            "true",
            r#"["s1"]"#,
        ] {
            let input = format!(r#"{{"session_id": {id}, "cwd": "/work"}}"#);

            assert_eq!(session(&input), None, "{input}");
        }
        assert_eq!(session(r#"{"cwd": "/work"}"#), None);
    }

    #[test]
    fn input_over_the_limit_is_given_up_and_input_at_it_is_not() {
        let head = format!(r#"{{"session_id": "{SID}", "cwd": "/work", "pad": ""#);
        let tail = r#""}"#;
        let padding = |length: usize| {
            let fill = length - head.len() - tail.len();
            format!("{head}{}{tail}", "x".repeat(fill))
        };
        let limit = usize::try_from(INPUT_LIMIT).expect("a size");

        assert_eq!(session(&padding(limit)), Some(session_of("/work")));
        assert_eq!(session(&padding(limit + 1)), None);
    }

    #[test]
    fn input_that_cannot_be_read_is_given_up() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("closed"))
            }
        }

        assert_eq!(read_session(Broken, || Some("/here".to_owned())), None);
    }

    #[test]
    fn the_session_id_alone_needs_no_working_directory() {
        let input = format!(r#"{{"session_id": "{SID}"}}"#);

        assert_eq!(
            read_valid_session_id(input.as_bytes()),
            Some(SID.to_owned())
        );
        assert_eq!(read_valid_session_id(&b"{}"[..]), None);
        assert_eq!(
            read_valid_session_id(&br#"{"session_id": "../x"}"#[..]),
            None
        );
    }
}
