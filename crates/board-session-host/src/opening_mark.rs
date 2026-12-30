//! The opening mark: a private, empty file next to the control sockets that stands for one opening
//! of a window for a running session, named by the word of that opening.
//!
//! Whoever opens the window leaves the mark before it asks for the terminal. The viewer in the
//! window takes it before it attaches, and whoever opens the window withdraws it when the opening
//! failed. Both are the removal of the one file, of which exactly one succeeds, so an opening that
//! was given up can never bring a viewer later.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::str::FromStr;

use crate::private_file::FILE_MODE;
use crate::socket_dir::SocketDirectory;

const WORD_LENGTH: usize = 32;

/// A name that starts with '.' is never a valid session name, so the mark is never taken for a
/// session's file.
const PREFIX: &str = ".";
const SUFFIX: &str = ".opening";

/// The word of one opening: 32 lowercase hex digits, safe to use in a file name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningWord(String);

impl From<u128> for OpeningWord {
    fn from(number: u128) -> Self {
        Self(format!("{number:0WORD_LENGTH$x}"))
    }
}

impl FromStr for OpeningWord {
    type Err = InvalidOpeningWord;

    fn from_str(word: &str) -> Result<Self, Self::Err> {
        let is_word = word.len() == WORD_LENGTH
            && word
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        is_word
            .then(|| Self(word.to_owned()))
            .ok_or(InvalidOpeningWord)
    }
}

impl fmt::Display for OpeningWord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the word of an opening is {WORD_LENGTH} lowercase hex digits")]
pub struct InvalidOpeningWord;

/// What a removal of an opening mark found.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// The mark was there, and nobody else can remove it any more.
    Removed,
    /// There was no mark: another removal came first, or none was left.
    NotThere,
}

/// Leaves the mark of the opening `word`.
///
/// # Errors
///
/// Returns the I/O error when the mark cannot be created or is there already.
pub fn leave(directory: &SocketDirectory, word: &OpeningWord) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .open(path(directory, word))
        .map(drop)
}

/// Removes the mark of the opening `word`, by which a viewer takes it and a failed opening
/// withdraws it.
///
/// # Errors
///
/// Returns the I/O error when it is not known whether this removed the mark.
pub fn remove(directory: &SocketDirectory, word: &OpeningWord) -> io::Result<Removal> {
    match fs::remove_file(path(directory, word)) {
        Ok(()) => Ok(Removal::Removed),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Removal::NotThere),
        Err(error) => Err(error),
    }
}

/// The word of the opening whose mark has the name `file_name`, `None` when no mark has that name.
#[must_use]
pub fn word_of(file_name: &str) -> Option<OpeningWord> {
    file_name
        .strip_prefix(PREFIX)?
        .strip_suffix(SUFFIX)?
        .parse()
        .ok()
}

fn path(directory: &SocketDirectory, word: &OpeningWord) -> PathBuf {
    directory.path().join(format!("{PREFIX}{word}{SUFFIX}"))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Barrier;
    use std::thread;

    use tempfile::TempDir;

    use super::*;

    fn directory() -> (TempDir, SocketDirectory) {
        let runtime = tempfile::tempdir().unwrap();
        let directory = SocketDirectory::new(runtime.path().join("agent-board"));
        directory.ensure().unwrap();
        (runtime, directory)
    }

    #[test]
    fn a_mark_is_removed_once() {
        let (_runtime, directory) = directory();
        let word = OpeningWord::from(7);
        let other = OpeningWord::from(8);
        leave(&directory, &word).unwrap();

        assert_eq!(remove(&directory, &other).unwrap(), Removal::NotThere);
        assert_eq!(remove(&directory, &word).unwrap(), Removal::Removed);
        assert_eq!(remove(&directory, &word).unwrap(), Removal::NotThere);
    }

    #[test]
    fn of_two_removals_at_the_same_time_exactly_one_removes_the_mark() {
        let (_runtime, directory) = directory();
        for number in 0..500 {
            let word = OpeningWord::from(number);
            leave(&directory, &word).unwrap();
            let start = Barrier::new(2);
            let remove_at_once = || {
                start.wait();
                remove(&directory, &word).unwrap()
            };

            let removals = thread::scope(|scope| {
                let taking = scope.spawn(remove_at_once);
                let withdrawing = scope.spawn(remove_at_once);
                [taking.join().unwrap(), withdrawing.join().unwrap()]
            });

            assert!(
                matches!(
                    removals,
                    [Removal::Removed, Removal::NotThere] | [Removal::NotThere, Removal::Removed]
                ),
                "{removals:?}"
            );
        }
    }

    #[test]
    fn a_mark_that_cannot_be_removed_is_not_said_to_be_gone() {
        let (_runtime, directory) = directory();
        let word = OpeningWord::from(7);
        fs::create_dir(path(&directory, &word)).unwrap();

        assert!(remove(&directory, &word).is_err());
    }

    #[test]
    fn a_mark_is_private_empty_and_no_file_of_a_session() {
        let (_runtime, directory) = directory();
        let word = OpeningWord::from(7);

        leave(&directory, &word).unwrap();

        let metadata = fs::metadata(path(&directory, &word)).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert_eq!(metadata.len(), 0);
        assert_eq!(directory.sessions().unwrap(), []);
        assert!(directory.files().unwrap().is_empty());
    }

    #[test]
    fn only_the_name_of_a_mark_tells_a_word() {
        let (_runtime, directory) = directory();
        let word = OpeningWord::from(7);
        let name = path(&directory, &word);
        let name = name.file_name().unwrap().to_str().unwrap();
        assert_eq!(word_of(name), Some(word));

        for other in [
            "",
            ".opening",
            ".7.opening",
            "00000000000000000000000000000007.opening",
            ".00000000000000000000000000000007",
            ".00000000000000000000000000000007.lock",
            ".0000000000000000000000000000000A.opening",
            ".00000000000000000000000000000007.opening.tmp",
        ] {
            assert_eq!(word_of(other), None, "{other}");
        }
    }

    #[test]
    fn a_word_is_32_lowercase_hex_digits() {
        let word = OpeningWord::from(0xbad_c0de);
        assert_eq!(word.to_string(), "0000000000000000000000000badc0de");
        assert_eq!(word.to_string().parse(), Ok(word));
        assert_eq!(OpeningWord::from(u128::MAX).to_string(), "f".repeat(32));

        for refused in [
            "",
            "0badc0de",
            "0000000000000000000000000BADC0DE",
            "0000000000000000000000000badc0dg",
            "0000000000000000000000000badc0de0",
            "../0000000000000000000000badc0de",
            "/0000000000000000000000000badc0d",
            "................................",
        ] {
            assert_eq!(
                refused.parse::<OpeningWord>(),
                Err(InvalidOpeningWord),
                "{refused}"
            );
        }
    }
}
