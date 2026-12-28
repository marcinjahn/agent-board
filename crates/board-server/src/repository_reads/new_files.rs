//! The files of a workspace that neither its index nor an ignore rule knows.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::time::Instant;

use rustix::fs::FileType;

use super::files::{RepositoryPath, Tree, is_absent};
use super::ignore_rules::{DirectoryLists, IgnoreList};
use super::index::IndexEntry;
use super::neutral::MAX_RULES_BYTES;

/// The files that the index knows, and their directories.
pub(super) struct Tracked<'a> {
    files: HashSet<&'a [u8]>,
    directories: HashSet<&'a [u8]>,
}

impl<'a> Tracked<'a> {
    pub fn new(entries: &'a [IndexEntry]) -> Self {
        let files: HashSet<_> = entries.iter().map(|entry| entry.path.as_bytes()).collect();
        let directories = files.iter().flat_map(|path| directories_of(path)).collect();
        Self { files, directories }
    }

    pub fn contains(&self, path: &[u8]) -> bool {
        self.files.contains(path)
    }
}

/// The directories on the way to `path`, without the root.
pub(super) fn directories_of(path: &[u8]) -> impl Iterator<Item = &[u8]> {
    path.iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'/')
        .map(|(slash, _)| &path[..slash])
}

/// What ignores files besides the lists of the workspace's directories.
#[derive(Debug, Default)]
pub(super) struct IgnoreRules {
    pub ignore_case: bool,
    /// The first with a rule for a file decides.
    pub general: Vec<IgnoreList>,
}

/// How far a search goes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bounds {
    pub until: Instant,
    /// How many bytes all the names can have.
    pub names: u64,
}

struct Directory {
    /// Empty for the root, else with a `/` at its end.
    prefix: Vec<u8>,
    lists: DirectoryLists,
}

/// Finds them in the order of their names. A link is a file, and a repository inside the workspace
/// is one entry.
pub(super) fn new_files(
    tree: &Tree,
    tracked: &Tracked<'_>,
    rules: &IgnoreRules,
    bounds: Bounds,
) -> io::Result<Vec<RepositoryPath>> {
    let mut found = Vec::new();
    let mut length = 0;
    let mut left = vec![Directory {
        prefix: Vec::new(),
        lists: DirectoryLists::default(),
    }];
    while let Some(Directory { prefix, lists }) = left.pop() {
        let path = prefix.strip_suffix(b"/").unwrap_or(&prefix);
        let directory = match tree.below(OsStr::from_bytes(path)) {
            Ok(directory) => directory,
            // It is gone, or something else has taken its place.
            Err(error) if is_absent(&error) => continue,
            // `git` passes over a directory that it may not read as well.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => continue,
            Err(error) => return Err(error),
        };
        let lists = match directory.content(".gitignore", MAX_RULES_BYTES)? {
            Some(rules_here) => lists.with(
                prefix.len(),
                IgnoreList::parse(&rules_here, rules.ignore_case),
            ),
            None => lists,
        };
        for entry in directory.entries()? {
            if Instant::now() > bounds.until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let entry = entry?;
            let name = entry.file_name().to_bytes();
            if matches!(name, b"." | b"..") || name.eq_ignore_ascii_case(b".git") {
                continue;
            }
            let path = [&prefix, name].concat();
            if tracked.contains(&path) && entry.file_type() != FileType::Directory {
                continue;
            }
            let kind = match entry.file_type() {
                FileType::Unknown => match directory.stat(OsStr::from_bytes(name)) {
                    Ok(stat) => FileType::from_raw_mode(stat.st_mode),
                    Err(error) if is_absent(&error) => continue,
                    Err(error) => return Err(error),
                },
                kind => kind,
            };
            let is_directory = kind == FileType::Directory;
            let is_file = matches!(kind, FileType::RegularFile | FileType::Symlink);
            if !is_directory && !is_file || lists.ignore(&path, is_directory, &rules.general) {
                continue;
            }
            if is_directory {
                // A submodule of the index.
                if tracked.contains(&path) {
                    continue;
                }
                let is_repository = !tracked.directories.contains(&path[..])
                    && directory
                        .stat(OsStr::from_bytes(&[name, b"/.git"].concat()))
                        .is_ok();
                if !is_repository {
                    left.push(Directory {
                        prefix: [&path[..], b"/"].concat(),
                        lists: lists.clone(),
                    });
                    continue;
                }
            }
            length += u64::try_from(path.len()).map_err(io::Error::other)?;
            if length > bounds.names {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            found.extend(RepositoryPath::new(&path));
        }
    }
    found.sort_unstable();
    Ok(found)
}
