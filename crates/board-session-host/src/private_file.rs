//! The JSON files the session host leaves next to the control sockets: private to the user, and
//! never seen half written.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::socket_dir::SessionName;

pub(crate) const FILE_MODE: u32 = 0o600;

/// Writes `content` to `path`, replacing an earlier file.
pub(crate) fn write(path: &Path, content: &impl Serialize) -> io::Result<()> {
    let mut json = serde_json::to_vec(content).map_err(io::Error::other)?;
    json.push(b'\n');
    let unfinished = unfinished_path(path)?;
    let written = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(FILE_MODE)
        .open(&unfinished)
        .and_then(|mut file| file.write_all(&json))
        .and_then(|()| fs::rename(&unfinished, path));
    if written.is_err() {
        let _ = fs::remove_file(&unfinished);
    }
    written
}

/// Reads the file at `path`, if there is one. One that does not hold a `T` is
/// [`io::ErrorKind::InvalidData`].
pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let content = match fs::read(path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    serde_json::from_slice(&content)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// `.<file name>.<pid>`, what a file is written to before it takes its name. A name that starts
/// with '.' is never a valid session name, so the file is never taken for a session.
fn unfinished_path(path: &Path) -> io::Result<PathBuf> {
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut unfinished = OsString::from(".");
    unfinished.push(file_name);
    unfinished.push(format!(".{}", std::process::id()));
    Ok(path.with_file_name(unfinished))
}

/// The session and the extension of the file that `file_name` is the unfinished form of, if it is
/// one.
pub(crate) fn unfinished_owner(file_name: &str) -> Option<(SessionName, &str)> {
    let (rest, pid) = file_name.strip_prefix('.')?.rsplit_once('.')?;
    let (name, extension) = rest.rsplit_once('.')?;
    let is_pid = !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit());
    if !is_pid {
        return None;
    }
    Some((name.parse().ok()?, extension))
}
