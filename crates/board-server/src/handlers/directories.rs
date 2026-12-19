//! The directories the page lets the user pick a start directory from.

use std::fs;
use std::io;
use std::path::Path;

use board_core::board::Fields;
use board_core::config::expand_home;
use serde_json::{Value, json};

use crate::error::Error;
use crate::state::AppState;

/// The directories in the directory the query names, or in the home directory when it names
/// none. Directories whose names start with a `.` are left out, and so are names that are not
/// valid UTF-8, which the page cannot hand back.
pub(crate) fn get(app: &AppState, query: &Fields) -> Result<Value, Error> {
    let given = query.get("path").and_then(Value::as_str).unwrap_or("~");
    let path = expand_home(given, app.config.start.home.as_deref())
        .filter(|path| path.is_absolute())
        .ok_or_else(|| Error::bad_request("give the directory as an absolute path"))?;
    let canonical = fs::canonicalize(&path).map_err(|error| match error.kind() {
        io::ErrorKind::PermissionDenied => cannot_read(&path, &error),
        _ => missing(&path),
    })?;
    if !canonical.is_dir() {
        return Err(missing(&path));
    }
    let text = canonical.to_str().ok_or_else(|| {
        Error::bad_request(format!(
            "the directory {} has a path that is not valid UTF-8",
            path.display()
        ))
    })?;
    let names = directories_in(&canonical).map_err(|error| cannot_read(&path, &error))?;
    Ok(json!({
        "path": text,
        "parent": canonical.parent().and_then(Path::to_str),
        "directories": names,
    }))
}

/// The names of the directories in `directory`, symbolic links to directories included, sorted.
fn directories_in(directory: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if let Ok(name) = entry.file_name().into_string()
            && !name.starts_with('.')
            && entry.path().is_dir()
        {
            names.push(name);
        }
    }
    names.sort_unstable();
    Ok(names)
}

fn missing(path: &Path) -> Error {
    Error::not_found(format!("there is no directory at {}", path.display()))
}

fn cannot_read(path: &Path, error: &io::Error) -> Error {
    Error::forbidden(format!("cannot read {}: {error}", path.display()))
}
