//! The directories sessions were recently started in, which the page offers again.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::json::to_file_text;
use crate::state_directory::RECENT_DIRECTORIES;
use crate::store::write_durably;

const LIMIT: usize = 10;

/// The recent directories, kept in a file of the state directory, most recent first.
pub struct RecentDirectories;

impl RecentDirectories {
    /// The directories, most recent first. A file that is missing, cannot be read or does not
    /// hold `{"directories": [...]}` of strings counts as empty.
    #[must_use]
    pub fn read(state_dir: &Path) -> Vec<String> {
        let Ok(text) = std::fs::read_to_string(file(state_dir)) else {
            return Vec::new();
        };
        let Ok(Value::Object(document)) = serde_json::from_str(&text) else {
            return Vec::new();
        };
        let Some(Value::Array(directories)) = document.get("directories") else {
            return Vec::new();
        };
        directories
            .iter()
            .filter_map(|directory| directory.as_str().map(str::to_owned))
            .collect()
    }

    /// Puts `directory` first, once, and keeps the ten most recent. The file is replaced as a
    /// whole, so it is never found half written.
    ///
    /// # Errors
    ///
    /// Returns the error of writing the file.
    pub fn remember(state_dir: &Path, directory: &str) -> io::Result<()> {
        let mut directories = Self::read(state_dir);
        directories.retain(|known| known != directory);
        directories.insert(0, directory.to_owned());
        directories.truncate(LIMIT);
        write_durably(
            &file(state_dir),
            &to_file_text(&json!({ "directories": directories })),
        )
    }
}

fn file(state_dir: &Path) -> PathBuf {
    state_dir.join(RECENT_DIRECTORIES)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn state() -> tempfile::TempDir {
        tempfile::tempdir().expect("temporary directory")
    }

    #[test]
    fn a_state_directory_without_the_file_has_none() {
        assert_eq!(
            RecentDirectories::read(state().path()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_most_recent_directory_comes_first() {
        let state = state();

        RecentDirectories::remember(state.path(), "/a").expect("remembered");
        RecentDirectories::remember(state.path(), "/b").expect("remembered");

        assert_eq!(RecentDirectories::read(state.path()), ["/b", "/a"]);
    }

    #[test]
    fn a_directory_remembered_again_moves_to_the_front_and_is_kept_once() {
        let state = state();
        for directory in ["/a", "/b", "/c", "/a"] {
            RecentDirectories::remember(state.path(), directory).expect("remembered");
        }

        assert_eq!(RecentDirectories::read(state.path()), ["/a", "/c", "/b"]);
    }

    #[test]
    fn only_the_ten_most_recent_are_kept() {
        let state = state();
        for number in 0..12 {
            RecentDirectories::remember(state.path(), &format!("/d{number}")).expect("remembered");
        }

        let kept = RecentDirectories::read(state.path());

        assert_eq!(kept.len(), 10);
        assert_eq!(kept.first().map(String::as_str), Some("/d11"));
        assert_eq!(kept.last().map(String::as_str), Some("/d2"));
    }

    #[test]
    fn the_file_is_an_object_with_the_directories() {
        let state = state();
        RecentDirectories::remember(state.path(), "/a").expect("remembered");

        let text = fs::read_to_string(state.path().join(RECENT_DIRECTORIES)).expect("the file");

        assert_eq!(
            serde_json::from_str::<Value>(&text).expect("JSON"),
            json!({"directories": ["/a"]})
        );
    }

    #[test]
    fn a_malformed_file_counts_as_empty_and_is_replaced() {
        let state = state();
        for malformed in ["not json", "[\"/a\"]", "{\"directories\": \"/a\"}", ""] {
            fs::write(state.path().join(RECENT_DIRECTORIES), malformed).expect("a file");
            assert_eq!(
                RecentDirectories::read(state.path()),
                Vec::<String>::new(),
                "{malformed:?}"
            );
        }

        RecentDirectories::remember(state.path(), "/b").expect("remembered");

        assert_eq!(RecentDirectories::read(state.path()), ["/b"]);
    }

    #[test]
    fn entries_that_are_no_strings_are_left_out() {
        let state = state();
        fs::write(
            state.path().join(RECENT_DIRECTORIES),
            r#"{"directories": ["/a", 3, null, "/b"]}"#,
        )
        .expect("a file");

        assert_eq!(RecentDirectories::read(state.path()), ["/a", "/b"]);
    }

    #[test]
    fn a_state_directory_that_cannot_be_written_is_an_error() {
        let state = state();

        let result = RecentDirectories::remember(&state.path().join("missing"), "/a");

        assert!(result.is_err());
    }
}
