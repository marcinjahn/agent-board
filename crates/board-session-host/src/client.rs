//! How a client command reaches a session host: one runtime, one handshake and one mapping of
//! everything that can go wrong on the way.

use std::io;
use std::time::Duration;

use tokio::net::UnixStream;
use tokio::runtime::Builder;

use crate::protocol::{self, Hello, ProtocolError, Role, SUPPORTED_VERSIONS};
use crate::socket_dir::{SessionName, SocketDirectory};

/// How long the session host has to answer the handshake of [`connect`].
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// A connection to a session host whose handshake is done.
#[derive(Debug)]
pub struct Connection {
    pub stream: UnixStream,
    /// The protocol version both sides speak.
    pub version: u16,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("there is no session named {0}")]
    NoSuchSession(SessionName),
    #[error("nothing answers on the control socket of session {0}")]
    NotAnswering(SessionName),
    #[error(
        "session {name} was started by an agent-board that speaks protocol version(s) \
         {theirs:?}, and this one speaks {ours:?}; it keeps running, but this agent-board \
         cannot reach it",
        ours = SUPPORTED_VERSIONS
    )]
    Incompatible { name: SessionName, theirs: Vec<u16> },
    #[error("the session host did not answer in time")]
    Timeout,
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    #[error("cannot start: {0}")]
    Runtime(io::Error),
    #[error("cannot reach session {name}: {source}")]
    Io {
        name: SessionName,
        source: io::Error,
    },
}

/// Runs `future` to completion on a runtime of its own, which is shut down without waiting for
/// blocking tasks: a thread reading the terminal's input cannot be woken, and must not hold the
/// process up.
///
/// # Errors
///
/// Returns [`ClientError::Runtime`] when the runtime cannot be built, and what `future` returns.
pub fn run<T, E: From<ClientError>>(future: impl Future<Output = Result<T, E>>) -> Result<T, E> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| E::from(ClientError::Runtime(error)))?;
    let result = runtime.block_on(future);
    runtime.shutdown_background();
    result
}

/// Connects to session `name` and completes the handshake as `role`.
///
/// # Errors
///
/// Returns [`ClientError`] when there is no session of that name, nothing answers on its socket,
/// the session host does not answer the handshake in time, or speaks no protocol version this
/// build speaks.
pub async fn connect(
    dir: &SocketDirectory,
    name: &SessionName,
    role: Role,
) -> Result<Connection, ClientError> {
    connect_within(dir, name, role, HANDSHAKE_TIMEOUT).await
}

/// As [`connect`], with the session host given `handshake` to answer the handshake.
///
/// # Errors
///
/// As [`connect`].
pub async fn connect_within(
    dir: &SocketDirectory,
    name: &SessionName,
    role: Role,
    handshake: Duration,
) -> Result<Connection, ClientError> {
    let mut stream = dir
        .connect(name)
        .await
        .map_err(|error| connect_error(name, error))?;
    let opened = tokio::time::timeout(handshake, protocol::open(&mut stream, &Hello::new(role)))
        .await
        .map_err(|_| ClientError::Timeout)?
        .map_err(|error| match error {
            ProtocolError::NoCommonVersion { theirs, .. } => ClientError::Incompatible {
                name: name.clone(),
                theirs,
            },
            error => ClientError::Protocol(error),
        })?;
    Ok(Connection {
        stream,
        version: opened.version,
    })
}

