//! Reading and atomically replacing the small text files `install` edits.

use std::fs;
use std::io::{self, Write as _};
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

/// Replaces an existing file's content by renaming a finished temporary file over it,
/// so a reader sees either the old or the new content and the permissions are kept.
///
/// A symlink is followed, so the file it points to is edited and the link stays.
pub(super) fn replace(path: &Path, content: &str) -> Result<(), InstallError> {
    let target = fs::canonicalize(path).map_err(InstallError::io("resolve", path))?;
    let permissions = fs::metadata(&target)
        .map_err(InstallError::io("inspect", &target))?
        .permissions();
    let dir = target.parent().ok_or_else(|| {
        InstallError::io("find the directory of", &target)(io::Error::other("no parent"))
    })?;

    let mut temp = NamedTempFile::new_in(dir).map_err(InstallError::io("create a file in", dir))?;
    temp.write_all(content.as_bytes())
        .map_err(InstallError::io("write", temp.path()))?;
    temp.as_file()
        .set_permissions(permissions)
        .map_err(InstallError::io("set permissions of", temp.path()))?;
    temp.persist(&target)
        .map_err(|err| InstallError::io("replace", &target)(err.error))?;
    Ok(())
}
