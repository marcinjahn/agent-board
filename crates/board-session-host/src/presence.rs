//! Which session hosts are there, told without changing anything in the control socket directory,
//! unlike [`crate::list::list`], which removes leftovers.

use std::collections::BTreeSet;
use std::io;

use futures_util::future::join_all;

use crate::list::SESSION_TIMEOUT;
use crate::socket_dir::{HostFileKind, SessionName, SocketDirectory};

/// The names of the session hosts that are there, sorted: those whose name is claimed, whether or
/// not they answer, and those whose socket takes a connection or fails it in any way but "refused"
/// or "not found". What cannot be told counts as there. A missing directory holds none.
///
/// # Errors
///
/// Returns the I/O error when the directory cannot be read.
pub async fn session_hosts(dir: &SocketDirectory) -> io::Result<Vec<SessionName>> {
    let names: BTreeSet<_> = dir
        .named_entries()?
        .into_iter()
        .filter(|(_, kind, _)| matches!(kind, HostFileKind::Socket | HostFileKind::Lock))
        .map(|(name, ..)| name)
        .collect();
    let there = join_all(
        names
            .into_iter()
            .map(|name| async move { is_there(dir, &name).await.then_some(name) }),
    )
    .await;
    Ok(there.into_iter().flatten().collect())
}

/// Which of the names that `asked` picks are claimed, without connecting to anything. A claim that
/// cannot be probed counts as held. A missing directory holds none.
///
/// # Errors
///
/// Returns the I/O error when the directory cannot be read.
pub fn claimed_names(
    dir: &SocketDirectory,
    asked: impl Fn(&SessionName) -> bool,
) -> io::Result<BTreeSet<SessionName>> {
    Ok(dir
        .named_entries()?
        .into_iter()
        .filter(|(name, kind, _)| *kind == HostFileKind::Lock && asked(name))
        .map(|(name, ..)| name)
        .filter(|name| dir.is_claimed(name).unwrap_or(true))
        .collect())
}

