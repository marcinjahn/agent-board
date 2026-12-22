//! Reading the state directory and the runtime directory without ever leaving them: no symlink
//! below the two is followed, and every path comes from a name read there.

use std::collections::BTreeMap;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use board_core::store::Store;
use board_session_host::socket_dir::{HostFile, SessionName, SocketDirectory};

/// A directory of the board that cannot be read.
#[derive(Debug, thiserror::Error)]
#[error("cannot read {}: {source}", path.display())]
pub struct UnreadableDirectory {
    path: PathBuf,
    #[source]
    source: io::Error,
}

/// The state directory and the runtime directory, each resolved once.
#[derive(Debug, Clone)]
pub struct Directories {
    state: PathBuf,
    runtime: Option<SocketDirectory>,
}

impl Directories {
    /// Resolves both directories, which may themselves be reached through symlinks. One that does
    /// not exist holds nothing and is not created. `runtime` is the directory of the control
    /// sockets itself; one that cannot be resolved counts as none.
    ///
    /// # Errors
    ///
    /// Returns [`UnreadableDirectory`] when the state directory is there and cannot be resolved.
    pub fn open(state: &Path, runtime: Option<&Path>) -> Result<Self, UnreadableDirectory> {
        let resolved = resolve(state).map_err(|source| UnreadableDirectory {
            path: state.to_owned(),
            source,
        })?;
        let runtime = runtime.and_then(|runtime| {
            resolve(runtime)
                .inspect_err(|error| tracing::warn!("cannot read {}: {error}", runtime.display()))
                .ok()
        });
        Ok(Self {
            state: resolved,
            runtime: runtime.map(SocketDirectory::new),
        })
    }

    /// The resolved state directory.
    #[must_use]
    pub fn state(&self) -> &Path {
        &self.state
    }

    /// The control socket directory at its resolved place, `None` when there is none to look in.
    #[must_use]
    pub const fn runtime(&self) -> Option<&SocketDirectory> {
        self.runtime.as_ref()
    }

    pub(super) fn store(&self) -> Store {
        Store::new(&self.state)
    }

    /// What is directly in the subdirectory `name` of the state directory.
    pub(super) fn subdirectory(&self, name: &str) -> Contents {
        let path = self.state.join(name);
        match list(&path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Contents::Listed(BTreeMap::new())
            }
            Err(source) => Contents::Unreadable(UnreadableDirectory { path, source }),
        }
    }

    /// The regular file `name` directly in the state directory.
    pub(super) fn state_file(&self, name: &str) -> Option<Found> {
        let path = self.state.join(name);
        let metadata = fs::symlink_metadata(&path).ok()?;
        Found::new(path, &metadata)
            .ok()
            .filter(|found| found.is(Type::File))
    }

    /// The files of each session host's name in the runtime directory.
    pub(super) fn host_files(&self) -> BTreeMap<SessionName, Vec<HostFile>> {
        let Some(runtime) = &self.runtime else {
            return BTreeMap::new();
        };
        runtime.files().unwrap_or_else(|error| {
            tracing::warn!("cannot read {}: {error}", runtime.path().display());
            BTreeMap::new()
        })
    }
}

fn resolve(directory: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(directory) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(directory.to_owned()),
        resolved => resolved,
    }
}

/// What a subdirectory of the state directory holds.
#[derive(Debug)]
pub(super) enum Contents {
    /// Its entries by name, none when it does not exist. Names that are not UTF-8 are left out.
    Listed(BTreeMap<String, Found>),
    /// Something else than a real directory has its name, which is not looked into.
    NotADirectory,
    Unreadable(UnreadableDirectory),
}

impl Contents {
    /// Its entries, or why there is no telling what they are.
    pub(super) fn entries(&self) -> Result<&BTreeMap<String, Found>, String> {
        match self {
            Self::Listed(entries) => Ok(entries),
            Self::NotADirectory => Err("it is no real directory".to_owned()),
            Self::Unreadable(error) => Err(error.to_string()),
        }
    }
}

fn list(directory: &Path) -> io::Result<Contents> {
    if !fs::symlink_metadata(directory)?.is_dir() {
        return Ok(Contents::NotADirectory);
    }
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // The metadata of the entry itself, never of what a symlink points to.
        match entry
            .metadata()
            .and_then(|metadata| Found::new(entry.path(), &metadata))
        {
            Ok(found) => {
                entries.insert(name, found);
            }
            // Removed since the listing.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(Contents::Listed(entries))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Type {
    File,
    Directory,
    /// A symlink, or anything else the board never makes in its state directory.
    Other,
}

/// One entry of the state directory or of a subdirectory of it, as it was when it was looked at.
#[derive(Debug, Clone)]
pub(super) struct Found {
    path: PathBuf,
    file_type: Type,
    bytes: u64,
    modified: SystemTime,
}

impl Found {
    fn new(path: PathBuf, metadata: &Metadata) -> io::Result<Self> {
        let (file_type, bytes) = if metadata.is_file() {
            (Type::File, metadata.len())
        } else if metadata.is_dir() {
            (Type::Directory, 0)
        } else {
            (Type::Other, 0)
        };
        Ok(Self {
            path,
            file_type,
            bytes,
            modified: metadata.modified()?,
        })
    }

    pub(super) fn is(&self, file_type: Type) -> bool {
        self.file_type == file_type
    }

    pub(super) const fn modified(&self) -> SystemTime {
        self.modified
    }

    /// The length of a file; of a directory, 0 until it is [`Self::measured`].
    pub(super) const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Gives a directory the sum of the lengths of the regular files anywhere in it.
    pub(super) fn measured(mut self) -> Self {
        if self.is(Type::Directory) {
            self.bytes = bytes_within(&self.path);
        }
        self
    }
}

/// What cannot be read adds nothing.
fn bytes_within(directory: &Path) -> u64 {
    let mut bytes = 0;
    let mut directories = vec![directory.to_owned()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(metadata) if metadata.is_dir() => directories.push(entry.path()),
                Ok(metadata) if metadata.is_file() => bytes += metadata.len(),
                _ => {}
            }
        }
    }
    bytes
}
