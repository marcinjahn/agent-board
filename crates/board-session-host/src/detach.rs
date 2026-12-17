//! Asking one session to let go of its desktop viewers.

use std::time::Duration;

use tokio::net::UnixStream;

use crate::client::{self, ClientError};
use crate::protocol::{self, Message, Role};
use crate::socket_dir::{SessionName, SocketDirectory};

/// How long the session host has to answer, from connecting to its reply to the request.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum DetachError {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error(
        "the session host closed the connection without saying it let go of the viewers; it may \
         have refused, or the session may have ended"
    )]
    NoReply,
}

/// Asks session `name` to let go of every desktop viewer, and returns how many it let go.
///
/// A socket nothing owns any more is removed, and the session reported as not existing.
///
/// # Errors
///
/// Returns [`DetachError`] when the session cannot be reached, closes without answering, or does
/// not answer in time.
pub fn detach(dir: &SocketDirectory, name: &SessionName) -> Result<u32, DetachError> {
    client::run(async {
        tokio::time::timeout(REPLY_TIMEOUT, request(dir, name))
            .await
            .map_err(|_| ClientError::Timeout)?
    })
}

async fn request(dir: &SocketDirectory, name: &SessionName) -> Result<u32, DetachError> {
    let mut stream = connect(dir, name).await?;
    wait_for(&mut stream, |message| {
        matches!(message, Message::SessionInfo(_)).then_some(())
    })
    .await?;
    protocol::write_message(&mut stream, &Message::Detach)
        .await
        .map_err(ClientError::from)?;
    wait_for(&mut stream, |message| match message {
        Message::Detached { desktop_viewers } => Some(desktop_viewers),
        _ => None,
    })
    .await
}

async fn connect(dir: &SocketDirectory, name: &SessionName) -> Result<UnixStream, DetachError> {
    match client::connect(dir, name, Role::Detach).await {
        Ok(connection) => Ok(connection.stream),
        Err(ClientError::NotAnswering(_)) => {
            let leftover = dir
                .remove_if_leftover(name)
                .map_err(|source| ClientError::Io {
                    name: name.clone(),
                    source,
                })?;
            Err(if leftover {
                ClientError::NoSuchSession(name.clone())
            } else {
                ClientError::NotAnswering(name.clone())
            }
            .into())
        }
        Err(error) => Err(error.into()),
    }
}

/// Reads until a message that `pick` accepts arrives; other messages are skipped.
async fn wait_for<T>(
    stream: &mut UnixStream,
    pick: impl Fn(Message) -> Option<T>,
) -> Result<T, DetachError> {
    loop {
        let message = protocol::read_message(stream)
            .await
            .map_err(ClientError::from)?
            .ok_or(DetachError::NoReply)?;
        if let Some(picked) = pick(message) {
            return Ok(picked);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Fixture, name, session_host_hello, session_info};

    fn detaching_host(
        fixture: &Fixture,
        session: &SessionName,
        let_go: u32,
    ) -> std::thread::JoinHandle<()> {
        let info = session_info(session);
        Fixture::serve(
            fixture.bind(session),
            session_host_hello(),
            move |mut stream| async move {
                protocol::write_message(&mut stream, &Message::SessionInfo(info))
                    .await
                    .unwrap();
                let request = protocol::read_message(&mut stream).await.unwrap();
                assert_eq!(request, Some(Message::Detach));
                protocol::write_message(
                    &mut stream,
                    &Message::Detached {
                        desktop_viewers: let_go,
                    },
                )
                .await
                .unwrap();
            },
        )
    }

    #[test]
    fn detaching_returns_how_many_desktop_viewers_were_let_go() {
        let fixture = Fixture::new();
        let api = name("api");
        let host = detaching_host(&fixture, &api, 2);

        let count = detach(&fixture.dir, &api).unwrap();

        host.join().unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn a_session_that_does_not_exist_is_no_such_session() {
        let fixture = Fixture::new();
        let missing = name("missing");

        let result = detach(&fixture.dir, &missing);

        assert!(matches!(
            result,
            Err(DetachError::Client(ClientError::NoSuchSession(session))) if session == missing
        ));
    }

    #[test]
    fn a_leftover_socket_is_removed_and_the_session_does_not_exist() {
        let fixture = Fixture::new();
        let gone = name("gone");
        fixture.leave_socket(&gone);

        let result = detach(&fixture.dir, &gone);

        assert!(matches!(
            result,
            Err(DetachError::Client(ClientError::NoSuchSession(session))) if session == gone
        ));
        assert!(!fixture.dir.socket_path(&gone).exists());
    }

    #[test]
    fn a_socket_whose_name_is_claimed_is_kept_and_not_answering() {
        let fixture = Fixture::new();
        let starting = name("starting");
        fixture.leave_socket(&starting);
        let _claim = fixture.dir.claim(&starting).unwrap();

        let result = detach(&fixture.dir, &starting);

        assert!(matches!(
            result,
            Err(DetachError::Client(ClientError::NotAnswering(session))) if session == starting
        ));
        assert!(fixture.dir.socket_path(&starting).exists());
    }

    #[test]
    fn a_session_host_that_closes_without_answering_is_no_reply() {
        let fixture = Fixture::new();
        let api = name("api");
        let info = session_info(&api);
        let host = Fixture::serve(
            fixture.bind(&api),
            session_host_hello(),
            |mut stream| async move {
                protocol::write_message(&mut stream, &Message::SessionInfo(info))
                    .await
                    .unwrap();
                let _ = protocol::read_message(&mut stream).await;
            },
        );

        let result = detach(&fixture.dir, &api);

        host.join().unwrap();
        assert!(matches!(result, Err(DetachError::NoReply)));
    }
}
