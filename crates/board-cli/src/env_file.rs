//! The board's environment file: where it is and what it sets.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The directory that holds per-user configuration. `xdg_config_home` is the value of
/// `XDG_CONFIG_HOME`; anything but an absolute path counts as unset, which leaves
/// `<home>/.config`, or `None` when the home directory is unknown too.
#[must_use]
pub fn config_home(xdg_config_home: Option<PathBuf>, home: Option<&Path>) -> Option<PathBuf> {
    xdg_config_home
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| home.join(".config")))
}

/// The environment file below `config_home`.
#[must_use]
pub fn path(config_home: &Path) -> PathBuf {
    config_home.join("session-board").join("session-board.env")
}

/// The value the file at `path` gives the variable `name`, or `None` when it does not set it or
/// there is no file.
///
/// Reads `KEY=value` lines as systemd's `EnvironmentFile=` does for simple values: blank lines
/// and lines beginning with `#` or `;` are skipped, whitespace around the line, the key and the
/// value is trimmed, one pair of single or double quotes around the value is removed, and the
/// last assignment wins. Line continuations, escapes and expansion are not understood.
///
/// # Errors
///
/// Fails when the file is there but cannot be read.
pub fn value(path: &Path, name: &str) -> io::Result<Option<String>> {
    let content = match fs::read(path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    // Lossy, so that stray bytes on other lines do not hide this variable.
    Ok(String::from_utf8_lossy(&content)
        .lines()
        .filter_map(assignment)
        .filter(|(key, _)| *key == name)
        .map(|(_, value)| unquoted(value).to_owned())
        .next_back())
}

fn assignment(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with(['#', ';']) {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    Some((key.trim_end(), value.trim_start()))
}

fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_home_only_an_absolute_config_home_is_known() {
        let absolute = Some(PathBuf::from("/xdg/config"));

        assert_eq!(config_home(absolute.clone(), None), absolute);
        assert_eq!(config_home(Some("relative".into()), None), None);
        assert_eq!(config_home(None, None), None);
    }

    fn value_in(content: &[u8]) -> Option<String> {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("file.env");
        fs::write(&path, content).unwrap();
        value(&path, "NAME").unwrap()
    }

    #[test]
    fn the_value_of_an_assignment_is_read() {
        for (content, expected) in [
            ("NAME=value", "value"),
            ("  NAME=value  \r\n", "value"),
            ("NAME = value\n", "value"),
            ("NAME=\"value\"\n", "value"),
            ("NAME='value'\n", "value"),
            ("NAME=' value '\n", " value "),
            ("NAME=\"'value'\"\n", "'value'"),
            ("NAME=\"value'\n", "\"value'"),
            ("NAME=\"\n", "\""),
            ("NAME=a=b # c\n", "a=b # c"),
            ("NAME=\n", ""),
            ("NAME=first\nOTHER=x\nNAME=last\n", "last"),
            ("NAME=first\nNAME=\n", ""),
        ] {
            assert_eq!(
                value_in(content.as_bytes()).as_deref(),
                Some(expected),
                "{content:?}"
            );
        }
    }

    #[test]
    fn a_variable_no_line_assigns_is_not_set() {
        for content in [
            "",
            "\n\n",
            "#NAME=value\n",
            "  ; NAME=value\n",
            "NAME\n",
            "OTHER_NAME=value\n",
            "export NAME=value\n",
        ] {
            assert_eq!(value_in(content.as_bytes()), None, "{content:?}");
        }
    }

    #[test]
    fn bytes_that_are_not_text_elsewhere_do_not_hide_a_variable() {
        assert_eq!(
            value_in(b"# \xff\nOTHER=\xff\nNAME=value\n").as_deref(),
            Some("value")
        );
    }

    #[test]
    fn a_missing_file_sets_nothing() {
        let scratch = tempfile::tempdir().unwrap();

        assert_eq!(
            value(&scratch.path().join("file.env"), "NAME").unwrap(),
            None
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error() {
        let scratch = tempfile::tempdir().unwrap();

        // A directory cannot be read as a file, whoever runs the test.
        assert!(value(scratch.path(), "NAME").is_err());
    }
}
