//! JSON output that is byte-identical to Python's `json.dumps`.
//!
//! The state directory is shared with the Python board, so both implementations must write the
//! same bytes: a board file that is rewritten with no change must not churn, and the Python board
//! must be able to take over again at any time. That means `ensure_ascii=True` escaping, Python's
//! float `repr`, and Python's separators, none of which `serde_json` produces by default.

use std::io;

use serde::Serialize;
use serde_json::Value;
use serde_json::ser::{CharEscape, Formatter, Serializer};

/// Renders a board file the way `json.dumps(value, indent=1)` does.
#[must_use]
pub fn to_file_text(value: &impl Serialize) -> String {
    render(value, PythonFormatter::indented())
}

/// Renders an HTTP reply or an event-log line the way `json.dumps(value)` does.
#[must_use]
pub fn to_compact_text(value: &impl Serialize) -> String {
    render(value, PythonFormatter::compact())
}

/// Python truthiness of a JSON value: `null`, `false`, `0`, `0.0`, `""`, `[]` and `{}` are false.
#[must_use]
pub fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_none_or(|float| float != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

/// Python's `repr` of the value Python would have parsed it into, as it appears in the error
/// texts that quote a stored value.
///
/// Strings keep printable non-ASCII text unescaped, as Python does. What Python deems printable
/// comes from the Unicode database, which `std` lacks, so this treats control characters and
/// whitespace other than the space as the unprintable ones.
#[must_use]
pub fn python_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".to_owned(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() => python_float_repr(float),
            _ => number.to_string(),
        },
        Value::String(text) => python_str_repr(text),
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(python_repr).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(fields) => {
            let fields: Vec<_> = fields
                .iter()
                .map(|(key, value)| format!("{}: {}", python_str_repr(key), python_repr(value)))
                .collect();
            format!("{{{}}}", fields.join(", "))
        }
    }
}

fn python_str_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut repr = String::with_capacity(text.len() + 2);
    repr.push(quote);
    for character in text.chars() {
        match character {
            '\\' => repr.push_str("\\\\"),
            '\n' => repr.push_str("\\n"),
            '\r' => repr.push_str("\\r"),
            '\t' => repr.push_str("\\t"),
            _ if character == quote => {
                repr.push('\\');
                repr.push(character);
            }
            _ if character.is_control() || (character.is_whitespace() && character != ' ') => {
                let code = u32::from(character);
                let escaped = match code {
                    0..=0xff => format!("\\x{code:02x}"),
                    0x100..=0xffff => format!("\\u{code:04x}"),
                    _ => format!("\\U{code:08x}"),
                };
                repr.push_str(&escaped);
            }
            _ => repr.push(character),
        }
    }
    repr.push(quote);
    repr
}

fn render(value: &impl Serialize, formatter: PythonFormatter) -> String {
    let mut buffer = Vec::new();
    let mut serializer = Serializer::with_formatter(&mut buffer, formatter);
    if let Err(error) = value.serialize(&mut serializer) {
        unreachable!("a JSON document always serializes into memory: {error}");
    }
    String::from_utf8(buffer).unwrap_or_else(|error| {
        unreachable!("the formatter escapes everything outside printable ASCII: {error}")
    })
}

/// A `serde_json` formatter that lays out values like `json.dumps`, with or without `indent=1`.
struct PythonFormatter {
    indented: bool,
    depth: usize,
    has_value: bool,
}

impl PythonFormatter {
    const fn compact() -> Self {
        Self {
            indented: false,
            depth: 0,
            has_value: false,
        }
    }

    const fn indented() -> Self {
        Self {
            indented: true,
            depth: 0,
            has_value: false,
        }
    }

    fn write_newline_and_indent<W: ?Sized + io::Write>(&self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b"\n")?;
        (0..self.depth).try_for_each(|_| writer.write_all(b" "))
    }

    fn begin_container<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        open: &[u8],
    ) -> io::Result<()> {
        self.depth += 1;
        self.has_value = false;
        writer.write_all(open)
    }

    fn end_container<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        close: &[u8],
    ) -> io::Result<()> {
        self.depth -= 1;
        if self.indented && self.has_value {
            self.write_newline_and_indent(writer)?;
        }
        writer.write_all(close)
    }

    fn begin_element<W: ?Sized + io::Write>(&self, writer: &mut W, first: bool) -> io::Result<()> {
        if self.indented {
            if !first {
                writer.write_all(b",")?;
            }
            self.write_newline_and_indent(writer)
        } else if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }
}

