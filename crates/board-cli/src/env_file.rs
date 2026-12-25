//! The board's environment file: where it is and what it sets.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use board_core::forwarding;

/// The directory that holds per-user configuration. `xdg_config_home` is the value of
/// `XDG_CONFIG_HOME`; anything but an absolute path counts as unset, which leaves
/// `<home>/.config`, or `None` when the home directory is unknown too.
#[must_use]
pub fn config_home(xdg_config_home: Option<PathBuf>, home: Option<&Path>) -> Option<PathBuf> {
    xdg_config_home
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| home.join(".config")))
}

/// The environment file below `config_home`, of the install below `home`.
#[must_use]
pub fn path(config_home: &Path, home: Option<&Path>) -> PathBuf {
    path_of(config_home, forwarding::install_name(home))
}

/// The environment file below `config_home`, of an install that goes by `install_name`.
pub(crate) fn path_of(config_home: &Path, install_name: &str) -> PathBuf {
    config_home
        .join(install_name)
        .join(format!("{install_name}.env"))
}

/// `content` with every variable that is assigned under its old name assigned under its new one,
/// and every other byte as it was. An old name stays where the content assigns the new one too,
/// which wins as it did before.
#[must_use]
pub(crate) fn with_new_names(content: &[u8]) -> Vec<u8> {
    let assigned: BTreeSet<&[u8]> = lines_of(content).filter_map(key).collect();
    let mut renamed = Vec::with_capacity(content.len());
    for line in lines_of(content) {
        let new_name = key(line).and_then(|key| {
            let new = forwarding::new_variable(str::from_utf8(key).ok()?)?;
            (!assigned.contains(new.as_bytes())).then_some((key, new))
        });
        if let Some((key, new)) = new_name {
            let start = line.len() - line.trim_ascii_start().len();
            renamed.extend_from_slice(&line[..start]);
            renamed.extend_from_slice(new.as_bytes());
            renamed.extend_from_slice(&line[start + key.len()..]);
        } else {
            renamed.extend_from_slice(line);
        }
    }
    renamed
}

/// The lines of `content`, each with its line break.
fn lines_of(content: &[u8]) -> impl Iterator<Item = &[u8]> {
    content.split_inclusive(|byte| *byte == b'\n')
}

/// The name that `line` assigns, read as [`EnvFile::value`] reads it.
fn key(line: &[u8]) -> Option<&[u8]> {
    let line = line.trim_ascii_start();
    if line.starts_with(b"#") || line.starts_with(b";") {
        return None;
    }
    let end = line.iter().position(|byte| *byte == b'=')?;
    Some(line[..end].trim_ascii_end())
}

/// What an environment file says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvFile(String);

impl EnvFile {
    /// Reads the file at `path`. A missing file sets nothing.
    ///
    /// # Errors
    ///
    /// Fails when the file is there but cannot be read.
    pub fn read(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            // Lossy, so that stray bytes on one line do not hide the variables of the others.
            Ok(content) => Ok(Self(String::from_utf8_lossy(&content).into_owned())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// The value the file gives the variable `name`, or `None` when it does not set it.
    ///
    /// Understands `KEY=value` lines as systemd's `EnvironmentFile=` does for simple values: blank
    /// lines and lines beginning with `#` or `;` are skipped, whitespace around the line, the key
    /// and the value is trimmed, one pair of single or double quotes around the value is removed,
    /// and the last assignment wins. Line continuations, escapes and expansion are not understood.
    #[must_use]
    pub fn value(&self, name: &str) -> Option<String> {
        self.0
            .lines()
            .filter_map(assignment)
            .filter(|(key, _)| *key == name)
            .map(|(_, value)| unquoted(value).to_owned())
            .next_back()
    }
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

    #[test]
    fn the_file_is_named_after_the_install() {
        let config_home = Path::new("/xdg/config");
        let home = tempfile::tempdir().unwrap();

        let fresh = path(config_home, Some(home.path()));
        fs::create_dir_all(home.path().join(".claude/session-board")).unwrap();
        let old = path(config_home, Some(home.path()));

        assert_eq!(fresh, Path::new("/xdg/config/agent-board/agent-board.env"));
        assert_eq!(
            old,
            Path::new("/xdg/config/session-board/session-board.env")
        );
    }

    #[test]
    fn assignments_get_their_new_names_and_every_other_byte_stays() {
        for (content, expected) in [
            (&b"SESSION_BOARD_PORT=1"[..], &b"AGENT_BOARD_PORT=1"[..]),
            (
                b"  SESSION_BOARD_PORT = \"SESSION_BOARD_X=1\" \r\n\n",
                b"  AGENT_BOARD_PORT = \"SESSION_BOARD_X=1\" \r\n\n",
            ),
            (
                b"#SESSION_BOARD_PORT=1\n ; SESSION_BOARD_PORT=1\n# \xff SESSION_BOARD_\n",
                b"#SESSION_BOARD_PORT=1\n ; SESSION_BOARD_PORT=1\n# \xff SESSION_BOARD_\n",
            ),
            (
                b"OTHER=\xff\nMY_SESSION_BOARD_PORT=1\nSESSION_BOARD_PORT\n",
                b"OTHER=\xff\nMY_SESSION_BOARD_PORT=1\nSESSION_BOARD_PORT\n",
            ),
            (
                b"AGENT_BOARD_PORT=2\nSESSION_BOARD_PORT=1\n",
                b"AGENT_BOARD_PORT=2\nSESSION_BOARD_PORT=1\n",
            ),
        ] {
            assert_eq!(
                with_new_names(content),
                expected,
                "{:?}",
                String::from_utf8_lossy(content)
            );
        }
    }

    fn value_in(content: &[u8]) -> Option<String> {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("file.env");
        fs::write(&path, content).unwrap();
        EnvFile::read(&path).unwrap().value("NAME")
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
            EnvFile::read(&scratch.path().join("file.env")).unwrap(),
            EnvFile::default()
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error() {
        let scratch = tempfile::tempdir().unwrap();

        // A directory cannot be read as a file, whoever runs the test.
        assert!(EnvFile::read(scratch.path()).is_err());
    }
}
