//! The lines about what was read of the deployments, as the running server holds them, and the one
//! file in the private directory they are kept in.

use std::path::Path;

use board_core::deploy_lines::{DeployLines, FileError};
use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};

const FILE_NAME: &str = "deploy-lines.json";

#[derive(Debug, thiserror::Error)]
pub(crate) enum DeployLinesError {
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    #[error("cannot write the lines about the deployments: {0}")]
    Serialize(#[from] serde_json::Error),
}

#[derive(Debug, thiserror::Error)]
enum ReadError {
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    #[error("{FILE_NAME} is left as it is: {0}")]
    File(#[from] FileError),
}

#[derive(Debug, Default)]
pub(crate) struct KeptLines {
    /// `None` when they are held in memory alone: without a private directory, and beside a file
    /// that cannot be read or that a newer version wrote, which is never overwritten.
    directory: Option<PrivateDirectory>,
    lines: DeployLines,
}

impl KeptLines {
    /// Opens the lines in `directory`. Those that cannot be used are logged, and it begins without
    /// any. Blocks on the disk.
    pub fn open(directory: Option<&Path>) -> Self {
        let Some(directory) = directory.map(PrivateDirectory::new) else {
            return Self::default();
        };
        match read(&directory) {
            Ok(lines) => Self {
                directory: Some(directory),
                lines,
            },
            Err(error) => {
                tracing::warn!("the lines about the deployments cannot be used: {error}");
                Self::default()
            }
        }
    }

    pub const fn get(&self) -> &DeployLines {
        &self.lines
    }

    /// Puts `lines` in the place of those there are, unless they cannot be written.
    pub fn put(&mut self, lines: DeployLines) -> Result<(), DeployLinesError> {
        if let Some(directory) = &self.directory {
            directory.write(FILE_NAME, &lines.encode()?)?;
        }
        self.lines = lines;
        Ok(())
    }
}

fn read(directory: &PrivateDirectory) -> Result<DeployLines, ReadError> {
    Ok(match directory.read(FILE_NAME)? {
        Some(content) => DeployLines::decode(&content)?,
        None => DeployLines::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared() -> DeployLines {
        let mut lines = DeployLines::default();
        lines.declare("hub", true);
        lines
    }

    #[test]
    fn saved_lines_are_there_after_a_restart() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("private");
        let mut kept = KeptLines::open(Some(&directory));
        assert_eq!(*kept.get(), DeployLines::default());
        assert!(!directory.exists(), "nothing was saved yet");

        kept.put(declared()).unwrap();
        assert_eq!(*KeptLines::open(Some(&directory)).get(), declared());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let directory = PrivateDirectory::new(root.path().join("private"));
        for content in ["{", r#"{"version": 2}"#] {
            directory.write(FILE_NAME, content.as_bytes()).unwrap();
            let mut kept = KeptLines::open(Some(directory.path()));
            assert_eq!(*kept.get(), DeployLines::default());
            kept.put(declared()).unwrap();
            assert_eq!(*kept.get(), declared());
            let left = directory.read(FILE_NAME).unwrap().unwrap();
            assert_eq!(left, content.as_bytes());
        }
    }
}