async fn is_there(dir: &SocketDirectory, name: &SessionName) -> bool {
    if dir.is_claimed(name).unwrap_or(true) {
        return true;
    }
    match tokio::time::timeout(SESSION_TIMEOUT, dir.connect(name)).await {
        Ok(Err(error)) => !matches!(
            error.kind(),
            io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
        ),
        Ok(Ok(_)) | Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs::{self, File, Permissions};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    use std::path::Path;

    use super::*;
    use crate::protocol::Hello;
    use crate::test_support::{Fixture, name, session_host_hello};

    fn lock_file(fixture: &Fixture, session: &str) {
        File::create(fixture.dir.lock_path(&name(session))).unwrap();
    }

    #[tokio::test]
    async fn a_claimed_name_is_there_though_nothing_answers() {
        let fixture = Fixture::new();
        let _starting = fixture.dir.claim(&name("starting")).unwrap();
        let _deaf = fixture.dir.claim(&name("deaf")).unwrap();
        fixture.leave_socket(&name("deaf"));

        let there = session_hosts(&fixture.dir).await.unwrap();

        assert_eq!(there, [name("deaf"), name("starting")]);
    }

    #[tokio::test]
    async fn a_session_host_that_answers_is_there_whatever_version_it_speaks() {
        let fixture = Fixture::new();
        let old = Hello {
            versions: vec![0],
            ..session_host_hello()
        };
        let hosts = [("current", session_host_hello()), ("old", old)].map(|(session, hello)| {
            Fixture::serve(fixture.bind(&name(session)), hello, |_| async {})
        });

        let there = session_hosts(&fixture.dir).await.unwrap();

        for host in hosts {
            host.join().unwrap();
        }
        assert_eq!(there, [name("current"), name("old")]);
    }

    #[tokio::test]
    async fn a_socket_listening_without_a_lock_file_is_there() {
        let fixture = Fixture::new();
        let _listener = fixture.bind(&name("api"));

        let there = session_hosts(&fixture.dir).await.unwrap();

        assert_eq!(there, [name("api")]);
        assert!(!fixture.dir.lock_path(&name("api")).exists());
    }

    #[tokio::test]
    async fn what_a_gone_session_host_left_is_not_there() {
        let fixture = Fixture::new();
        fixture.leave_socket(&name("refused"));
        lock_file(&fixture, "refused");
        fixture.leave_socket(&name("socket-only"));
        lock_file(&fixture, "lock-only");
        fs::write(fixture.dir.error_path(&name("error-only")), b"{}").unwrap();

        let there = session_hosts(&fixture.dir).await.unwrap();

        assert_eq!(there, []);
    }

    #[tokio::test]
    async fn a_lock_file_that_is_a_symlink_cannot_be_told_and_counts_as_there() {
        let fixture = Fixture::new();
        let linked = name("linked");
        symlink(
            fixture.dir.path().join("nowhere"),
            fixture.dir.lock_path(&linked),
        )
        .unwrap();

        let there = session_hosts(&fixture.dir).await.unwrap();

        assert_eq!(there, [linked]);
        assert!(!fixture.dir.path().join("nowhere").exists());
    }

    #[test]
    fn the_claimed_names_are_those_asked_for_whose_lock_is_held_or_cannot_be_probed() {
        let fixture = Fixture::new();
        let _held = fixture.dir.claim(&name("held")).unwrap();
        let _other = fixture.dir.claim(&name("other")).unwrap();
        lock_file(&fixture, "free");
        let _listener = fixture.bind(&name("listening"));
        symlink("nowhere", fixture.dir.lock_path(&name("linked"))).unwrap();

        let claimed = claimed_names(&fixture.dir, |name| name.as_str() != "other").unwrap();

        assert_eq!(claimed, [name("held"), name("linked")].into());
    }

    #[tokio::test]
    async fn a_socket_that_is_a_symlink_is_there_only_when_it_leads_to_a_listener() {
        let fixture = Fixture::new();
        let _listener = fixture.bind(&name("api"));
        symlink(
            fixture.dir.socket_path(&name("api")),
            fixture.dir.socket_path(&name("alias")),
        )
        .unwrap();
        symlink(
            fixture.dir.path().join("nowhere"),
            fixture.dir.socket_path(&name("dangling")),
        )
        .unwrap();

        let there = session_hosts(&fixture.dir).await.unwrap();

        assert_eq!(there, [name("alias"), name("api")]);
    }

    #[tokio::test]
    async fn a_missing_directory_has_no_session_hosts() {
        let fixture = Fixture::new();
        fs::remove_dir(fixture.dir.path()).unwrap();

        assert_eq!(session_hosts(&fixture.dir).await.unwrap(), []);
    }

    #[tokio::test]
    async fn a_directory_that_cannot_be_read_is_an_error() {
        let fixture = Fixture::new();
        fixture.leave_socket(&name("api"));
        fs::set_permissions(fixture.dir.path(), Permissions::from_mode(0o000)).unwrap();

        let there = session_hosts(&fixture.dir).await;

        fs::set_permissions(fixture.dir.path(), Permissions::from_mode(0o700)).unwrap();
        assert_eq!(there.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    /// The name, inode, mode and times of the directory and of each entry.
    fn state_of(directory: &Path) -> Vec<(OsString, u64, u32, i64, i64, i64, i64)> {
        let mut paths: Vec<_> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        paths.push(directory.to_owned());
        paths.sort();
        paths
            .into_iter()
            .map(|path| {
                let metadata = fs::symlink_metadata(&path).unwrap();
                (
                    path.into_os_string(),
                    metadata.ino(),
                    metadata.mode(),
                    metadata.mtime(),
                    metadata.mtime_nsec(),
                    metadata.ctime(),
                    metadata.ctime_nsec(),
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn asking_who_is_there_leaves_no_trace() {
        let fixture = Fixture::new();
        let _held = fixture.dir.claim(&name("held")).unwrap();
        let _listener = fixture.bind(&name("listening"));
        fixture.leave_socket(&name("gone"));
        lock_file(&fixture, "gone");
        fixture.leave_socket(&name("unlocked"));
        fs::write(fixture.dir.error_path(&name("failed")), b"{}").unwrap();
        symlink(
            fixture.dir.path().join("nowhere"),
            fixture.dir.lock_path(&name("linked")),
        )
        .unwrap();
        let before = state_of(fixture.dir.path());
        // Long enough for a change to show in the file times.
        std::thread::sleep(std::time::Duration::from_millis(20));

        for session in ["held", "gone", "unlocked", "absent"] {
            fixture.dir.is_claimed(&name(session)).unwrap();
        }
        session_hosts(&fixture.dir).await.unwrap();
        fixture.dir.files().unwrap();

        assert_eq!(state_of(fixture.dir.path()), before);
    }
}
