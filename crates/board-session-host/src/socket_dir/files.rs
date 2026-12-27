//! What the control socket directory holds for each session name, recognised by the forms those
//! files have.

use std::collections::BTreeMap;
use std::fs::{self, DirEntry, FileType};
use std::io;
use std::os::unix::fs::FileTypeExt;
use std::path::PathBuf;
use std::time::SystemTime;

use super::{
    ERROR_EXTENSION, LOCK_EXTENSION, RECORD_EXTENSION, SOCKET_EXTENSION, SessionName,
    SocketDirectory,
};
use crate::private_file;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HostFileKind {
    /// `<name>.sock`, the control socket.
    Socket,
    /// `<name>.lock`, whose lock claims the name.
    Lock,
    /// `<name>.error`, the report of a launcher that failed.
    Error,
    /// `.<name>.error.<pid>`, a report being written.
    UnfinishedError,
    /// `<name>.record`, what a session host noted of a shell.
    Record,
    /// `.<name>.record.<pid>`, a record being written.
    UnfinishedRecord,
}

impl HostFileKind {
    /// Splits a file name of the directory into its session name and kind.
    fn recognise(file_name: &str) -> Option<(SessionName, Self)> {
        if let Some((name, extension)) = private_file::unfinished_owner(file_name) {
            let kind = match extension {
                ERROR_EXTENSION => Self::UnfinishedError,
                RECORD_EXTENSION => Self::UnfinishedRecord,
                _ => return None,
            };
            return Some((name, kind));
        }
        let (name, extension) = file_name.rsplit_once('.')?;
        let kind = match extension {
            SOCKET_EXTENSION => Self::Socket,
            LOCK_EXTENSION => Self::Lock,
            ERROR_EXTENSION => Self::Error,
            RECORD_EXTENSION => Self::Record,
            _ => return None,
        };
        Some((name.parse().ok()?, kind))
    }

    fn is_the_type_of(self, file_type: FileType) -> bool {
        match self {
            Self::Socket => file_type.is_socket(),
            Self::Lock
            | Self::Error
            | Self::UnfinishedError
            | Self::Record
            | Self::UnfinishedRecord => file_type.is_file(),
        }
    }
}

/// One file of a session name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostFile {
    pub kind: HostFileKind,
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: SystemTime,
}

impl SocketDirectory {
    /// The files of each session name, changing nothing. Only a socket counts as `.sock` and only a
    /// regular file as the others; symlinks and every other entry are left out. A missing directory
    /// holds nothing.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the directory or one of its entries cannot be read.
    pub fn files(&self) -> io::Result<BTreeMap<SessionName, Vec<HostFile>>> {
        let mut files: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (name, kind, entry) in self.named_entries()? {
            // The metadata of the entry itself, never of what a symlink points to.
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if kind.is_the_type_of(metadata.file_type()) {
                files.entry(name).or_default().push(HostFile {
                    kind,
                    path: entry.path(),
                    bytes: metadata.len(),
                    modified: metadata.modified()?,
                });
            }
        }
        for of_one_name in files.values_mut() {
            of_one_name.sort_by(|a, b| (a.kind, &a.path).cmp(&(b.kind, &b.path)));
        }
        Ok(files)
    }

    /// The entries whose file name has one of the forms, whatever type of file they are.
    pub(crate) fn named_entries(&self) -> io::Result<Vec<(SessionName, HostFileKind, DirEntry)>> {
        let entries = match fs::read_dir(&self.path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut named = Vec::new();
        for entry in entries {
            let entry = entry?;
            let recognised = entry.file_name().to_str().and_then(HostFileKind::recognise);
            named.extend(recognised.map(|(name, kind)| (name, kind, entry)));
        }
        Ok(named)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::test_support::{Fixture, name};

    #[test]
    fn the_files_are_those_with_the_forms_of_a_session_name() {
        let fixture = Fixture::new();
        let directory = fixture.dir.path();
        fixture.leave_socket(&name("api"));
        for file in [
            "api.lock",
            "api.error",
            ".api.error.123",
            "api.record",
            ".api.record.123",
            ".api.lock.123",
            "a.b.lock",
            ".api.error.",
            ".api.error.12x",
            ".-x.error.1",
            "-x.lock",
            "two words.lock",
            "api.lock.bak",
            "api",
            ".api.lock",
        ] {
            fs::write(directory.join(file), b"xy").unwrap();
        }

        let files = fixture.dir.files().unwrap();

        let listed: Vec<_> = files
            .iter()
            .flat_map(|(name, files)| {
                files.iter().map(move |file| {
                    (
                        name.as_str(),
                        file.kind,
                        file.path.strip_prefix(directory).unwrap().to_str().unwrap(),
                        file.bytes,
                    )
                })
            })
            .collect();
        assert_eq!(
            listed,
            [
                ("a.b", HostFileKind::Lock, "a.b.lock", 2),
                ("api", HostFileKind::Socket, "api.sock", 0),
                ("api", HostFileKind::Lock, "api.lock", 2),
                ("api", HostFileKind::Error, "api.error", 2),
                ("api", HostFileKind::UnfinishedError, ".api.error.123", 2),
                ("api", HostFileKind::Record, "api.record", 2),
                ("api", HostFileKind::UnfinishedRecord, ".api.record.123", 2),
            ]
        );
    }

    #[test]
    fn symlinks_and_files_of_the_wrong_type_are_left_out() {
        let fixture = Fixture::new();
        let directory = fixture.dir.path();
        fixture.leave_socket(&name("real"));
        fs::write(directory.join("target"), b"").unwrap();
        symlink(directory.join("real.sock"), directory.join("link.sock")).unwrap();
        symlink(directory.join("target"), directory.join("link.lock")).unwrap();
        symlink(directory.join("nowhere"), directory.join("link.error")).unwrap();
        fs::write(directory.join("plain.sock"), b"").unwrap();
        fs::create_dir(directory.join("folder.lock")).unwrap();

        let files = fixture.dir.files().unwrap();

        assert_eq!(files.into_keys().collect::<Vec<_>>(), [name("real")]);
    }

    #[test]
    fn a_missing_directory_holds_no_files() {
        let fixture = Fixture::new();
        fs::remove_dir(fixture.dir.path()).unwrap();

        assert!(fixture.dir.files().unwrap().is_empty());
    }
}
