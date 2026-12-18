//! The container of a cage session, and the `podman` that removes it.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const PROGRAM: &str = "podman";
const ANY_EXECUTE_BIT: u32 = 0o111;

/// How `podman` is run: the caller finds it; ending never reads the environment for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Podman {
    program: PathBuf,
}

impl Podman {
    /// The first executable `podman` in the directories of `search_path` (a `PATH` value), if any.
    #[must_use]
    pub fn find(search_path: Option<&OsStr>) -> Option<Self> {
        std::env::split_paths(search_path?)
            .map(|directory| directory.join(PROGRAM))
            .find(|candidate| is_executable_file(candidate))
            .map(Self::at)
    }

    /// `podman` at this path.
    #[must_use]
    pub fn at(program: PathBuf) -> Self {
        Self { program }
    }

    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }
}

fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| {
        metadata.is_file() && metadata.permissions().mode() & ANY_EXECUTE_BIT != 0
    })
}

/// Removes by force every container of the cage session whose wrapper is `wrapper_pid`.
#[expect(
    clippy::unused_async,
    reason = "removing a container runs podman, which is awaited"
)]
pub(super) async fn remove_containers(
    _podman: Option<&Podman>,
    _wrapper_pid: u32,
) -> Result<(), String> {
    Err("removing a cage session's container is not available in this build".to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;

    use super::*;

    fn write_program(directory: &Path, mode: u32) -> PathBuf {
        let path = directory.join(PROGRAM);
        fs::write(&path, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
        path
    }

    #[test]
    fn podman_is_found_in_a_later_directory_of_the_search_path() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let program = write_program(second.path(), 0o755);
        let search_path = std::env::join_paths([first.path(), second.path()]).unwrap();

        let podman = Podman::find(Some(&search_path));

        assert_eq!(podman, Some(Podman::at(program)));
    }

    #[test]
    fn a_podman_that_is_not_executable_is_not_found() {
        let directory = tempfile::tempdir().unwrap();
        write_program(directory.path(), 0o644);

        assert_eq!(Podman::find(Some(directory.path().as_os_str())), None);
    }

    #[test]
    fn a_missing_podman_is_not_found() {
        let directory = tempfile::tempdir().unwrap();

        assert_eq!(Podman::find(Some(directory.path().as_os_str())), None);
    }

    #[test]
    fn without_a_search_path_podman_is_not_found() {
        assert_eq!(Podman::find(None), None);
    }
}
