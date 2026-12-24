//! The JSON object a command takes as an argument or on stdin, and how JSON is printed.

use std::io::{self, Read};

use board_core::board::Fields;
use serde_json::Value;

use crate::commands::Failure;

/// The fields a command changes, with the keys in the order they were given: the argument, or else
/// all of stdin.
///
/// # Errors
///
/// Fails when what is given is not one JSON object.
pub fn object_argument(arg: Option<String>) -> Result<Fields, Failure> {
    object_from(arg, io::stdin().lock())
}

fn object_from(arg: Option<String>, mut stdin: impl Read) -> Result<Fields, Failure> {
    let text = arg.unwrap_or_else(|| {
        let mut input = Vec::new();
        // What was read before a failure is all there is, as it is for `cat`.
        let _ = stdin.read_to_end(&mut input);
        String::from_utf8_lossy(&input).into_owned()
    });
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(object)) => Ok(object),
        _ => Err(Failure::new(
            "expected a JSON object, as an argument or on stdin",
        )),
    }
}

/// Prints a server's reply as indented JSON, as `jq .` does.
///
/// # Errors
///
/// Fails when the reply is not JSON.
pub fn print_pretty(reply: &str) -> Result<(), Failure> {
    println!("{}", pretty(reply)?);
    Ok(())
}

fn pretty(reply: &str) -> Result<String, Failure> {
    serde_json::from_str::<Value>(reply)
        .and_then(|value| serde_json::to_string_pretty(&value))
        .map_err(|_| Failure::new("the board server gave an answer that is not JSON"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(arg: Option<&str>, stdin: &str) -> Result<String, String> {
        object_from(arg.map(str::to_owned), stdin.as_bytes())
            .map(|fields| Value::Object(fields).to_string())
            .map_err(|failure| failure.message().unwrap_or_default().to_owned())
    }

    const NOT_AN_OBJECT: &str = "expected a JSON object, as an argument or on stdin";

    #[test]
    fn an_argument_is_compacted_with_its_keys_in_order() {
        assert_eq!(
            object(
                Some(" {\"b\": 1,\n \"a\": [1, 2], \"c\": {\"z\": null}} "),
                "ignored"
            ),
            Ok(r#"{"b":1,"a":[1,2],"c":{"z":null}}"#.to_owned())
        );
    }

    #[test]
    fn without_an_argument_stdin_is_read() {
        assert_eq!(object(None, "\n{\"a\": 1}\n"), Ok(r#"{"a":1}"#.to_owned()));
    }

    #[test]
    fn anything_but_one_object_fails() {
        for input in ["", "  ", "[1]", "\"a\"", "7", "null", "{", "{} {}", "{} x"] {
            assert_eq!(
                object(Some(input), ""),
                Err(NOT_AN_OBJECT.to_owned()),
                "{input:?}"
            );
            assert_eq!(
                object(None, input),
                Err(NOT_AN_OBJECT.to_owned()),
                "{input:?}"
            );
        }
    }

    #[test]
    fn replies_are_indented_by_two_spaces() {
        let expected = r#"{
  "a": [
    1,
    {
      "b": null
    }
  ],
  "c": {},
  "d": []
}"#;
        assert_eq!(
            pretty(r#"{"a":[1,{"b":null}],"c":{},"d":[]}"#).expect("JSON"),
            expected
        );
    }

    #[test]
    fn a_reply_that_is_not_json_fails() {
        let failure = pretty("<html>").expect_err("not JSON");
        assert_eq!(
            failure.message(),
            Some("the board server gave an answer that is not JSON")
        );
    }
}
