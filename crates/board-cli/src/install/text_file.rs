//! Reading, atomically replacing and atomically creating the small text files `install` manages.

use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use tempfile::NamedTempFile;

use super::InstallError;

/// Reads a file, or returns `None` if it does not exist.
pub(super) fn read(path: &Path) -> Result<Option<String>, InstallError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(InstallError::io("read", path)(err)),
    }
}

/// The permissions of a file this module creates: readable by everyone, as unit and
/// configuration files usually are.
const NEW_FILE_MODE: u32 = 0o644;

/// Replaces an existing file's content by renaming a finished temporary file over it,
/// so a reader sees either the old or the new content and the permissions are kept.
///
/// A symlink is followed, so the file it points to is edited and the link stays.
pub(super) fn replace(path: &Path, content: &str) -> Result<(), InstallError> {
    let target = fs::canonicalize(path).map_err(InstallError::io("resolve", path))?;
    let permissions = fs::metadata(&target)
        .map_err(InstallError::io("inspect", &target))?
        .permissions();
    let temp = stage(&target, content, permissions)?;
    temp.persist(&target)
        .map_err(|err| InstallError::io("replace", &target)(err.error))?;
    Ok(())
}

/// Writes a file, creating its directory when needed, or replaces it as [`replace`] does.
pub(super) fn write(path: &Path, content: &str) -> Result<(), InstallError> {
    if path.exists() {
        return replace(path, content);
    }
    let temp = stage(path, content, fs::Permissions::from_mode(NEW_FILE_MODE))?;
    temp.persist(path)
        .map_err(|err| InstallError::io("create", path)(err.error))?;
    Ok(())
}

/// Creates a file, and its directory when needed, unless something is already at `path`.
/// Returns whether the file was created.
pub(super) fn create_new(path: &Path, content: &str) -> Result<bool, InstallError> {
    let temp = stage(path, content, fs::Permissions::from_mode(NEW_FILE_MODE))?;
    match temp.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(InstallError::io("create", path)(err.error)),
    }
}

/// Writes `content` to a temporary file in the directory of `target`, which is created when
/// needed, so that renaming it onto `target` stays on one file system.
fn stage(
    target: &Path,
    content: &str,
    permissions: fs::Permissions,
) -> Result<NamedTempFile, InstallError> {
    let dir = target.parent().ok_or_else(|| {
        InstallError::io("find the directory of", target)(io::Error::other("no parent"))
    })?;
    fs::create_dir_all(dir).map_err(InstallError::io("create", dir))?;
    let mut temp = NamedTempFile::new_in(dir).map_err(InstallError::io("create a file in", dir))?;
    temp.write_all(content.as_bytes())
        .map_err(InstallError::io("write", temp.path()))?;
    temp.as_file()
        .set_permissions(permissions)
        .map_err(InstallError::io("set permissions of", temp.path()))?;
    Ok(temp)
}
