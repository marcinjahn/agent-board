//! Files that the server opens itself, below a directory it holds open, never through a link.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::{
    CWD, Dir, FileType, Mode, OFlags, ResolveFlags, Stat, fstat, openat2, readlinkat,
};
use rustix::io::Errno;

/// The path of a file in a repository, which leads down from its root and not into a git
/// directory.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RepositoryPath(Vec<u8>);

impl RepositoryPath {
    #[must_use]
    pub fn new(path: &[u8]) -> Option<Self> {
        let leads_down = path
            .split(|byte| *byte == b'/')
            .all(|part| !matches!(part, b"" | b"." | b"..") && !part.eq_ignore_ascii_case(b".git"));
        (leads_down && !path.contains(&0)).then(|| Self(path.to_owned()))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    #[must_use]
    pub fn as_os_str(&self) -> &OsStr {
        OsStr::from_bytes(&self.0)
    }
}

/// A directory that is held open, so that what is found is below it whatever takes its place.
#[derive(Debug)]
pub(super) struct Tree(OwnedFd);

/// What is at a path of a [`Tree`].
#[derive(Debug)]
pub(super) enum Found {
    File {
        file: File,
        size: u64,
        is_executable: bool,
    },
    /// A symbolic link, with its target text.
    Link(Vec<u8>),
    Directory,
}

impl Tree {
    /// `path` has to be canonical.
    pub fn open(path: &Path) -> io::Result<Self> {
        let directory = openat2(
            CWD,
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        )?;
        Ok(Self(directory))
    }

    /// The directory at `path` below this one, whose own path is empty.
    pub fn below(&self, path: &OsStr) -> io::Result<Self> {
        let path = if path.is_empty() {
            OsStr::new(".")
        } else {
            path
        };
        self.open_below(path, OFlags::RDONLY | OFlags::DIRECTORY)
            .map(Self)
    }

    /// What lies in the directory itself.
    pub fn entries(&self) -> io::Result<Dir> {
        Ok(Dir::read_from(&self.0)?)
    }

    /// What the system tells of the place itself, a link included.
    pub fn stat(&self, path: &OsStr) -> io::Result<Stat> {
        Ok(fstat(
            self.open_below(path, OFlags::PATH | OFlags::NOFOLLOW)?,
        )?)
    }

    pub fn find(&self, path: &OsStr) -> io::Result<Found> {
        // Looked at before it is opened: opening a device can have an effect.
        let place = self.open_below(path, OFlags::PATH | OFlags::NOFOLLOW)?;
        match FileType::from_raw_mode(fstat(&place)?.st_mode) {
            FileType::RegularFile => {
                // Without `NONBLOCK`, a pipe that took the place would be waited for.
                let file =
                    self.open_below(path, OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY)?;
                regular(file)
            }
            FileType::Symlink => Ok(Found::Link(
                readlinkat(&place, "", Vec::new())?.into_bytes(),
            )),
            FileType::Directory => Ok(Found::Directory),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    /// The content of the regular file at `path`; `None` when there is none, or something else is
    /// in its place.
    pub fn content(&self, path: impl AsRef<OsStr>, limit: u64) -> io::Result<Option<Vec<u8>>> {
        match self.find(path.as_ref()) {
            Ok(Found::File { file, .. }) => match read_up_to(file, limit)? {
                Some(content) => Ok(Some(content)),
                None => Err(io::ErrorKind::FileTooLarge.into()),
            },
            Ok(Found::Link(_) | Found::Directory) => Ok(None),
            Err(error) if is_absent(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The size of what is at `path`, the length of its target text for a link.
    pub fn size(&self, path: &OsStr) -> io::Result<u64> {
        u64::try_from(self.stat(path)?.st_size).map_err(io::Error::other)
    }

    fn open_below(&self, path: &OsStr, flags: OFlags) -> io::Result<OwnedFd> {
        Ok(openat2(
            &self.0,
            path,
            flags | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
        )?)
    }
}

/// Opens the regular file at `path`, whose directory has to be canonical.
pub(super) fn open_file(path: &Path) -> io::Result<File> {
    open_regular(path, ResolveFlags::NO_SYMLINKS)
}

/// The content of a file that the user has named, also through links; `None` when there is none.
pub(super) fn content_of_user(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match open_regular(path, ResolveFlags::empty()) {
        Ok(file) => file,
        Err(error) if is_absent(&error) || error.kind() == io::ErrorKind::Unsupported => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    read_up_to(file, limit)?
        .map(Some)
        .ok_or_else(|| io::ErrorKind::FileTooLarge.into())
}

fn open_regular(path: &Path, resolve: ResolveFlags) -> io::Result<File> {
    let file = openat2(
        CWD,
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
        resolve,
    )?;
    match regular(file)? {
        Found::File { file, .. } => Ok(file),
        Found::Link(_) | Found::Directory => Err(io::ErrorKind::Unsupported.into()),
    }
}

fn regular(file: OwnedFd) -> io::Result<Found> {
    let stat = fstat(&file)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(Found::File {
        file: file.into(),
        size: u64::try_from(stat.st_size).map_err(io::Error::other)?,
        is_executable: Mode::from_raw_mode(stat.st_mode).contains(Mode::XUSR),
    })
}

/// The content of `file`, or `None` when it has more than `limit` bytes.
pub(super) fn read_up_to(file: File, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let mut content = Vec::new();
    let length = file.take(limit + 1).read_to_end(&mut content)?;
    Ok(u64::try_from(length)
        .is_ok_and(|length| length <= limit)
        .then_some(content))
}

/// Whether there is nothing at a path, or a link or a file stands where a directory was.
///
/// `XDEV` is the answer below a [`Tree`] when what was there is moved out of it while it is opened.
pub(super) fn is_absent(error: &io::Error) -> bool {
    [Errno::NOENT, Errno::NOTDIR, Errno::LOOP, Errno::XDEV]
        .iter()
        .any(|absent| error.raw_os_error() == Some(absent.raw_os_error()))
}
