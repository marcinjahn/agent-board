//! Changing a running session's size from outside it.

use std::io;
use std::time::Duration;

use tokio::runtime::Builder;

use crate::Size;
use crate::protocol::{self, Hello, Message, ProtocolError, Role, SizeChange};
use crate::socket_dir::{ConnectFailure, SessionName, SocketDirectory};

/// How long the session host has to answer the handshake and, after it, the resize.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// Asks the session host for a size change and returns the session size after it.
///
/// # Errors
///
/// Returns [`ResizeError`] when the session cannot be reached, does not answer in time, or closes
/// without replying with a size.
pub fn resize(
    socket_dir: &SocketDirectory,
    name: &SessionName,
    change: SizeChange,
) -> Result<Size, ResizeError> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|source| ResizeError::Connect {
            name: name.clone(),
            source,
        })?;
    let result = runtime.block_on(request(socket_dir, name, change));
    runtime.shutdown_background();
    result
}

async fn request(
    socket_dir: &SocketDirectory,
    name: &SessionName,
    change: SizeChange,
) -> Result<Size, ResizeError> {
    let mut stream = socket_dir
        .connect(name)
        .await
        .map_err(|failure| connect_error(name, failure))?;
    tokio::time::timeout(
        REPLY_TIMEOUT,
        protocol::open(&mut stream, &Hello::new(Role::Resize)),
    )
    .await
    .map_err(|_| ResizeError::Timeout)??;

    protocol::write_message(&mut stream, &Message::Resize(change)).await?;
    let reply = tokio::time::timeout(REPLY_TIMEOUT, protocol::read_message(&mut stream))
        .await
        .map_err(|_| ResizeError::Timeout)??;
    match reply {
        Some(Message::Size(size)) => Ok(size),
        _ => Err(ResizeError::NoReply),
    }
}

fn connect_error(name: &SessionName, failure: ConnectFailure) -> ResizeError {
    match failure {
        ConnectFailure::NoSuchSession => ResizeError::NoSuchSession(name.clone()),
        ConnectFailure::NotAnswering => ResizeError::NotAnswering(name.clone()),
        ConnectFailure::Other(source) => ResizeError::Connect {
            name: name.clone(),
            source,
        },
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ResizeError {
    #[error("there is no session named {0}")]
    NoSuchSession(SessionName),
    #[error("nothing answers on the control socket of session {0}")]
    NotAnswering(SessionName),
    #[error("the session host did not answer in time")]
    Timeout,
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    /// The session host closed without replying with a size.
    #[error("the session host closed without replying with a size")]
    NoReply,
    #[error("cannot reach session {name}: {source}")]
    Connect {
        name: SessionName,
        source: io::Error,
    },
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener as StdUnixListener;

    use tokio::net::UnixListener;
    use tokio::runtime::Runtime;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::socket_dir::RUNTIME_DIR_VARIABLE;

    const SESSION_SIZE: Size = Size { cols: 52, rows: 40 };

    struct Fixture {
        _runtime_dir: tempfile::TempDir,
        socket_dir: SocketDirectory,
        name: SessionName,
    }

    fn fixture() -> Fixture {
        let runtime_dir = tempfile::tempdir().unwrap();
        let root = runtime_dir.path().as_os_str().to_owned();
        let socket_dir = SocketDirectory::from_lookup(|variable| {
            (variable == RUNTIME_DIR_VARIABLE).then(|| root.clone())
        })
        .unwrap();
        socket_dir.ensure().unwrap();
        Fixture {
            _runtime_dir: runtime_dir,
            socket_dir,
            name: "work".parse().unwrap(),
        }
    }

    /// Listens on the session's socket, completes the handshake, reads one message, answers with
    /// `reply` if there is one and closes. The handle yields the role the peer announced and the
    /// message it sent.
    fn fake_session_host(
        runtime: &Runtime,
        fixture: &Fixture,
        reply: Option<Message>,
    ) -> JoinHandle<(Role, Option<Message>)> {
        let _guard = runtime.enter();
        let listener = UnixListener::bind(fixture.socket_dir.socket_path(&fixture.name)).unwrap();
        runtime.spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let opened = protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                .await
                .unwrap();
            let received = protocol::read_message(&mut stream).await.unwrap();
            if let Some(reply) = reply {
                protocol::write_message(&mut stream, &reply).await.unwrap();
            }
            (opened.peer.role, received)
        })
    }

    #[test]
    fn a_resize_sends_the_change_and_returns_the_size_the_session_host_replies_with() {
        let fixture = fixture();
        let runtime = Runtime::new().unwrap();
        let host = fake_session_host(&runtime, &fixture, Some(Message::Size(SESSION_SIZE)));

        let size = resize(&fixture.socket_dir, &fixture.name, SizeChange::Phone).unwrap();

        assert_eq!(size, SESSION_SIZE);
        let (role, received) = runtime.block_on(host).unwrap();
        assert_eq!(role, Role::Resize);
        assert_eq!(received, Some(Message::Resize(SizeChange::Phone)));
    }

    #[test]
    fn a_session_host_that_closes_without_a_size_leaves_the_resize_without_a_reply() {
        let fixture = fixture();
        let runtime = Runtime::new().unwrap();
        let host = fake_session_host(&runtime, &fixture, None);

        let result = resize(&fixture.socket_dir, &fixture.name, SizeChange::Narrower);

        assert!(matches!(result, Err(ResizeError::NoReply)));
        runtime.block_on(host).unwrap();
    }

    #[test]
    fn a_session_host_that_replies_with_anything_but_a_size_leaves_the_resize_without_a_reply() {
        let fixture = fixture();
        let runtime = Runtime::new().unwrap();
        let host = fake_session_host(&runtime, &fixture, Some(Message::Exit { exit_code: 0 }));

        let result = resize(&fixture.socket_dir, &fixture.name, SizeChange::Restore);

        assert!(matches!(result, Err(ResizeError::NoReply)));
        runtime.block_on(host).unwrap();
    }

    #[test]
    fn a_missing_socket_is_no_such_session() {
        let fixture = fixture();

        let result = resize(&fixture.socket_dir, &fixture.name, SizeChange::Restore);

        assert!(matches!(
            result,
            Err(ResizeError::NoSuchSession(name)) if name == fixture.name
        ));
    }

    #[test]
    fn a_socket_file_nobody_listens_on_is_not_answering() {
        let fixture = fixture();
        drop(StdUnixListener::bind(fixture.socket_dir.socket_path(&fixture.name)).unwrap());

        let result = resize(&fixture.socket_dir, &fixture.name, SizeChange::Restore);

        assert!(matches!(
            result,
            Err(ResizeError::NotAnswering(name)) if name == fixture.name
        ));
    }

    #[test]
    fn a_connection_failure_of_another_kind_names_the_session_and_the_cause() {
        let name: SessionName = "work".parse().unwrap();

        let error = connect_error(
            &name,
            ConnectFailure::Other(io::ErrorKind::PermissionDenied.into()),
        );

        assert_eq!(
            error.to_string(),
            "cannot reach session work: permission denied"
        );
    }
}
