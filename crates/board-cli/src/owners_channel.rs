//! The owner's channel: a Unix socket over which the server takes what the port does not answer.
//!
//! It is only open to processes with the user's id. A session on the host has that id too, so
//! what comes over it is not known to come from the owner.

use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use axum::serve::Listener;
use board_session_host::socket_dir::SocketDirectory;
use tokio::net::unix::SocketAddr;
use tokio::net::{UnixListener, UnixStream};

const SOCKET_MODE: u32 = 0o600;

#[derive(Debug, thiserror::Error)]
pub enum OwnersChannelError {
    #[error("another board server answers on the owner's channel {}", path.display())]
    Answered { path: PathBuf },
    #[error("cannot open the owner's channel {}: {source}", path.display())]
    Open { path: PathBuf, source: io::Error },
}

/// Accepts the connections of this user's processes. Its socket file goes when it is dropped.
#[derive(Debug)]
pub(crate) struct OwnersChannelListener {
    listener: UnixListener,
    path: PathBuf,
    uid: u32,
}

impl OwnersChannelListener {
    /// Opens the channel of the server on `port`, which has bound that port already. A socket
    /// that a dead server left is replaced.
    pub(crate) async fn open(
        directory: &SocketDirectory,
        port: u16,
    ) -> Result<Self, OwnersChannelError> {
        let path = directory.owners_channel_path(port);
        match listen(directory, &path).await {
            Ok(Some(listener)) => Ok(Self {
                listener,
                path,
                uid: rustix::process::getuid().as_raw(),
            }),
            Ok(None) => Err(OwnersChannelError::Answered { path }),
            Err(source) => Err(OwnersChannelError::Open { path, source }),
        }
    }
}

/// Listens at `path` in `directory`, or gives `None` when something does already.
async fn listen(directory: &SocketDirectory, path: &Path) -> io::Result<Option<UnixListener>> {
    directory.ensure()?;
    if answers(path).await? {
        return Ok(None);
    }
    bind(directory.path(), path).map(Some)
}

/// Whether something listens on the socket at `path`.
async fn answers(path: &Path) -> io::Result<bool> {
    match UnixStream::connect(path).await {
        Ok(_) => Ok(true),
        Err(error) => match error.kind() {
            // Its queue of connections is full.
            io::ErrorKind::WouldBlock => Ok(true),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => Ok(false),
            _ => Err(error),
        },
    }
}

/// Listens at `path`, in place of what is there. The socket gets its mode under a temporary name,
/// as binding creates it with the mode the umask leaves.
fn bind(directory: &Path, path: &Path) -> io::Result<UnixListener> {
    let socket = tempfile::Builder::new()
        .prefix(".owner-")
        .make_in(directory, |path| UnixListener::bind(path))?;
    fs::set_permissions(socket.path(), Permissions::from_mode(SOCKET_MODE))?;
    socket.persist(path).map_err(|error| error.error)
}

impl Listener for OwnersChannelListener {
    type Io = UnixStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (connection, peer) = Listener::accept(&mut self.listener).await;
            if connection
                .peer_cred()
                .is_ok_and(|credentials| credentials.uid() == self.uid)
            {
                return (connection, peer);
            }
            tracing::debug!("closed a connection of another user to the owner's channel");
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

impl Drop for OwnersChannelListener {
    /// Runs before the socket itself is closed, so the file is still this server's: no other one
    /// replaces a socket that answers.
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.path) {
            tracing::warn!("cannot remove {}: {error}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::unix::net::{UnixListener as StdListener, UnixStream as StdStream};
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;

    const PORT: u16 = 7000;

    fn directory_in(runtime: &TempDir) -> SocketDirectory {
        SocketDirectory::new(runtime.path().join("agent-board"))
    }

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn names_in(directory: &SocketDirectory) -> Vec<String> {
        fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[tokio::test]
    async fn only_the_user_can_reach_the_socket_and_dropping_it_removes_the_file() {
        let runtime = TempDir::new().unwrap();
        let directory = directory_in(&runtime);

        let channel = OwnersChannelListener::open(&directory, PORT).await.unwrap();

        assert_eq!(mode_of(directory.path()), 0o700);
        assert_eq!(mode_of(&directory.owners_channel_path(PORT)), 0o600);
        assert_eq!(names_in(&directory), ["owner-7000.channel"]);
        drop(channel);
        assert_eq!(names_in(&directory), Vec::<String>::new());
    }

    #[tokio::test]
    async fn what_a_dead_server_left_is_replaced() {
        let runtime = TempDir::new().unwrap();
        let directory = directory_in(&runtime);
        directory.ensure().unwrap();
        let path = directory.owners_channel_path(PORT);
        drop(StdListener::bind(&path).unwrap());
        assert!(path.exists());

        let mut channel = OwnersChannelListener::open(&directory, PORT).await.unwrap();

        let _client = StdStream::connect(&path).unwrap();
        channel.accept().await;
        assert_eq!(names_in(&directory), ["owner-7000.channel"]);
    }

    #[tokio::test]
    async fn one_that_answers_is_left_as_it_is() {
        let runtime = TempDir::new().unwrap();
        let directory = directory_in(&runtime);
        let mut first = OwnersChannelListener::open(&directory, PORT).await.unwrap();
        let path = directory.owners_channel_path(PORT);

        let second = OwnersChannelListener::open(&directory, PORT).await;

        assert_eq!(
            second.unwrap_err().to_string(),
            format!(
                "another board server answers on the owner's channel {}",
                path.display()
            )
        );
        // The connection of the second start's check comes first.
        first.accept().await;
        let _client = StdStream::connect(&path).unwrap();
        first.accept().await;
    }

    #[tokio::test]
    async fn a_directory_that_cannot_be_made_is_an_error() {
        let runtime = TempDir::new().unwrap();
        let directory = SocketDirectory::new(runtime.path().join("missing/agent-board"));

        let error = OwnersChannelListener::open(&directory, PORT)
            .await
            .unwrap_err()
            .to_string();

        let path = directory.owners_channel_path(PORT);
        let prefix = format!("cannot open the owner's channel {}: ", path.display());
        assert!(error.starts_with(&prefix), "{error}");
    }

    #[tokio::test]
    async fn the_connection_of_another_user_is_closed_without_an_answer() {
        let runtime = TempDir::new().unwrap();
        let directory = directory_in(&runtime);
        let mut channel = OwnersChannelListener::open(&directory, PORT).await.unwrap();
        channel.uid = channel.uid.wrapping_add(1);
        let mut client = StdStream::connect(directory.owners_channel_path(PORT)).unwrap();

        let accepted = tokio::time::timeout(Duration::from_millis(200), channel.accept()).await;

        assert!(accepted.is_err());
        let mut answer = Vec::new();
        client.read_to_end(&mut answer).unwrap();
        assert_eq!(answer, Vec::<u8>::new());
    }
}
