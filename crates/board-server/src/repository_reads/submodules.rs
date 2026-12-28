//! Which commit a submodule is at, without running `git` in it.

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use super::commits::ObjectId;
use super::files::{Found, RepositoryPath, Tree, read_up_to};

const MAX_LINK_BYTES: u64 = 1 << 16;
const MAX_REFS_BYTES: u64 = 16 << 20;

/// The commit of the submodule at `path` of `tree`, whose canonical path is `workspace`. `None`
/// when it is not checked out, or its git directory is neither in it nor in the canonical common
/// directory `common`.
pub(super) fn commit(
    tree: &Tree,
    workspace: &Path,
    common: &Path,
    path: &RepositoryPath,
) -> io::Result<Option<ObjectId>> {
    let place = Path::new(path.as_os_str()).join(".git");
    let git_directory = match tree.find(place.as_os_str()) {
        Ok(Found::Directory) => tree.below(place.as_os_str())?,
        Ok(Found::File { file, .. }) => {
            let content = read_up_to(file, MAX_LINK_BYTES)?.unwrap_or_default();
            let Some(named) = content.trim_ascii_end().strip_prefix(b"gitdir: ") else {
                return Ok(None);
            };
            let named = workspace
                .join(path.as_os_str())
                .join(OsStr::from_bytes(named));
            let named = without_dots(&named);
            let Ok(below) = named.strip_prefix(common) else {
                return Ok(None);
            };
            Tree::open(common)?.below(below.as_os_str())?
        }
        Ok(Found::Link(_)) | Err(_) => return Ok(None),
    };
    let Some(head) = git_directory.content("HEAD", MAX_LINK_BYTES)? else {
        return Ok(None);
    };
    let head = head.trim_ascii_end();
    let Some(name) = head.strip_prefix(b"ref: ") else {
        return Ok(ObjectId::from_bytes(head));
    };
    let Some(name) = RepositoryPath::new(name).filter(|name| name.as_bytes().starts_with(b"refs/"))
    else {
        return Ok(None);
    };
    let Ok(file) = std::str::from_utf8(name.as_bytes()) else {
        return Ok(None);
    };
    if let Some(id) = git_directory.content(file, MAX_LINK_BYTES)? {
        return Ok(ObjectId::from_bytes(id.trim_ascii_end()));
    }
    let packed = git_directory
        .content("packed-refs", MAX_REFS_BYTES)?
        .unwrap_or_default();
    Ok(packed.split(|byte| *byte == b'\n').find_map(|line| {
        let id = line.strip_suffix(name.as_bytes())?.strip_suffix(b" ")?;
        ObjectId::from_bytes(id)
    }))
}

/// Resolves `..` by the text alone. That is enough, as a path with a link in it is not opened.
fn without_dots(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            other => plain.push(other),
        }
    }
    plain
}