impl Formatter for PythonFormatter {
    fn begin_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.begin_container(writer, b"[")
    }

    fn end_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.end_container(writer, b"]")
    }

    fn begin_array_value<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.begin_element(writer, first)
    }

    fn end_array_value<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.has_value = true;
        Ok(())
    }

    fn begin_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.begin_container(writer, b"{")
    }

    fn end_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.end_container(writer, b"}")
    }

    fn begin_object_key<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.begin_element(writer, first)
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b": ")
    }

    fn end_object_value<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.has_value = true;
        Ok(())
    }

    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(python_float_repr(value).as_bytes())
    }

    fn write_f32<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f32) -> io::Result<()> {
        // Python has only doubles, so a single precision value is written as the double it widens to.
        self.write_f64(writer, f64::from(value))
    }

    fn write_string_fragment<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        // Python leaves only printable ASCII unescaped, which is narrower than what `serde_json`
        // passes through: DEL and everything above it arrive here as plain text.
        let mut unescaped_from = 0;
        for (index, character) in fragment.char_indices() {
            if character.is_ascii() && character != '\x7f' {
                continue;
            }
            writer.write_all(&fragment.as_bytes()[unescaped_from..index])?;
            let mut units = [0_u16; 2];
            for unit in character.encode_utf16(&mut units) {
                write!(writer, "\\u{unit:04x}")?;
            }
            unescaped_from = index + character.len_utf8();
        }
        writer.write_all(&fragment.as_bytes()[unescaped_from..])
    }

    fn write_char_escape<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        escape: CharEscape,
    ) -> io::Result<()> {
        let short = match escape {
            CharEscape::Quote => "\\\"",
            CharEscape::ReverseSolidus => "\\\\",
            CharEscape::Solidus => "/",
            CharEscape::Backspace => "\\b",
            CharEscape::FormFeed => "\\f",
            CharEscape::LineFeed => "\\n",
            CharEscape::CarriageReturn => "\\r",
            CharEscape::Tab => "\\t",
            CharEscape::AsciiControl(byte) => return write!(writer, "\\u{byte:04x}"),
        };
        writer.write_all(short.as_bytes())
    }
}

/// Python's `repr(float)` for a finite value: the shortest digits that round-trip, in fixed
/// notation while the decimal exponent is within -4 and 15, and in scientific notation otherwise.
fn python_float_repr(value: f64) -> String {
    let formatted = format!("{value:e}");
    let (mantissa, exponent) = formatted
        .split_once('e')
        .unwrap_or_else(|| unreachable!("`{{:e}}` always writes an exponent: {formatted}"));
    let exponent: i32 = exponent
        .parse()
        .unwrap_or_else(|error| unreachable!("`{{:e}}` writes an integer exponent: {error}"));
    let (sign, mantissa) = mantissa
        .strip_prefix('-')
        .map_or(("", mantissa), |unsigned| ("-", unsigned));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();

    if (-4..16).contains(&exponent) {
        format!("{sign}{}", fixed_notation(&digits, exponent))
    } else {
        let (first, rest) = digits.split_at(1);
        let fraction = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        format!(
            "{sign}{first}{fraction}e{exponent_sign}{:02}",
            exponent.unsigned_abs()
        )
    }
}

