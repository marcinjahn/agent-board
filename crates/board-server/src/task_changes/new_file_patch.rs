//! The patch of a file that version control has not seen, in the form that `git` gives to an added
//! one.

use std::fmt::Write as _;

/// How many lines `content` has, one without an end included.
pub fn count_lines(content: &[u8]) -> u64 {
    content.split_inclusive(|byte| *byte == b'\n').count() as u64
}

/// The patch that adds the file at `path` with `mode` and the text `content`.
pub fn patch(path: &[u8], mode: &str, content: &[u8]) -> String {
    let (old, new) = (quoted("a/", path), quoted("b/", path));
    let mut text = format!("diff --git {old} {new}\nnew file mode {mode}\n");
    if content.is_empty() {
        return text;
    }
    // Without it, a name with a space would not have a clear end.
    let end = if new.contains(' ') && !new.starts_with('"') {
        "\t"
    } else {
        ""
    };
    let count = match count_lines(content) {
        1 => String::new(),
        lines => format!(",{lines}"),
    };
    let _ = writeln!(text, "--- /dev/null\n+++ {new}{end}\n@@ -0,0 +1{count} @@");
    for line in String::from_utf8_lossy(content).split_inclusive('\n') {
        text.push('+');
        text.push_str(line);
    }
    if !content.ends_with(b"\n") {
        text.push_str("\n\\ No newline at end of file\n");
    }
    text
}

/// A name as `git` writes it: in quotes when it holds anything but plain characters.
fn quoted(prefix: &str, path: &[u8]) -> String {
    let mut name = prefix.to_owned();
    let mut is_plain = true;
    for byte in path {
        if matches!(byte, b' '..=b'~') && !matches!(byte, b'"' | b'\\') {
            name.push(char::from(*byte));
            continue;
        }
        is_plain = false;
        match byte {
            b'"' => name.push_str("\\\""),
            b'\\' => name.push_str("\\\\"),
            0x07 => name.push_str("\\a"),
            0x08 => name.push_str("\\b"),
            b'\t' => name.push_str("\\t"),
            b'\n' => name.push_str("\\n"),
            0x0b => name.push_str("\\v"),
            0x0c => name.push_str("\\f"),
            b'\r' => name.push_str("\\r"),
            _ => {
                let _ = write!(name, "\\{byte:03o}");
            }
        }
    }
    if is_plain {
        name
    } else {
        format!("\"{name}\"")
    }
}
