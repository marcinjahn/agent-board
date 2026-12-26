//! Forwarding from the names the board had while it was called session-board: which old variable
//! stands in for a new one, and which name the directories, files and the unit of an install have.
//!
//! It keeps an install working that was not carried over to the new names yet, and whatever still
//! sets an old variable. Everything that knows an old name is here, so that the forwarding ends by
//! deleting this module: a variable is then read under its own name alone, and an install is always
//! called [`BOARD_NAME`].

use std::path::{Path, PathBuf};

use crate::config::{BOARD_NAME, SESSION_KEY_VARIABLE};

/// What [`BOARD_NAME`] was before.
pub const OLD_BOARD_NAME: &str = "session-board";

/// The prefixes of the board's variables, each with the one it had before.
const PREFIXES: [(&str, &str); 2] = [
    ("AGENT_BOARD_", "SESSION_BOARD_"),
    ("CLAUDE_AGENT_BOARD_", "CLAUDE_SESSION_BOARD_"),
];

/// The board's variables that never had an old name. A secret is handed on under one name only.
const WITHOUT_OLD_NAME: [&str; 1] = [SESSION_KEY_VARIABLE];

/// The old name of the board's variable `variable`; `None` for a variable that has none.
#[must_use]
pub fn old_variable(variable: &str) -> Option<String> {
    if WITHOUT_OLD_NAME.contains(&variable) {
        return None;
    }
    PREFIXES.iter().find_map(|(prefix, old_prefix)| {
        let rest = variable.strip_prefix(prefix)?;
        Some(format!("{old_prefix}{rest}"))
    })
}

/// The name that the board's variable `old`, an old name, has now; `None` for any other variable.
#[must_use]
pub fn new_variable(old: &str) -> Option<String> {
    PREFIXES
        .iter()
        .find_map(|(prefix, old_prefix)| {
            let rest = old.strip_prefix(old_prefix)?;
            Some(format!("{prefix}{rest}"))
        })
        .filter(|variable| !WITHOUT_OLD_NAME.contains(&variable.as_str()))
}

/// The file that says that the install below `home` was carried over to the new names.
#[must_use]
pub fn carried_over_marker(home: &Path) -> PathBuf {
    home.join(".claude").join(BOARD_NAME).join("carried-over")
}

/// Whether the install below `home` still has the old names: its old state directory is a real
/// directory, not a link to the new one, and nothing says that it was carried over.
#[must_use]
pub fn is_old_shaped(home: &Path) -> bool {
    let old_state = home.join(".claude").join(OLD_BOARD_NAME);
    old_state
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir())
        && !carried_over_marker(home).exists()
}

/// The name that the default directories, files and unit of the install below `home` go by. An
/// unknown home has no old install.
#[must_use]
pub fn install_name(home: Option<&Path>) -> &'static str {
    if home.is_some_and(is_old_shaped) {
        OLD_BOARD_NAME
    } else {
        BOARD_NAME
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    fn home_with(directories: &[&str]) -> TempDir {
        let home = tempfile::tempdir().unwrap();
        for directory in directories {
            fs::create_dir_all(home.path().join(directory)).unwrap();
        }
        home
    }

    #[test]
    fn a_variable_of_the_board_has_an_old_name() {
        for (variable, old) in [
            ("AGENT_BOARD_PORT", Some("SESSION_BOARD_PORT")),
            (
                "CLAUDE_AGENT_BOARD_PROGRAM_PID",
                Some("CLAUDE_SESSION_BOARD_PROGRAM_PID"),
            ),
            ("XDG_RUNTIME_DIR", None),
            ("MY_AGENT_BOARD_PORT", None),
        ] {
            assert_eq!(old_variable(variable).as_deref(), old, "{variable}");
            if let Some(old) = old {
                assert_eq!(new_variable(old).as_deref(), Some(variable), "{old}");
            }
            assert_eq!(new_variable(variable), None, "{variable}");
        }
    }

    #[test]
    fn the_session_key_has_no_old_name() {
        assert_eq!(old_variable(SESSION_KEY_VARIABLE), None);
        assert_eq!(new_variable("CLAUDE_SESSION_BOARD_SESSION_KEY"), None);
    }

    #[test]
    fn a_fresh_home_has_the_new_names() {
        let home = home_with(&[]);

        assert!(!is_old_shaped(home.path()));
        assert_eq!(install_name(Some(home.path())), "agent-board");
    }

    #[test]
    fn an_unknown_home_has_the_new_names() {
        assert_eq!(install_name(None), "agent-board");
    }

    #[test]
    fn an_old_directory_alone_keeps_the_old_names() {
        let home = home_with(&[".claude/session-board"]);

        assert!(is_old_shaped(home.path()));
        assert_eq!(install_name(Some(home.path())), "session-board");
    }

    #[test]
    fn a_new_directory_without_the_marker_does_not_end_the_old_names() {
        let home = home_with(&[".claude/session-board", ".claude/agent-board"]);

        assert!(is_old_shaped(home.path()));
    }

    #[test]
    fn a_link_at_the_old_path_is_no_old_install() {
        let home = home_with(&[".claude/agent-board"]);
        symlink("agent-board", home.path().join(".claude/session-board")).unwrap();

        assert!(!is_old_shaped(home.path()));
    }

    #[test]
    fn a_file_at_the_old_path_is_no_old_install() {
        let home = home_with(&[".claude"]);
        fs::write(home.path().join(".claude/session-board"), "").unwrap();

        assert!(!is_old_shaped(home.path()));
    }

    #[test]
    fn the_marker_ends_the_old_names_while_the_old_directory_is_still_there() {
        let home = home_with(&[".claude/session-board", ".claude/agent-board"]);
        fs::write(home.path().join(".claude/agent-board/carried-over"), "").unwrap();

        assert!(!is_old_shaped(home.path()));
    }
}
