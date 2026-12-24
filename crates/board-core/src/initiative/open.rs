//! Opens an initiative directory and its planning files without leaving the directory.
//!
//! Everything below the directory is opened relative to a directory that is already open and
//! never through a symlink, and what a file is gets asked of the open file. So nothing that is
//! swapped on disk meanwhile leads outside.

use std::fs::File;
use std::io::Read;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use jiff::Timestamp;
use rustix::fs::{CWD, Mode, OFlags, openat};
use rustix::io::Errno;

use super::{PlanningFile, Problem};

/// An open directory: that of an initiative, or that of one of its phases.
pub(super) struct Directory(OwnedFd);

impl Directory {
    /// Opens the initiative directory at a canonical path.
    pub fn open(path: &Path) -> Result<Self, Problem> {
        if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
            return Err(Problem::NotAbsolute);
        }
        // A trailing slash would make the system follow a symlink at the last part after all;
        // putting the path together from its components drops it.
        let path: PathBuf = path.components().collect();
        open_directory(CWD, &path).map_err(|errno| match errno {
            Errno::NOENT => Problem::DirectoryMissing,
            Errno::NOTDIR | Errno::LOOP => Problem::NotADirectory,
            _ => Problem::DirectoryUnreadable,
        })
    }

    /// Opens the directory of a phase, `None` when there is none.
    pub fn phase(&self, name: &str) -> Result<Option<Self>, Problem> {
        if !is_one_component(name) {
            return Err(Problem::InvalidPhaseDirectory);
        }
        match open_directory(&self.0, Path::new(name)) {
            Ok(directory) => Ok(Some(directory)),
            Err(Errno::NOENT) => Ok(None),
            Err(Errno::NOTDIR | Errno::LOOP) => Err(Problem::PhaseNotADirectory),
            Err(_) => Err(Problem::PhaseDirectoryUnreadable),
        }
    }

    /// Opens a planning file in this directory, `None` when there is none.
    pub fn file(&self, name: PlanningFile) -> Result<Option<OpenFile>, Problem> {
        // `NONBLOCK` keeps opening a pipe from waiting for its writer.
        let flags =
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOCTTY;
        match openat(&self.0, name.name(), flags, Mode::empty()) {
            Ok(fd) => OpenFile::new(File::from(fd), name).map(Some),
            Err(Errno::NOENT) => Ok(None),
            // A symlink is refused with `LOOP`, a socket with `NXIO`.
            Err(Errno::LOOP | Errno::NXIO) => Err(Problem::NotAFile(name)),
            Err(_) => Err(Problem::Unreadable(name)),
        }
    }
}

fn open_directory(parent: impl AsFd, path: &Path) -> Result<Directory, Errno> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    openat(parent, path, flags, Mode::empty()).map(Directory)
}

fn is_one_component(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\0'])
}

/// Tells whether a file is still the one that was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
}

impl Identity {
    /// When the file last changed, `None` for a time no timestamp can hold.
    pub fn modified(&self) -> Option<Timestamp> {
        let (seconds, nanoseconds) = self.modified;
        Timestamp::new(seconds, i32::try_from(nanoseconds).ok()?).ok()
    }
}

/// An open planning file that is a regular file within its size limit.
#[derive(Debug)]
pub(super) struct OpenFile {
    file: File,
    name: PlanningFile,
    identity: Identity,
}

impl OpenFile {
    fn new(file: File, name: PlanningFile) -> Result<Self, Problem> {
        let identity = identity_of(&file, name)?;
        if identity.size > name.max_bytes() {
            return Err(Problem::TooLarge(name));
        }
        Ok(Self {
            file,
            name,
            identity,
        })
    }

    pub fn identity(&self) -> Identity {
        self.identity
    }

    pub fn size(&self) -> u64 {
        self.identity.size
    }

    /// The whole content. Never reads more than one byte beyond the size the file had when it was
    /// opened, which is within the limit; a file that is no longer as it was then is refused.
    pub fn read(self) -> Result<Vec<u8>, Problem> {
        let mut content = Vec::new();
        (&self.file)
            .take(self.identity.size + 1)
            .read_to_end(&mut content)
            .map_err(|_| Problem::Unreadable(self.name))?;
        let is_whole = content.len() as u64 == self.identity.size;
        if is_whole && identity_of(&self.file, self.name)? == self.identity {
            Ok(content)
        } else {
            Err(Problem::ChangedWhileRead(self.name))
        }
    }
}

fn identity_of(file: &File, name: PlanningFile) -> Result<Identity, Problem> {
    let metadata = file.metadata().map_err(|_| Problem::Unreadable(name))?;
    if !metadata.is_file() {
        return Err(Problem::NotAFile(name));
    }
    Ok(Identity {
        device: metadata.dev(),
        inode: metadata.ino(),
        size: metadata.size(),
        modified: (metadata.mtime(), metadata.mtime_nsec()),
    })
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write;

    use tempfile::TempDir;

    use super::*;

    fn opened(dir: &TempDir) -> OpenFile {
        fs::write(dir.path().join("PHASES.json"), "{}").unwrap();
        let directory = Directory::open(dir.path()).unwrap();
        directory.file(PlanningFile::Phases).unwrap().unwrap()
    }

    #[test]
    fn a_file_that_grows_while_it_is_read_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = opened(&dir);
        let mut writer = OpenOptions::new()
            .append(true)
            .open(dir.path().join("PHASES.json"))
            .unwrap();
        writer.write_all(&vec![b' '; 8 * 1024 * 1024]).unwrap();
        assert_eq!(
            file.read(),
            Err(Problem::ChangedWhileRead(PlanningFile::Phases))
        );
    }

    #[test]
    fn a_file_that_is_cut_short_while_it_is_read_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = opened(&dir);
        fs::write(dir.path().join("PHASES.json"), "").unwrap();
        assert_eq!(
            file.read(),
            Err(Problem::ChangedWhileRead(PlanningFile::Phases))
        );
    }

    #[test]
    fn a_file_rewritten_at_the_same_size_while_it_is_read_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = opened(&dir);
        let path = dir.path().join("PHASES.json");
        fs::write(&path, "[]").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert_eq!(
            file.read(),
            Err(Problem::ChangedWhileRead(PlanningFile::Phases))
        );
    }

    #[test]
    fn a_directory_swapped_after_it_was_opened_leads_nowhere_else() {
        let dir = tempfile::tempdir().unwrap();
        let (root, outside) = (dir.path().join("root"), dir.path().join("outside"));
        fs::create_dir_all(root.join("one")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(root.join("one/TASKS.json"), "inside").unwrap();
        fs::write(outside.join("TASKS.json"), "outside").unwrap();

        let phase = Directory::open(&root)
            .unwrap()
            .phase("one")
            .unwrap()
            .unwrap();
        fs::rename(root.join("one"), root.join("moved")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("one")).unwrap();
        let file = phase.file(PlanningFile::Tasks).unwrap().unwrap();
        assert_eq!(file.read().unwrap(), b"inside");
    }
}
