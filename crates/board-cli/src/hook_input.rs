//! Reading the JSON a hook receives on stdin.
//!
//! An input can be many megabytes long, since the one of an edit holds the whole file. It is read
//! as a stream, and only what the caller names is kept of it.

use std::env;
use std::fmt;
use std::io::{BufReader, Read};

use board_core::id::is_valid_id;
use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

/// The longest input [`read_valid_session_id`] accepts.
const INPUT_LIMIT: u64 = 1024 * 1024;
/// The most bytes that are kept of one text.
const TEXT_LIMIT: usize = 1024 * 1024;

/// What is kept of a value. A text, number or mark is always kept, a text up to [`TEXT_LIMIT`].
#[derive(Debug)]
pub(crate) enum Kept {
    /// All of it.
    Whole,
    /// Of an object the named fields, and of each entry of a list what `items` says, or nothing
    /// without it.
    Parts {
        fields: &'static [(&'static str, Kept)],
        items: Option<&'static Kept>,
    },
}

impl Kept {
    /// Nothing of an object or a list.
    pub(crate) const PLAIN: Self = Self::fields(&[]);

    pub(crate) const fn fields(fields: &'static [(&'static str, Self)]) -> Self {
        Self::Parts {
            fields,
            items: None,
        }
    }

    pub(crate) const fn items(items: &'static Self) -> Self {
        Self::Parts {
            fields: &[],
            items: Some(items),
        }
    }

    fn of_field(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Whole => Some(self),
            Self::Parts { fields, .. } => named(fields, name),
        }
    }

    const fn of_items(&self) -> Option<&Self> {
        match self {
            Self::Whole => Some(self),
            Self::Parts { items, .. } => *items,
        }
    }
}

fn named<'a>(fields: &'a [(&'static str, Kept)], name: &str) -> Option<&'a Kept> {
    fields
        .iter()
        .find(|(field, _)| *field == name)
        .map(|(_, kept)| kept)
}

/// What was read of a hook input.
#[derive(Debug, PartialEq)]
pub(crate) struct HookInput {
    pub(crate) fields: Map<String, Value>,
    /// Whether the input was one whole JSON object. If not, `fields` holds those before the place
    /// where it could not be read any further.
    pub(crate) is_whole: bool,
}

/// Reads the hook input, keeping the named fields of it.
pub(crate) fn read(stdin: impl Read, kept: &[(&'static str, Kept)]) -> HookInput {
    let mut fields = Map::new();
    let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(stdin));
    let is_whole = deserializer
        .deserialize_map(InputVisitor {
            kept,
            fields: &mut fields,
        })
        .and_then(|()| deserializer.end())
        .is_ok();
    HookInput { fields, is_whole }
}

/// Puts the fields into a map outside of it, where they outlast an error further on.
struct InputVisitor<'a> {
    kept: &'a [(&'static str, Kept)],
    fields: &'a mut Map<String, Value>,
}

impl<'de> Visitor<'de> for InputVisitor<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        read_fields(map, |name| named(self.kept, name), self.fields)
    }
}

fn read_fields<'de, 'k, A: MapAccess<'de>>(
    mut map: A,
    kept: impl Fn(&str) -> Option<&'k Kept>,
    fields: &mut Map<String, Value>,
) -> Result<(), A::Error> {
    while let Some(name) = map.next_key::<String>()? {
        if let Some(kept) = kept(&name) {
            let value = map.next_value_seed(ValueReader(kept))?;
            fields.insert(name, value);
        } else {
            map.next_value::<IgnoredAny>()?;
        }
    }
    Ok(())
}

struct ValueReader<'a>(&'a Kept);

