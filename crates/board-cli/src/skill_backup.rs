//! The copies the install step keeps of a skill directory it replaced: how they are named, and
//! finding them. Nothing here writes or removes.

use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;

const PREFIX: &str = "board-skill-backup-";
const TIMESTAMP_FORMAT: &str = "%Y%m%dT%H%M%SZ";

/// A backup directory and the size of the files in it, `None` when it cannot all be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Backup {
    pub(crate) path: PathBuf,
    pub(crate) bytes: Option<u64>,
}

/// The name of the backup made at `now`.
pub(crate) fn name(now: Timestamp) -> String {
    format!("{PREFIX}{}", now.strftime(TIMESTAMP_FORMAT))
}

/// The backups directly in `claude_dir`, the oldest first. A symlink is not one, whatever it is
/// named, and a directory that is missing or cannot be listed has none.
pub(crate) fn find(claude_dir: &Path) -> Vec<Backup> {
    let Ok(entries) = fs::read_dir(claude_dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_str().is_some_and(is_name))
        .filter(|entry| entry.file_type().is_ok_and(|file_type| file_type.is_dir()))
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| Backup {
            bytes: size_of_files_in(&path),
            path,
        })
        .collect()
}

/// Whether `name` is the whole name of a backup: the prefix and a time as
/// [`TIMESTAMP_FORMAT`] writes it.
fn is_name(name: &str) -> bool {
    let Some(time) = name.strip_prefix(PREFIX) else {
        return false;
    };
    time.len() == "YYYYMMDDTHHMMSSZ".len()
        && time.bytes().enumerate().all(|(index, byte)| match index {
            8 => byte == b'T',
            15 => byte == b'Z',
            _ => byte.is_ascii_digit(),
        })
}

/// The sum of the lengths of the regular files anywhere in `directory`, from their metadata
/// alone. Symlinks are neither followed nor counted.
fn size_of_files_in(directory: &Path) -> Option<u64> {
    let mut total: u64 = 0;
    let mut pending = vec![directory.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).ok()? {
            let entry = entry.ok()?;
            // Unlike `fs::metadata`, this describes a symlink rather than what it points to.
            let metadata = entry.metadata().ok()?;
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_made_for_a_time_is_recognised() {
        let made = name(Timestamp::from_second(1_700_000_000).expect("a time"));
        assert_eq!(made, "board-skill-backup-20231114T221320Z");
        assert!(is_name(&made));
    }

    #[test]
    fn a_name_is_the_prefix_and_the_time_and_nothing_else() {
        for other in [
            "board-skill-backup-",
            "board-skill-backup-old",
            "board-skill-backup-20231114T221320Z.old",
            "board-skill-backup-20231114T221320",
            "board-skill-backup-20231114-221320Z",
            "board-skill-backup-2023111xT221320Z",
            "old-board-skill-backup-20231114T221320Z",
        ] {
            assert!(!is_name(other), "{other}");
        }
    }
}
