//! Reading the state directory and the runtime directory, and deleting from them, without ever
//! leaving them: no symlink below the two is followed, and every path comes from a name read there.

use std::collections::BTreeMap;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use board_core::lifeline::{self, ForRemoval, RemovalGuard};
use board_core::store::Store;
use board_session_host::opening_mark::{self, OpeningWord};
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
            Err(error) if error.kind() == io::ErrorKind::NotFound => Contents::Listed {
                directory: path,
                entries: BTreeMap::new(),
            },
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

    /// The opening marks in the runtime directory.
    pub(super) fn opening_marks(&self) -> Vec<(OpeningWord, Found)> {
        let Some(runtime) = &self.runtime else {
            return Vec::new();
        };
        let entries = match list(runtime.path()) {
            Ok(Contents::Listed { entries, .. }) => entries,
            Ok(Contents::NotADirectory | Contents::Unreadable(_)) => return Vec::new(),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    tracing::warn!("cannot read {}: {error}", runtime.path().display());
                }
                return Vec::new();
            }
        };
        entries
            .into_iter()
            .filter(|(_, found)| found.is(Type::File))
            .filter_map(|(name, found)| Some((opening_mark::word_of(&name)?, found)))
            .collect()
    }

    /// Removes those of the `selected` files of the session host `name` that are still as they were,
    /// and returns them. `None` when the name is claimed, which leaves everything as it is.
    pub(super) fn remove_host_files(
        &self,
        name: &SessionName,
        selected: &[HostFile],
    ) -> io::Result<Option<Vec<HostFile>>> {
        let Some(runtime) = &self.runtime else {
            return Ok(Some(Vec::new()));
        };
        if !is_where_it_was(runtime.path())? {
            return Ok(Some(Vec::new()));
        }
        runtime.remove_leftover_files(name, |file| selected.contains(file))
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
    Listed {
        directory: PathBuf,
        entries: BTreeMap<String, Found>,
    },
    /// Something else than a real directory has its name, which is not looked into.
    NotADirectory,
    Unreadable(UnreadableDirectory),
}

impl Contents {
    /// Its entries, or why there is no telling what they are.
    pub(super) fn entries(&self) -> Result<&BTreeMap<String, Found>, String> {
        match self {
            Self::Listed { entries, .. } => Ok(entries),
            Self::NotADirectory => Err("it is no real directory".to_owned()),
            Self::Unreadable(error) => Err(error.to_string()),
        }
    }

    /// The place of the entry `name`, whether or not there is one. `None` when there is no telling.
    pub(super) fn place(&self, name: &str) -> Option<Place> {
        match self {
            Self::Listed { directory, entries } => Some(Place {
                path: directory.join(name),
                found: entries.get(name).cloned().map(Found::measured),
            }),
            Self::NotADirectory | Self::Unreadable(_) => None,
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
    Ok(Contents::Listed {
        directory: directory.to_owned(),
        entries,
    })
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

/// How a [`Place`] is compared with what was found there before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// Of the same type and last written at the same time.
    Unchanged,
    Changed,
    Gone,
}

/// Where the board keeps one thing, and what was found there.
#[derive(Debug, Clone)]
pub(super) struct Place {
    path: PathBuf,
    /// `None` when nothing was there.
    found: Option<Found>,
}

impl Place {
    pub(super) fn of(found: Found) -> Self {
        Self {
            path: found.path.clone(),
            found: Some(found),
        }
    }

    /// The same place with nothing found there.
    pub(super) fn emptied(self) -> Self {
        Self {
            found: None,
            ..self
        }
    }

    pub(super) const fn holds_something(&self) -> bool {
        self.found.is_some()
    }

    pub(super) fn bytes(&self) -> u64 {
        self.found.as_ref().map_or(0, Found::bytes)
    }

    pub(super) fn look_again(&self) -> io::Result<Look> {
        let Some(now) = look_at(&self.path)? else {
            return Ok(Look::Gone);
        };
        let is_unchanged = self.found.as_ref().is_some_and(|found| {
            now.is(found.file_type) && now.modified == found.modified && !now.is(Type::Other)
        });
        Ok(if is_unchanged {
            Look::Unchanged
        } else {
            Look::Changed
        })
    }

    /// Deletes what was found here. Something that is gone already is no error, and something of
    /// another type in its place is one.
    pub(super) fn remove(&self) -> io::Result<()> {
        let (Some(found), Some(now)) = (&self.found, look_at(&self.path)?) else {
            return Ok(());
        };
        let removed = match found.file_type {
            Type::File if now.is(Type::File) => fs::remove_file(&self.path),
            Type::Directory if now.is(Type::Directory) => fs::remove_dir_all(&self.path),
            _ => Err(io::Error::other(format!(
                "{} is no longer what it was",
                self.path.display()
            ))),
        };
        match removed {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Takes the lock of the lifeline file at this place.
    pub(super) fn take_lifeline(&self) -> io::Result<ForRemoval> {
        if !is_in_its_directory(&self.path)? {
            return Ok(ForRemoval::Missing);
        }
        lifeline::take_for_removal(&self.path)
    }

    /// Deletes the lifeline file at this place, which `guard` holds.
    pub(super) fn remove_lifeline(&self, guard: RemovalGuard) -> io::Result<()> {
        if is_in_its_directory(&self.path)? {
            guard.remove()?;
        }
        Ok(())
    }
}

/// What is at `path` now, `None` when nothing is.
fn look_at(path: &Path) -> io::Result<Option<Found>> {
    if !is_in_its_directory(path)? {
        return Ok(None);
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) => Found::new(path.to_owned(), &metadata).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether the directory that `path` was read from is still there.
///
/// # Errors
///
/// Returns an error when `path` now leads somewhere else.
fn is_in_its_directory(path: &Path) -> io::Result<bool> {
    path.parent().map_or(Ok(false), is_where_it_was)
}

/// Whether `directory`, a path that was free of symlinks when it was read, is still there.
///
/// # Errors
///
/// Returns an error when a symlink now leads from it to another place.
fn is_where_it_was(directory: &Path) -> io::Result<bool> {
    match fs::canonicalize(directory) {
        Ok(canonical) if canonical == directory => Ok(true),
        Ok(canonical) => Err(io::Error::other(format!(
            "{} now leads to {}",
            directory.display(),
            canonical.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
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
