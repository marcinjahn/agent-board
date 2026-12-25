//! Binding the control socket, and the file it leaves behind.

use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net;
use std::path::PathBuf;

use tokio::net::UnixListener;

use super::LaunchError;
use crate::socket_dir::{ClaimError, NameClaim, SessionName, SessionNaming, SocketDirectory};

const SOCKET_MODE: u32 = 0o600;

/// The control socket's file and the claim on the session's name, given up when this is dropped:
/// the socket is removed, then the lock file.
#[derive(Debug)]
pub(super) struct SocketFile {
    path: PathBuf,
    claim: Option<NameClaim>,
}

impl Drop for SocketFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if let Some(claim) = self.claim.take() {
            let _ = claim.release();
        }
    }
}

/// A bound control socket and the name its session was given.
pub(super) struct Bound {
    pub(super) file: SocketFile,
    pub(super) listener: UnixListener,
    pub(super) name: SessionName,
}

/// Claims a name for the session, by the first of `naming`'s candidates that is free, and binds
/// its control socket. With the name claimed, a socket file already there is a leftover and is
/// replaced.
pub(super) fn bind(
    directory: &SocketDirectory,
    naming: &SessionNaming,
) -> Result<Bound, LaunchError> {
    directory
        .ensure()
        .map_err(|source| LaunchError::SocketDirectory {
            path: directory.path().to_owned(),
            source,
        })?;
    let (claim, name) = claim_name(directory, naming)?;
    let path = directory.socket_path(&name);
    let socket_error = |source| LaunchError::Socket {
        path: path.clone(),
        source,
    };

    let file = SocketFile {
        path: path.clone(),
        claim: Some(claim),
    };
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(socket_error(error)),
        _ => {}
    }
    let listener = net::UnixListener::bind(&path).map_err(socket_error)?;

    fs::set_permissions(&path, Permissions::from_mode(SOCKET_MODE)).map_err(socket_error)?;
    listener.set_nonblocking(true).map_err(socket_error)?;
    let listener = UnixListener::from_std(listener).map_err(socket_error)?;
    Ok(Bound {
        file,
        listener,
        name,
    })
}

