//! Plain text that fits a terminal of 80 columns.

/// The columns every line fits, unless a single word is longer.
const WIDTH: usize = 80;
/// How far everything below a heading is indented.
pub(super) const INDENT: usize = 2;
const DETAIL_INDENT: usize = 4;

/// The columns `character` takes at most. Every character that can take two is from U+1100 on, so
/// text is never wider than this says.
fn columns_of(character: char) -> usize {
    if character < '\u{1100}' { 1 } else { 2 }
}

fn columns(text: &str) -> usize {
    text.chars().map(columns_of).sum()
}

/// `text`, cut to fit a line after `indent` columns.
pub(super) fn shortened(text: &str, indent: usize) -> String {
    const ELLIPSIS: &str = "...";
    let room = WIDTH - indent;
    if columns(text) <= room {
        return text.to_owned();
    }
    let mut left = room - ELLIPSIS.len();
    let kept: String = text
        .chars()
        .take_while(|&character| {
            let rest = left.checked_sub(columns_of(character));
            left = rest.unwrap_or_default();
            rest.is_some()
        })
        .collect();
    format!("{}{ELLIPSIS}", kept.trim_end())
}

/// `text` in lines indented by `indent` columns and broken between words.
pub(super) fn wrapped(text: &str, indent: usize) -> String {
    let mut lines = String::new();
    let mut column = 0;
    for word in text.split_whitespace() {
        let width = columns(word);
        if column > 0 && column + 1 + width > WIDTH {
            lines.push('\n');
            column = 0;
        }
        if column == 0 {
            lines.push_str(&" ".repeat(indent));
            column = indent;
        } else {
            lines.push(' ');
            column += 1;
        }
        lines.push_str(word);
        column += width;
    }
    if !lines.is_empty() {
        lines.push('\n');
    }
    lines
}

/// `name`, which is never cut or broken, with `detail` below it.
pub(super) fn item(name: &str, detail: &str) -> String {
    format!("{:INDENT$}{name}\n{}", "", wrapped(detail, DETAIL_INDENT))
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Align {
    Left,
    Right,
}

/// A line for each row, in columns as wide as their widest cell.
pub(super) fn aligned<const COLUMNS: usize>(
    rows: &[[String; COLUMNS]],
    alignment: [Align; COLUMNS],
) -> Vec<String> {
    let widths: [usize; COLUMNS] = std::array::from_fn(|column| {
        rows.iter()
            .map(|row| row[column].chars().count())
            .max()
            .unwrap_or_default()
    });
    rows.iter()
        .map(|row| {
            let cells: Vec<String> = row
                .iter()
                .zip(widths)
                .zip(alignment)
                .map(|((cell, width), align)| match align {
                    Align::Left => format!("{cell:<width$}"),
                    Align::Right => format!("{cell:>width$}"),
                })
                .collect();
            cells.join("  ").trim_end().to_owned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_only_when_it_does_not_fit() {
        let fits = "x".repeat(78);
        assert_eq!(shortened(&fits, 2), fits);
        assert_eq!(
            shortened(&"x".repeat(79), 2),
            format!("{}...", "x".repeat(75))
        );
    }

    #[test]
    fn characters_that_take_two_columns_count_twice() {
        let fits = "\u{6f22}".repeat(39);
        assert_eq!(shortened(&fits, 2), fits);
        assert_eq!(
            shortened(&"\u{6f22}".repeat(40), 2),
            format!("{}...", "\u{6f22}".repeat(37))
        );
    }

    #[test]
    fn a_line_is_broken_between_words_and_only_there() {
        let word = "x".repeat(38);
        let long = "y".repeat(100);
        assert_eq!(
            wrapped(&format!("{word} {word} {long} z"), 3),
            format!("   {word} {word}\n   {long}\n   z\n")
        );
        assert_eq!(
            wrapped(&format!("{word} {word}"), 4),
            format!("    {word}\n    {word}\n")
        );
    }
}