impl<'de> DeserializeSeed<'de> for ValueReader<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ValueReader<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<Value, E> {
        Ok(text[..text.floor_char_boundary(TEXT_LIMIT)].into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Value, A::Error> {
        let mut entries = Vec::new();
        if let Some(kept) = self.0.of_items() {
            while let Some(entry) = list.next_element_seed(ValueReader(kept))? {
                entries.push(entry);
            }
        } else {
            while list.next_element::<IgnoredAny>()?.is_some() {}
        }
        Ok(Value::Array(entries))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Value, A::Error> {
        let mut fields = Map::new();
        read_fields(map, |name| self.0.of_field(name), &mut fields)?;
        Ok(Value::Object(fields))
    }
}

/// The `session_id` of the hook input, which must be a valid id. `None` for input that is too
/// long, is not a JSON object or lacks one.
pub(crate) fn read_valid_session_id(stdin: impl Read) -> Option<String> {
    // The limit cuts a longer input off, which then is not whole.
    let mut input = read(stdin.take(INPUT_LIMIT), &[("session_id", Kept::PLAIN)]);
    valid_session_id(&mut input.fields).filter(|_| input.is_whole)
}

/// The working directory of this process, which stands in for a `cwd` the input does not give.
pub(crate) fn current_dir() -> Option<String> {
    env::current_dir().ok()?.into_os_string().into_string().ok()
}

/// The real path of the user's home directory.
pub(crate) fn real_home_dir() -> Option<String> {
    let home = env::home_dir()?.canonicalize().ok()?;
    home.into_os_string().into_string().ok()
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

    use serde_json::json;

    use super::*;

    const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";

    const KEPT: &[(&str, Kept)] = &[
        ("session_id", Kept::PLAIN),
        ("cwd", Kept::PLAIN),
        ("whole", Kept::Whole),
        (
            "part",
            Kept::Parts {
                fields: &[("kept", Kept::PLAIN)],
                items: Some(&Kept::fields(&[("kept", Kept::PLAIN)])),
            },
        ),
    ];

    fn directory_of(input: &str) -> Option<String> {
        let mut input = read(input.as_bytes(), KEPT);
        assert!(input.is_whole);
        working_directory(&mut input.fields, || Some("/here".to_owned()))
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
    fn only_the_named_parts_of_an_input_are_kept() {
        let parts = |part: Value| {
            let input = json!({"other": {"kept": 1}, "part": part}).to_string();
            let mut input = read(input.as_bytes(), KEPT);
            assert!(input.is_whole);
            assert_eq!(input.fields.len(), 1);
            input.fields.remove("part").expect("the part")
        };

        for (given, kept) in [
            (json!({"kept": "a", "other": "b"}), json!({"kept": "a"})),
            (json!({"kept": {"other": 1}}), json!({"kept": {}})),
            (
                json!([{"kept": -1, "other": 1}, "text", [1]]),
                json!([{"kept": -1}, "text", []]),
            ),
            (json!("text"), json!("text")),
            (json!(1.5), json!(1.5)),
            (json!(null), json!(null)),
        ] {
            assert_eq!(parts(given.clone()), kept, "{given}");
        }
    }

    #[test]
    fn a_whole_value_is_kept_with_all_it_holds() {
        let whole = json!({"b": [1, {"c": null}], "a": {"d": [true]}});
        let input = json!({"whole": whole}).to_string();

        assert_eq!(read(input.as_bytes(), KEPT).fields["whole"], whole);
    }

    #[test]
    fn a_kept_text_is_cut_between_characters() {
        let text = format!("x{}", "é".repeat(TEXT_LIMIT));
        let input = json!({"cwd": text, "part": "after"}).to_string();

        let input = read(input.as_bytes(), KEPT);

        let kept = input.fields["cwd"].as_str().expect("a text");
        assert_eq!(kept.len(), TEXT_LIMIT - 1);
        assert!(text.starts_with(kept));
        assert_eq!(input.fields["part"], "after");
    }

    #[test]
    fn input_that_is_not_one_json_object_is_not_whole() {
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
        ] {
            let read = read(input.as_bytes(), KEPT);

            assert!(!read.is_whole, "{input}");
            assert_eq!(read.fields, Map::new(), "{input}");
        }
    }

    #[test]
    fn the_fields_before_the_damage_are_kept() {
        for input in [
            r#"{"session_id": "s1"} x"#,
            r#"{"session_id": "s1", "#,
            r#"{"session_id": "s1", "other": "br"#,
            r#"{"session_id": "s1", "cwd": "br"#,
            r#"{"session_id": "s1", "cwd": nope, "part": 1}"#,
        ] {
            let read = read(input.as_bytes(), KEPT);

            assert!(!read.is_whole, "{input}");
            assert_eq!(Value::Object(read.fields), json!({"session_id": "s1"}));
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
        let damaged = format!(r#"{{"session_id": "{SID}"}} x"#);
        assert_eq!(read_valid_session_id(damaged.as_bytes()), None);
    }

    #[test]
    fn a_session_id_is_read_from_an_input_within_the_limit() {
        let head = format!(r#"{{"session_id": "{SID}", "pad": ""#);
        let tail = r#""}"#;
        let padding = |length: usize| {
            let fill = length - head.len() - tail.len();
            format!("{head}{}{tail}", "x".repeat(fill))
        };
        let limit = usize::try_from(INPUT_LIMIT).expect("a size");

        assert!(read_valid_session_id(padding(limit).as_bytes()).is_some());
        assert_eq!(read_valid_session_id(padding(limit + 1).as_bytes()), None);
    }

    #[test]
    fn a_reader_that_fails_gives_nothing() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("closed"))
            }
        }

        let input = read(Broken, KEPT);

        assert!(!input.is_whole);
        assert_eq!(input.fields, Map::new());
    }
}
