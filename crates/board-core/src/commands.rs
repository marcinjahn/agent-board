//! The rule for the command blocks of an item: texts to paste, each with an optional label.

use serde_json::Value;

/// The most command blocks an item can have.
pub const MAX_BLOCKS: usize = 8;
/// The longest text of a command block, in Unicode scalar values.
pub const MAX_TEXT_CHARS: usize = 2000;
/// The longest label of a command block, in Unicode scalar values.
pub const MAX_LABEL_CHARS: usize = 120;

const SHAPE: &str =
    r#"commands must be a list of {"text": "...", "label": "..."} objects, label optional"#;

/// The part of the rule that a value of `commands` breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommandsError {
    #[error("{}: the value is a list or null", SHAPE)]
    NotAList,
    #[error("{}: there are at most {} blocks", SHAPE, MAX_BLOCKS)]
    TooManyBlocks,
    #[error("{}: every block is an object", SHAPE)]
    BlockNotAnObject,
    #[error("{}: every block has a text, which is a string", SHAPE)]
    TextNotAString,
    #[error("{}: a text is not only white space", SHAPE)]
    BlankText,
    #[error("{}: a text is at most {} characters", SHAPE, MAX_TEXT_CHARS)]
    TextTooLong,
    #[error("{}: a text cannot contain the character U+{:04X}", SHAPE, u32::from(*.0))]
    RefusedInText(char),
    #[error("{}: a label, when given, is a string", SHAPE)]
    LabelNotAString,
    #[error("{}: a label is not only white space", SHAPE)]
    BlankLabel,
    #[error("{}: a label is at most {} characters", SHAPE, MAX_LABEL_CHARS)]
    LabelTooLong,
    #[error("{}: a label is one line", SHAPE)]
    LabelOfSeveralLines,
    #[error("{}: a label cannot contain the character U+{:04X}", SHAPE, u32::from(*.0))]
    RefusedInLabel(char),
}

/// Checks the value of an item's `commands`. `null` and `[]` mean no blocks. Keys of a block
/// other than `text` and `label` are not looked at.
///
/// # Errors
///
/// The part of the rule that the first broken block, or the value as a whole, breaks.
pub fn check(commands: &Value) -> Result<(), CommandsError> {
    if commands.is_null() {
        return Ok(());
    }
    let blocks = commands.as_array().ok_or(CommandsError::NotAList)?;
    if blocks.len() > MAX_BLOCKS {
        return Err(CommandsError::TooManyBlocks);
    }
    blocks.iter().try_for_each(check_block)
}

fn check_block(block: &Value) -> Result<(), CommandsError> {
    let block = block.as_object().ok_or(CommandsError::BlockNotAnObject)?;
    let text = block
        .get("text")
        .and_then(Value::as_str)
        .ok_or(CommandsError::TextNotAString)?;
    check_text(text)?;
    match block.get("label") {
        None => Ok(()),
        Some(label) => check_label(label.as_str().ok_or(CommandsError::LabelNotAString)?),
    }
}

fn check_text(text: &str) -> Result<(), CommandsError> {
    if is_blank(text) {
        return Err(CommandsError::BlankText);
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(CommandsError::TextTooLong);
    }
    refused_in_text(text).map_or(Ok(()), |character| {
        Err(CommandsError::RefusedInText(character))
    })
}

fn check_label(label: &str) -> Result<(), CommandsError> {
    if is_blank(label) {
        return Err(CommandsError::BlankLabel);
    }
    if label.chars().count() > MAX_LABEL_CHARS {
        return Err(CommandsError::LabelTooLong);
    }
    if label.contains('\n') {
        return Err(CommandsError::LabelOfSeveralLines);
    }
    refused_in_line(label).map_or(Ok(()), |character| {
        Err(CommandsError::RefusedInLabel(character))
    })
}

pub(crate) fn is_blank(value: &str) -> bool {
    value.chars().all(char::is_whitespace)
}

/// The first character that a text of several lines cannot contain.
pub(crate) fn refused_in_text(text: &str) -> Option<char> {
    text.chars()
        .find(|&character| !matches!(character, '\n' | '\t') && is_refused(character))
}

/// The first character that a text of one line cannot contain, a line break included.
pub(crate) fn refused_in_line(line: &str) -> Option<char> {
    line.chars()
        .find(|&character| character != '\t' && is_refused(character))
}

