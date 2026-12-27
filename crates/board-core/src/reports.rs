//! The rule for a report: an item that gives the user something to read.

use serde_json::Value;

use crate::board::{Fields, Item};
use crate::commands::{is_blank, refused_in_line, refused_in_text};

/// The longest body of a report, in Unicode scalar values.
pub const MAX_BODY_CHARS: usize = 8000;

const SHAPE: &str =
    r#"a report must have a title of one line, a Markdown body, and as tone only "warning""#;

/// The part of the rule that a report breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReportError {
    #[error("{}: the title is a string", SHAPE)]
    TitleNotAString,
    #[error("{}: the title is not only white space", SHAPE)]
    BlankTitle,
    #[error("{}: the title is one line", SHAPE)]
    TitleOfSeveralLines,
    #[error("{}: the title cannot contain the character U+{:04X}", SHAPE, u32::from(*.0))]
    RefusedInTitle(char),
    #[error("{}: the body is a string", SHAPE)]
    BodyNotAString,
    #[error("{}: the body is not only white space", SHAPE)]
    BlankBody,
    #[error("{}: the body is at most {} characters", SHAPE, MAX_BODY_CHARS)]
    BodyTooLong,
    #[error("{}: the body cannot contain the character U+{:04X}", SHAPE, u32::from(*.0))]
    RefusedInBody(char),
    #[error(r#"{}: the tone, when given, is "warning" or null"#, SHAPE)]
    UnknownTone,
}

/// Checks an item as a write leaves it. An item of any other kind is within the rule.
///
/// # Errors
///
/// The first part of the rule that the report breaks.
pub fn check(item: &Fields) -> Result<(), ReportError> {
    if Item::new(item).kind() != Some("report") {
        return Ok(());
    }
    let text = |field: &str| item.get(field).and_then(Value::as_str);
    check_title(text("title").ok_or(ReportError::TitleNotAString)?)?;
    check_body(text("body").ok_or(ReportError::BodyNotAString)?)?;
    match item.get("tone") {
        None | Some(Value::Null) => Ok(()),
        Some(tone) if tone == "warning" => Ok(()),
        Some(_) => Err(ReportError::UnknownTone),
    }
}

fn check_title(title: &str) -> Result<(), ReportError> {
    if is_blank(title) {
        return Err(ReportError::BlankTitle);
    }
    if title.contains('\n') {
        return Err(ReportError::TitleOfSeveralLines);
    }
    refused_in_line(title).map_or(Ok(()), |character| {
        Err(ReportError::RefusedInTitle(character))
    })
}

fn check_body(body: &str) -> Result<(), ReportError> {
    if is_blank(body) {
        return Err(ReportError::BlankBody);
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(ReportError::BodyTooLong);
    }
    refused_in_text(body).map_or(Ok(()), |character| {
        Err(ReportError::RefusedInBody(character))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A report within the rule, with `field` set to `value`.
    fn report_with(field: &str, value: Value) -> Fields {
        let Value::Object(mut report) =
            json!({"kind": "report", "title": "Tests are green", "body": "All of them."})
        else {
            panic!("a report is an object");
        };
        report.insert(field.to_owned(), value);
        report
    }

    #[test]
    fn reports_within_the_rule_are_accepted() {
        for (field, value) in [
            ("title", json!("zażółć 日本 🦀")),
            ("body", json!("## Done\n\n- one\n\t- two\n")),
            ("body", json!("\u{10000}".repeat(8000))),
            ("tone", json!("warning")),
            ("tone", Value::Null),
            ("status", json!("done")),
        ] {
            assert_eq!(check(&report_with(field, value)), Ok(()), "{field}");
        }
    }

    #[test]
    fn what_breaks_the_rule_is_refused_with_the_part_it_breaks() {
        use ReportError as E;
        for (field, value, error) in [
            ("title", Value::Null, E::TitleNotAString),
            ("title", json!(7), E::TitleNotAString),
            ("title", json!(" \t"), E::BlankTitle),
            ("title", json!("one\ntwo"), E::TitleOfSeveralLines),
            ("title", json!("a\u{202e}b"), E::RefusedInTitle('\u{202e}')),
            ("title", json!("a\rb"), E::RefusedInTitle('\r')),
            ("body", Value::Null, E::BodyNotAString),
            ("body", json!(["text"]), E::BodyNotAString),
            ("body", json!("\n \n"), E::BlankBody),
            ("body", json!("\u{10000}".repeat(8001)), E::BodyTooLong),
            ("body", json!("a\u{1b}[31mb"), E::RefusedInBody('\u{1b}')),
            ("body", json!("a\u{200b}b"), E::RefusedInBody('\u{200b}')),
            ("tone", json!("Warning"), E::UnknownTone),
            ("tone", json!(""), E::UnknownTone),
            ("tone", json!(true), E::UnknownTone),
        ] {
            assert_eq!(check(&report_with(field, value)), Err(error), "{field}");
        }
    }

    #[test]
    fn a_report_needs_its_title_and_its_body() {
        for (field, error) in [
            ("title", ReportError::TitleNotAString),
            ("body", ReportError::BodyNotAString),
        ] {
            let mut report = report_with("tone", Value::Null);
            report.remove(field);
            assert_eq!(check(&report), Err(error));
        }
    }

    #[test]
    fn an_item_of_another_kind_may_have_any_body_and_tone() {
        for kind in [json!("decision"), json!("action"), Value::Null] {
            let mut item = report_with("body", json!(7));
            item.insert("tone".to_owned(), json!("loud"));
            item.insert("kind".to_owned(), kind);
            item.remove("title");
            assert_eq!(check(&item), Ok(()));
        }
    }

    #[test]
    fn a_refusal_is_one_sentence() {
        assert_eq!(
            ReportError::BodyTooLong.to_string(),
            r#"a report must have a title of one line, a Markdown body, and as tone only "warning": the body is at most 8000 characters"#
        );
    }
}
