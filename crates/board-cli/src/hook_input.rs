//! Reading the JSON a hook receives on stdin.

use std::env;
use std::io::Read;

use board_core::id::is_valid_id;
use serde_json::{Map, Value};

/// What a hook may send before its input counts as bad.
const INPUT_LIMIT: u64 = 1024 * 1024;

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

    const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";

    fn fields(input: &str) -> Option<Map<String, Value>> {
        read_fields(input.as_bytes())
    }

    fn directory_of(input: &str) -> Option<String> {
        let mut fields = fields(input).expect("an object");
        working_directory(&mut fields, || Some("/here".to_owned()))
    }

    #[test]
    fn the_working_directory_is_the_one_of_the_input() {
        assert_eq!(
            directory_of(r#"{"cwd": "/work/api", "other": 1}"#),
            Some("/work/api".to_owned())
        );
    }

    #[test]
    fn the_current_directory_stands_in_for_a_working_directory_that_is_not_text() {
        for input in [
            "{}",
            r#"{"cwd": ""}"#,
            r#"{"cwd": null}"#,
            r#"{"cwd": 7}"#,
            r#"{"cwd": ["/a"]}"#,
        ] {
            assert_eq!(directory_of(input), Some("/here".to_owned()), "{input}");
        }
    }

    #[test]
    fn there_may_be_no_working_directory_at_all() {
        assert_eq!(working_directory(&mut Map::new(), || None), None);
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
            assert_eq!(fields(input), None, "{input}");
        }
    }

    #[test]
    fn a_session_id_is_read_when_it_is_a_valid_id() {
        let input = format!(r#"{{"session_id": "{SID}"}}"#);

        assert_eq!(
            read_valid_session_id(input.as_bytes()),
            Some(SID.to_owned())
        );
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
            let input = format!(r#"{{"session_id": {id}}}"#);

            assert_eq!(read_valid_session_id(input.as_bytes()), None, "{input}");
        }
        assert_eq!(read_valid_session_id(&b"{}"[..]), None);
    }

    #[test]
    fn input_over_the_limit_is_given_up_and_input_at_it_is_not() {
        let head = r#"{"pad": ""#;
        let tail = r#""}"#;
        let padding = |length: usize| {
            let fill = length - head.len() - tail.len();
            format!("{head}{}{tail}", "x".repeat(fill))
        };
        let limit = usize::try_from(INPUT_LIMIT).expect("a size");

        assert!(fields(&padding(limit)).is_some());
        assert_eq!(fields(&padding(limit + 1)), None);
    }

    #[test]
    fn input_that_cannot_be_read_is_given_up() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("closed"))
            }
        }

        assert_eq!(read_fields(Broken), None);
    }
}