/// Whether a character could make what is pasted differ from what the reader sees: control
/// characters, invisible ones, those that reorder text, other line breaks and the no-break space.
fn is_refused(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{a0}'
                | '\u{ad}'
                | '\u{61c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(value: impl Into<String>) -> Value {
        json!([{"text": value.into()}])
    }

    fn label(value: impl Into<String>) -> Value {
        json!([{"text": "ls", "label": value.into()}])
    }

    fn blocks(count: usize) -> Value {
        Value::Array(vec![json!({"text": "ls"}); count])
    }

    #[test]
    fn lists_within_the_rule_are_accepted() {
        for valid in [
            Value::Null,
            json!([]),
            blocks(1),
            blocks(MAX_BLOCKS),
            text("cd ~/x\n\tjj git fetch\n"),
            text("  echo 'zażółć 日本 🦀'  "),
            json!([{"text": "ls", "label": "On the host", "other": null}]),
            label("Tab\tin a label"),
            text("\u{10000}".repeat(2000)),
            label("\u{10000}".repeat(120)),
        ] {
            assert_eq!(check(&valid), Ok(()), "{valid}");
        }
    }

    #[test]
    fn what_breaks_the_rule_is_refused_with_the_part_it_breaks() {
        use CommandsError as E;
        for (invalid, error) in [
            (json!("ls"), E::NotAList),
            (json!({"text": "ls"}), E::NotAList),
            (json!(1), E::NotAList),
            (json!(false), E::NotAList),
            (blocks(9), E::TooManyBlocks),
            (json!(["ls"]), E::BlockNotAnObject),
            (json!([null]), E::BlockNotAnObject),
            (json!([[]]), E::BlockNotAnObject),
            (json!([{}]), E::TextNotAString),
            (json!([{"label": "L"}]), E::TextNotAString),
            (json!([{"text": null}]), E::TextNotAString),
            (json!([{"text": 1}]), E::TextNotAString),
            (json!([{"text": ["ls"]}]), E::TextNotAString),
            (text(""), E::BlankText),
            (text(" \n\t\u{3000}"), E::BlankText),
            (text("\u{10000}".repeat(2001)), E::TextTooLong),
            (json!([{"text": "ls", "label": null}]), E::LabelNotAString),
            (json!([{"text": "ls", "label": 1}]), E::LabelNotAString),
            (label(""), E::BlankLabel),
            (label("  "), E::BlankLabel),
            (label("\u{10000}".repeat(121)), E::LabelTooLong),
            (label("two\nlines"), E::LabelOfSeveralLines),
            (label("trailing\n"), E::LabelOfSeveralLines),
            (json!([{"text": "ls"}, {"text": ""}, 7]), E::BlankText),
        ] {
            assert_eq!(check(&invalid), Err(error), "{invalid}");
        }
    }

    #[test]
    fn characters_that_hide_or_alter_what_is_pasted_are_refused() {
        for refused in [
            '\0',
            '\u{8}',
            '\u{b}',
            '\r',
            '\u{1b}',
            '\u{1f}',
            '\u{7f}',
            '\u{80}',
            '\u{9f}',
            '\u{a0}',
            '\u{ad}',
            '\u{61c}',
            '\u{200b}',
            '\u{200f}',
            '\u{2028}',
            '\u{2029}',
            '\u{202a}',
            '\u{202e}',
            '\u{2060}',
            '\u{2064}',
            '\u{2066}',
            '\u{2069}',
            '\u{feff}',
            '\u{e0000}',
            '\u{e007f}',
        ] {
            let value = format!("a{refused}b");
            assert_eq!(
                check(&text(value.clone())),
                Err(CommandsError::RefusedInText(refused)),
                "{refused:?}"
            );
            assert_eq!(
                check(&label(value)),
                Err(CommandsError::RefusedInLabel(refused)),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn the_neighbours_of_the_refused_characters_are_accepted() {
        for accepted in [
            ' ',
            '~',
            '\u{a1}',
            '\u{ac}',
            '\u{ae}',
            '\u{61b}',
            '\u{61d}',
            '\u{200a}',
            '\u{2010}',
            '\u{2027}',
            '\u{202f}',
            '\u{205f}',
            '\u{2065}',
            '\u{206a}',
            '\u{fefe}',
            '\u{ff00}',
            '\u{dffff}',
            '\u{e0080}',
        ] {
            let value = format!("a{accepted}b");
            assert_eq!(check(&text(value.clone())), Ok(()), "{accepted:?}");
            assert_eq!(check(&label(value)), Ok(()), "{accepted:?}");
        }
    }

    #[test]
    fn a_refusal_is_one_sentence_of_the_shape_and_the_broken_part() {
        for (error, sentence) in [
            (
                CommandsError::TextTooLong,
                r#"commands must be a list of {"text": "...", "label": "..."} objects, label optional: a text is at most 2000 characters"#,
            ),
            (
                CommandsError::RefusedInText('\u{a0}'),
                r#"commands must be a list of {"text": "...", "label": "..."} objects, label optional: a text cannot contain the character U+00A0"#,
            ),
            (
                CommandsError::RefusedInLabel('\u{e0001}'),
                r#"commands must be a list of {"text": "...", "label": "..."} objects, label optional: a label cannot contain the character U+E0001"#,
            ),
        ] {
            assert_eq!(error.to_string(), sentence);
        }
    }
}