/// Places the decimal point of `digits`, whose first digit stands at 10^`exponent`.
fn fixed_notation(digits: &str, exponent: i32) -> String {
    match usize::try_from(exponent) {
        Ok(integer_digits_before_point) => {
            let point = integer_digits_before_point + 1;
            if digits.len() <= point {
                format!("{digits:0<point$}.0")
            } else {
                format!("{}.{}", &digits[..point], &digits[point..])
            }
        }
        Err(_) => format!(
            "0.{}{digits}",
            "0".repeat(exponent.unsigned_abs() as usize - 1)
        ),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // The expected texts below were produced by Python's `json.dumps`.

    const NESTED_FILE: &str = r#"{
 "session": {
  "id": "abc",
  "title": "Za\u017c\u00f3\u0142\u0107 g\u0119\u015bl\u0105 ja\u017a\u0144 \ud83d\ude80",
  "needsYou": true,
  "note": null
 },
 "items": {
  "i1": {
   "title": "Naprawi\u0107 \"b\u0142\u0105d\"\n\tline",
   "seq": 3,
   "user": {
    "at": "2026-12-15T10:00:00Z",
    "input": "ok"
   },
   "deliveries": [
    {
     "at": 1765782345.1234567,
     "count": 1
    },
    {
     "at": 1e+16,
     "count": 0
    }
   ],
   "tags": [],
   "meta": {}
  }
 },
 "z": 1,
 "a": 2
}"#;

    const NESTED_COMPACT: &str = r#"{"session": {"id": "abc", "title": "Za\u017c\u00f3\u0142\u0107 g\u0119\u015bl\u0105 ja\u017a\u0144 \ud83d\ude80", "needsYou": true, "note": null}, "items": {"i1": {"title": "Naprawi\u0107 \"b\u0142\u0105d\"\n\tline", "seq": 3, "user": {"at": "2026-12-15T10:00:00Z", "input": "ok"}, "deliveries": [{"at": 1765782345.1234567, "count": 1}, {"at": 1e+16, "count": 0}], "tags": [], "meta": {}}}, "z": 1, "a": 2}"#;

    fn nested_board() -> Value {
        json!({
            "session": {
                "id": "abc",
                "title": "Zażółć gęślą jaźń 🚀",
                "needsYou": true,
                "note": null,
            },
            "items": {
                "i1": {
                    "title": "Naprawić \"błąd\"\n\tline",
                    "seq": 3,
                    "user": {"at": "2026-12-15T10:00:00Z", "input": "ok"},
                    "deliveries": [
                        {"at": 1_765_782_345.123_456_7, "count": 1},
                        {"at": 1e16, "count": 0},
                    ],
                    "tags": [],
                    "meta": {},
                },
            },
            "z": 1,
            "a": 2,
        })
    }

    fn parse(text: &str) -> Value {
        serde_json::from_str(text).expect("test input is valid JSON")
    }

    #[test]
    fn board_file_matches_python_indent_one() {
        assert_eq!(to_file_text(&nested_board()), NESTED_FILE);
    }

    #[test]
    fn compact_text_matches_python_default_separators() {
        assert_eq!(to_compact_text(&nested_board()), NESTED_COMPACT);
    }

    #[test]
    fn python_output_survives_a_parse_and_write() {
        assert_eq!(to_file_text(&parse(NESTED_FILE)), NESTED_FILE);
        assert_eq!(to_compact_text(&parse(NESTED_COMPACT)), NESTED_COMPACT);
    }

    #[test]
    fn keys_keep_insertion_order() {
        let expected = r#"{
 "b": 1,
 "a": {
  "d": [],
  "c": {}
 },
 "": [
  []
 ]
}"#;
        assert_eq!(to_file_text(&parse(expected)), expected);
        assert_eq!(
            to_compact_text(&parse(expected)),
            r#"{"b": 1, "a": {"d": [], "c": {}}, "": [[]]}"#
        );
    }

    #[test]
    fn empty_containers_are_written_without_a_line_break() {
        assert_eq!(to_file_text(&json!([])), "[]");
        assert_eq!(to_file_text(&json!({})), "{}");
        assert_eq!(to_file_text(&json!([[], {}])), "[\n [],\n {}\n]");
        assert_eq!(to_compact_text(&json!([[], {}])), "[[], {}]");
    }

    #[test]
    fn scalars_need_no_container() {
        assert_eq!(to_file_text(&json!(null)), "null");
        assert_eq!(to_compact_text(&json!(false)), "false");
        assert_eq!(to_compact_text(&json!("x")), r#""x""#);
    }

    #[test]
    fn strings_are_escaped_like_ensure_ascii() {
        let text =
            Value::from("Zażółć 😀 \u{0}\u{1}\u{7}\u{8}\t\n\u{b}\u{c}\r\u{1f} \u{7f} / \" \\ é");
        let expected = r#""Za\u017c\u00f3\u0142\u0107 \ud83d\ude00 \u0000\u0001\u0007\b\t\n\u000b\f\r\u001f \u007f / \" \\ \u00e9""#;
        assert_eq!(to_compact_text(&text), expected);
        assert_eq!(to_file_text(&text), expected);
    }

    #[test]
    fn object_keys_are_escaped_too() {
        assert_eq!(
            to_compact_text(&json!({"ż": 1, "😀": [1]})),
            r#"{"\u017c": 1, "\ud83d\ude00": [1]}"#
        );
    }

    #[test]
    fn floats_and_integers_are_written_like_python_repr() {
        let expected = "[1.0, 0.1, 1e+16, 1.5e-05, 123456789.123, 1765782345.1234567, 0.001, \
            1e-07, 1000000000000000.0, 123456789012345.6, -0.0, 0.0, 1.7976931348623157e+308, \
            5e-324, 100.0, 0.0001, 1e-05, -1.5e-10, 1e+22, 18446744073709551615, \
            -9223372036854775808]";
        let value = json!([
            1.0,
            0.1,
            1e16,
            1.5e-5,
            123_456_789.123,
            1_765_782_345.123_456_7,
            0.001,
            1e-7,
            1e15,
            123_456_789_012_345.6,
            -0.0,
            0.0,
            f64::MAX,
            5e-324,
            100.0,
            0.0001,
            0.00001,
            -1.5e-10,
            1e22,
            u64::MAX,
            i64::MIN,
        ]);
        assert_eq!(to_compact_text(&value), expected);
    }

    #[test]
    fn single_precision_floats_are_widened_like_python_doubles() {
        let mut buffer = Vec::new();
        PythonFormatter::compact()
            .write_f32(&mut buffer, 0.5)
            .expect("writing to memory succeeds");
        assert_eq!(buffer, b"0.5");
    }

    #[test]
    fn truthiness_follows_python() {
        for falsy in [
            json!(null),
            json!(false),
            json!(0),
            json!(0.0),
            json!(-0.0),
            json!(""),
            json!([]),
            json!({}),
        ] {
            assert!(!is_truthy(&falsy), "{falsy} should be falsy");
        }
        for truthy in [
            json!(true),
            json!(1),
            json!(-1),
            json!(0.5),
            json!(u64::MAX),
            json!(" "),
            json!("0"),
            json!("false"),
            json!([null]),
            json!({"": null}),
        ] {
            assert!(is_truthy(&truthy), "{truthy} should be truthy");
        }
    }

    #[test]
    fn repr_matches_python() {
        let cases = [
            (json!(null), "None"),
            (json!(true), "True"),
            (json!(false), "False"),
            (json!(-3), "-3"),
            (json!(1.0), "1.0"),
            (json!(1.5), "1.5"),
            (json!(1e20), "1e+20"),
            (json!("abc"), "'abc'"),
            (json!("it's"), r#""it's""#),
            (json!(r#"a"b"#), r#"'a"b'"#),
            (json!(r#"it's "x""#), r#"'it\'s "x"'"#),
            (json!("a\\b\n\t\r"), r"'a\\b\n\t\r'"),
            (json!("\u{0}\u{7f}\u{a0}\u{2028}"), r"'\x00\x7f\xa0\u2028'"),
            (json!("żółć 🚀"), "'żółć 🚀'"),
            (json!([1, "a", null, [true]]), "[1, 'a', None, [True]]"),
            (
                json!({"a": [1, 2], "b": {}, "c'": 0.5}),
                r#"{'a': [1, 2], 'b': {}, "c'": 0.5}"#,
            ),
            (json!([]), "[]"),
            (json!({}), "{}"),
        ];
        for (value, expected) in cases {
            assert_eq!(python_repr(&value), expected, "repr of {value}");
        }
    }
}