fn connect_error(name: &SessionName, error: io::Error) -> ClientError {
    match error.kind() {
        io::ErrorKind::NotFound => ClientError::NoSuchSession(name.clone()),
        io::ErrorKind::ConnectionRefused => ClientError::NotAnswering(name.clone()),
        _ => ClientError::Io {
            name: name.clone(),
            source: error,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener as StdUnixListener;

    use tokio::net::UnixListener;

    use super::*;
    use crate::protocol::Message;
    use crate::socket_dir::RUNTIME_DIR_VARIABLE;

    struct Fixture {
        _runtime_dir: tempfile::TempDir,
        socket_dir: SocketDirectory,
        name: SessionName,
    }

    fn fixture() -> Fixture {
        let runtime_dir = tempfile::tempdir().unwrap();
        let root = runtime_dir.path().as_os_str().to_owned();
        let socket_dir = SocketDirectory::from_lookup(
            |variable| (variable == RUNTIME_DIR_VARIABLE).then(|| root.clone()),
            None,
        )
        .unwrap();
        socket_dir.ensure().unwrap();
        Fixture {
            _runtime_dir: runtime_dir,
            socket_dir,
            name: "work".parse().unwrap(),
        }
    }

    fn connect_in(fixture: &Fixture, role: Role) -> Result<Connection, ClientError> {
        run(connect(&fixture.socket_dir, &fixture.name, role))
    }

    #[test]
    fn a_connection_completes_the_handshake_as_the_role_asked_for() {
        let fixture = fixture();
        let listener =
            std::os::unix::net::UnixListener::bind(fixture.socket_dir.socket_path(&fixture.name))
                .unwrap();
        listener.set_nonblocking(true).unwrap();

        let (connection, announced) = run(async {
            let listener = UnixListener::from_std(listener).unwrap();
            let host = async {
                let (mut stream, _) = listener.accept().await.unwrap();
                let opened = protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                    .await
                    .unwrap();
                opened.peer.role
            };
            let (connection, announced) = tokio::join!(
                connect(&fixture.socket_dir, &fixture.name, Role::Listing),
                host
            );
            Ok::<_, ClientError>((connection.unwrap(), announced))
        })
        .unwrap();

        assert_eq!(announced, Role::Listing);
        assert_eq!(connection.version, 1);
    }

    #[test]
    fn a_missing_socket_is_no_such_session() {
        let fixture = fixture();

        let result = connect_in(&fixture, Role::Listing);

        assert!(matches!(
            result,
            Err(ClientError::NoSuchSession(name)) if name == fixture.name
        ));
    }

    #[test]
    fn a_socket_file_nobody_listens_on_is_not_answering() {
        let fixture = fixture();
        drop(StdUnixListener::bind(fixture.socket_dir.socket_path(&fixture.name)).unwrap());

        let result = connect_in(&fixture, Role::Listing);

        assert!(matches!(
            result,
            Err(ClientError::NotAnswering(name)) if name == fixture.name
        ));
    }

    #[test]
    fn a_connection_failure_of_another_kind_names_the_session_and_the_cause() {
        let name: SessionName = "work".parse().unwrap();

        let error = connect_error(&name, io::ErrorKind::PermissionDenied.into());

        assert_eq!(
            error.to_string(),
            "cannot reach session work: permission denied"
        );
    }

    #[test]
    fn a_session_host_of_another_version_is_incompatible_and_its_versions_are_reported() {
        let fixture = fixture();
        let listener =
            std::os::unix::net::UnixListener::bind(fixture.socket_dir.socket_path(&fixture.name))
                .unwrap();
        listener.set_nonblocking(true).unwrap();

        let result = run(async {
            let listener = UnixListener::from_std(listener).unwrap();
            let old_host = Hello {
                versions: vec![0],
                role: Role::SessionHost,
            };
            let host = async {
                let (mut stream, _) = listener.accept().await.unwrap();
                let _ = protocol::accept(&mut stream, &old_host).await;
            };
            let (result, ()) = tokio::join!(
                connect(&fixture.socket_dir, &fixture.name, Role::Listing),
                host
            );
            Ok::<_, ClientError>(result)
        })
        .unwrap();

        let error = result.unwrap_err();
        assert!(matches!(
            &error,
            ClientError::Incompatible { name, theirs } if *name == fixture.name && theirs == &[0]
        ));
        assert_eq!(
            error.to_string(),
            "session work was started by an agent-board that speaks protocol version(s) [0], \
             and this one speaks [1]; it keeps running, but this agent-board cannot reach it"
        );
    }

    #[test]
    fn a_session_host_that_does_not_start_with_a_hello_is_a_protocol_error() {
        let fixture = fixture();
        let listener =
            std::os::unix::net::UnixListener::bind(fixture.socket_dir.socket_path(&fixture.name))
                .unwrap();
        listener.set_nonblocking(true).unwrap();

        let result = run(async {
            let listener = UnixListener::from_std(listener).unwrap();
            let host = async {
                let (mut stream, _) = listener.accept().await.unwrap();
                let _ = protocol::read_message(&mut stream).await;
                protocol::write_message(&mut stream, &Message::Output(b"x".to_vec()))
                    .await
                    .unwrap();
            };
            let (result, ()) = tokio::join!(
                connect(&fixture.socket_dir, &fixture.name, Role::Listing),
                host
            );
            Ok::<_, ClientError>(result)
        })
        .unwrap();

        assert!(matches!(
            result,
            Err(ClientError::Protocol(ProtocolError::NoHello))
        ));
    }

    #[test]
    fn the_runtime_runs_the_future_and_returns_its_result() {
        let result: Result<u8, ClientError> = run(async { Ok(7) });

        assert_eq!(result.unwrap(), 7);
    }
}
