//! Reading, atomically replacing and atomically creating the small files the install commands
//! manage. What is written is on the disk, under its name, when the function returns.

use std::fs::{self, File, Permissions};
use std::io::{self, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use tempfile::NamedTempFile;

use super::InstallError;

/// Reads a file, or returns `None` if it does not exist.
pub(crate) fn read(path: &Path) -> Result<Option<String>, InstallError> {
    if_there(fs::read_to_string(path)).map_err(InstallError::io("read", path))
}

/// Reads a file, which may hold anything, with its permissions, or returns `None` if it does not
/// exist.
pub(super) fn read_bytes(path: &Path) -> Result<Option<(Vec<u8>, Permissions)>, InstallError> {
    let content = fs::read(path).and_then(|content| Ok((content, fs::metadata(path)?)));
    if_there(content)
        .map(|read| read.map(|(content, metadata)| (content, metadata.permissions())))
        .map_err(InstallError::io("read", path))
}

/// The result of an operation on something that may not exist.
pub(crate) fn if_there<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The permissions of a file this module creates: readable by everyone, as unit and
/// configuration files usually are.
pub(crate) const NEW_FILE_MODE: u32 = 0o644;

/// Replaces an existing file's content by renaming a finished temporary file over it,
/// so a reader sees either the old or the new content and the permissions are kept.
///
/// A symlink is followed, so the file it points to is edited and the link stays.
pub(super) fn replace(path: &Path, content: &str) -> Result<(), InstallError> {
    let target = fs::canonicalize(path).map_err(InstallError::io("resolve", path))?;
    let permissions = fs::metadata(&target)
        .map_err(InstallError::io("inspect", &target))?
        .permissions();
    put(&target, content.as_bytes(), permissions)
}

/// Writes a file, creating its directory when needed, or replaces it as [`replace`] does.
pub(super) fn write(path: &Path, content: &str) -> Result<(), InstallError> {
    if path.exists() {
        return replace(path, content);
    }
    put(
        path,
        content.as_bytes(),
        Permissions::from_mode(NEW_FILE_MODE),
    )
}

/// Puts a file with `content` and `permissions` at `path`, in place of any file or link there, and
/// creates its directory when needed.
pub(crate) fn put(
    path: &Path,
    content: &[u8],
    permissions: Permissions,
) -> Result<(), InstallError> {
    let temp = stage(path, content, permissions)?;
    temp.persist(path)
        .map_err(|err| InstallError::io("write", path)(err.error))?;
    sync_entry(path)
}

/// Creates a file, and its directory when needed, unless something is already at `path`.
/// Returns whether the file was created.
pub(super) fn create_new(path: &Path, content: &str) -> Result<bool, InstallError> {
    let permissions = Permissions::from_mode(NEW_FILE_MODE);
    let temp = stage(path, content.as_bytes(), permissions)?;
    match temp.persist_noclobber(path) {
        Ok(_) => sync_entry(path).map(|()| true),
        Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(InstallError::io("create", path)(err.error)),
    }
}

/// Makes the creation, renaming or removal of the entry `path` of its directory last.
pub(crate) fn sync_entry(path: &Path) -> Result<(), InstallError> {
    let dir = directory_of(path)?;
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(InstallError::io("save the changes in", dir))
}

/// Writes `content` to a temporary file in the directory of `target`, which is created when
/// needed, so that renaming it onto `target` stays on one file system.
fn stage(
    target: &Path,
    content: &[u8],
    permissions: Permissions,
) -> Result<NamedTempFile, InstallError> {
    let dir = directory_of(target)?;
    fs::create_dir_all(dir).map_err(InstallError::io("create", dir))?;
    let mut temp = NamedTempFile::new_in(dir).map_err(InstallError::io("create a file in", dir))?;
    temp.write_all(content)
        .map_err(InstallError::io("write", temp.path()))?;
    temp.as_file()
        .set_permissions(permissions)
        .map_err(InstallError::io("set permissions of", temp.path()))?;
    temp.as_file()
        .sync_all()
        .map_err(InstallError::io("save", temp.path()))?;
    Ok(temp)
}

fn directory_of(path: &Path) -> Result<&Path, InstallError> {
    path.parent().ok_or_else(|| {
        InstallError::io("find the directory of", path)(io::Error::other("no parent"))
    })
}