fn claim_name(
    directory: &SocketDirectory,
    naming: &SessionNaming,
) -> Result<(NameClaim, SessionName), LaunchError> {
    for name in naming.candidates() {
        // A given name is waited for like any claim; a derived one has successors to fall back to.
        let claimed = match naming {
            SessionNaming::Given(_) => directory.claim(&name),
            SessionNaming::FromDirectory(_) => directory.claim_without_waiting(&name),
        };
        match claimed {
            Ok(claim) => return Ok((claim, name)),
            Err(ClaimError::Taken(_)) => {}
            Err(ClaimError::Io { path, source }) => {
                return Err(LaunchError::Socket { path, source });
            }
        }
    }
    Err(match naming {
        SessionNaming::Given(name) => LaunchError::NameInUse(name.clone()),
        SessionNaming::FromDirectory(_) => LaunchError::NoFreeName,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;

    use super::*;
    use crate::socket_dir::RUNTIME_DIR_VARIABLE;

    fn directory_in(runtime: &Path) -> SocketDirectory {
        SocketDirectory::from_lookup(
            |variable| (variable == RUNTIME_DIR_VARIABLE).then(|| OsString::from(runtime)),
            None,
        )
        .unwrap()
    }

    fn name() -> SessionName {
        "work".parse().unwrap()
    }

    fn given() -> SessionNaming {
        SessionNaming::Given(name())
    }

    fn from_directory() -> SessionNaming {
        SessionNaming::from_directory(Path::new("/projects/work"))
    }

    #[tokio::test]
    async fn the_socket_is_private_to_the_user_and_removed_on_drop() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let path = directory.socket_path(&name());

        let Bound {
            file,
            listener: _listener,
            ..
        } = bind(&directory, &given()).unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(directory.lock_path(&name()).exists());
        drop(file);
        assert!(!path.exists());
        assert!(!directory.lock_path(&name()).exists());
    }

    #[tokio::test]
    async fn a_leftover_socket_file_is_replaced() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        directory.ensure().unwrap();
        drop(net::UnixListener::bind(directory.socket_path(&name())).unwrap());

        let bound = bind(&directory, &given());

        let Bound {
            file: _file,
            listener,
            ..
        } = bound.unwrap();
        let connecting = tokio::net::UnixStream::connect(directory.socket_path(&name()));
        let (connected, accepted) = tokio::join!(connecting, listener.accept());
        connected.unwrap();
        accepted.unwrap();
    }

    #[tokio::test]
    async fn a_name_a_session_holds_is_in_use() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let _first = bind(&directory, &given()).unwrap();

        let second = bind(&directory, &given());

        assert!(matches!(second, Err(LaunchError::NameInUse(taken)) if taken == name()));
        assert!(directory.socket_path(&name()).exists());
    }

    #[tokio::test]
    async fn a_claimed_name_is_in_use_before_anything_listens_on_it() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        directory.ensure().unwrap();
        let _claim = directory.claim(&name()).unwrap();

        let bound = bind(&directory, &given());

        assert!(matches!(bound, Err(LaunchError::NameInUse(taken)) if taken == name()));
        assert!(!directory.socket_path(&name()).exists());
    }

    #[tokio::test]
    async fn a_socket_nothing_answers_on_does_not_make_a_free_name_in_use() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        directory.ensure().unwrap();
        // The leftover of a session host that was killed: no claim on its name, a socket that
        // refuses connections.
        drop(net::UnixListener::bind(directory.socket_path(&name())).unwrap());

        let bound = bind(&directory, &given());

        assert!(bound.is_ok());
    }

    #[tokio::test]
    async fn a_failed_bind_gives_the_claim_up() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        directory.ensure().unwrap();
        // A directory under the socket's name cannot be replaced by a socket.
        fs::create_dir(directory.socket_path(&name())).unwrap();

        let bound = bind(&directory, &given());

        assert!(matches!(bound, Err(LaunchError::Socket { .. })));
        assert!(!directory.lock_path(&name()).exists());
    }

    #[tokio::test]
    async fn a_missing_runtime_directory_is_a_socket_directory_error() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(&runtime.path().join("missing"));

        let bound = bind(&directory, &given());

        assert!(matches!(
            bound,
            Err(LaunchError::SocketDirectory { source, .. })
                if source.kind() == io::ErrorKind::NotFound
        ));
    }

    #[tokio::test]
    async fn a_given_name_is_the_name_the_session_is_bound_under() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());

        let bound = bind(&directory, &given()).unwrap();

        assert_eq!(bound.name, name());
    }

    #[tokio::test]
    async fn a_name_from_a_directory_is_suffixed_while_it_is_taken() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());

        let first = bind(&directory, &from_directory()).unwrap();
        let second = bind(&directory, &from_directory()).unwrap();
        let third = bind(&directory, &from_directory()).unwrap();

        let names: Vec<_> = [&first, &second, &third]
            .map(|bound| bound.name.to_string())
            .into();
        assert_eq!(names, ["work", "work-2", "work-3"]);
        for bound in [&first, &second, &third] {
            assert!(directory.socket_path(&bound.name).exists());
        }
    }

    #[tokio::test]
    async fn a_name_from_a_directory_reuses_the_first_one_that_was_given_up() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        let first = bind(&directory, &from_directory()).unwrap();
        let _second = bind(&directory, &from_directory()).unwrap();
        drop(first);

        let third = bind(&directory, &from_directory()).unwrap();

        assert_eq!(third.name.as_str(), "work");
    }

    #[tokio::test]
    async fn a_name_from_a_directory_fails_when_no_suffix_is_free() {
        let runtime = tempfile::tempdir().unwrap();
        let directory = directory_in(runtime.path());
        directory.ensure().unwrap();
        let claims: Vec<_> = from_directory()
            .candidates()
            .map(|name| directory.claim_without_waiting(&name).unwrap())
            .collect();

        let bound = bind(&directory, &from_directory());

        assert_eq!(claims.len(), 999);
        assert!(matches!(bound, Err(LaunchError::NoFreeName)));
    }
}
