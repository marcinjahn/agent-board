//! Listing the running sessions: what each one reports, or why it cannot be asked.

use std::io;
use std::time::Duration;

use futures_util::future::join_all;

use crate::client::{self, ClientError};
use crate::protocol::{self, Message, Role, SessionInfo};
use crate::socket_dir::{SessionName, SocketDirectory};

/// How long one session has to answer, from connecting to its session information.
pub(crate) const SESSION_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
pub enum ListError {
    #[error("cannot read the control socket directory: {0}")]
    Directory(#[from] io::Error),
    #[error(transparent)]
    Client(#[from] ClientError),
}

/// One session of the listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: SessionName,
    pub state: ListedState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListedState {
    Running(SessionInfo),
    /// The session host speaks none of the protocol versions this build speaks: a session started
    /// by an older or newer session-board. These are the versions it offers.
    Incompatible {
        versions: Vec<u16>,
    },
    /// The socket exists and its name is claimed, but nothing answered in time or the connection
    /// was refused.
    NotAnswering,
    /// It answered, but not the way a session host does; the reason is a short human message.
    Unreadable(String),
}

/// Asks every session of `dir` for its information, concurrently, and lists them in name order.
/// A socket nothing owns any more is removed and left out, and so is one that vanished meanwhile;
/// every other failure to talk to a session is that session's [`ListedState`].
///
/// It runs on the caller's Tokio runtime, so a server can list the sessions while serving requests;
/// synchronous callers run it with [`client::run`].
///
/// # Errors
///
/// Returns [`ListError::Directory`] when the directory cannot be read.
pub async fn list(dir: &SocketDirectory) -> Result<Vec<Listed>, ListError> {
    let names = dir.sessions()?;
    let listed = join_all(names.into_iter().map(|name| inspect(dir, name))).await;
    Ok(listed.into_iter().flatten().collect())
}

async fn inspect(dir: &SocketDirectory, name: SessionName) -> Option<Listed> {
    let state = match tokio::time::timeout(SESSION_TIMEOUT, ask(dir, &name)).await {
        Ok(Asked::State(state)) => state,
        Ok(Asked::Vanished) => return None,
        Ok(Asked::Refused) => {
            // A failed cleanup leaves the socket where it is, and nothing answers on it.
            if dir.remove_if_leftover(&name).unwrap_or(false) {
                return None;
            }
            ListedState::NotAnswering
        }
        Err(_) => ListedState::NotAnswering,
    };
    Some(Listed { name, state })
}

/// What asking one session came to.
enum Asked {
    State(ListedState),
    /// The socket was gone by the time it was connected to.
    Vanished,
    /// The connection was refused: a leftover, or a session host not yet listening.
    Refused,
}

async fn ask(dir: &SocketDirectory, name: &SessionName) -> Asked {
    let mut connection = match client::connect(dir, name, Role::Listing).await {
        Ok(connection) => connection,
        Err(error) => return connect_failed(error),
    };
    let state = match protocol::read_message(&mut connection.stream).await {
        Ok(Some(Message::SessionInfo(info))) => ListedState::Running(info),
        Ok(Some(Message::Refused { reason })) => {
            ListedState::Unreadable(format!("it refused the listing: {reason}"))
        }
        Ok(Some(_)) => ListedState::Unreadable(
            "it sent something other than the session information".to_owned(),
        ),
        Ok(None) => ListedState::Unreadable(
            "it closed the connection without sending the session information".to_owned(),
        ),
        Err(error) => ListedState::Unreadable(error.to_string()),
    };
    Asked::State(state)
}

fn connect_failed(error: ClientError) -> Asked {
    Asked::State(match error {
        ClientError::NoSuchSession(_) => return Asked::Vanished,
        ClientError::NotAnswering(_) => return Asked::Refused,
        ClientError::Timeout => ListedState::NotAnswering,
        ClientError::Incompatible { theirs, .. } => ListedState::Incompatible { versions: theirs },
        ClientError::Io { source, .. } => ListedState::Unreadable(source.to_string()),
        error @ (ClientError::Protocol(_) | ClientError::Runtime(_)) => {
            ListedState::Unreadable(error.to_string())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Hello;
    use crate::test_support::{Fixture, name, send_info, session_host_hello, session_info};

    #[tokio::test]
    async fn a_session_is_listed_with_its_information() {
        let fixture = Fixture::new();
        let api = name("api");
        let info = session_info(&api);
        let host = Fixture::serve(fixture.bind(&api), session_host_hello(), {
            let info = info.clone();
            |stream| send_info(stream, info)
        });

        let listed = list(&fixture.dir).await.unwrap();

        host.join().unwrap();
        assert_eq!(
            listed,
            [Listed {
                name: api,
                state: ListedState::Running(info)
            }]
        );
    }

    #[tokio::test]
    async fn sessions_are_listed_in_name_order() {
        let fixture = Fixture::new();
        let hosts: Vec<_> = ["web", "api", "docs"]
            .into_iter()
            .map(|session| {
                let session = name(session);
                let info = session_info(&session);
                Fixture::serve(fixture.bind(&session), session_host_hello(), |stream| {
                    send_info(stream, info)
                })
            })
            .collect();

        let listed = list(&fixture.dir).await.unwrap();

        for host in hosts {
            host.join().unwrap();
        }
        let names: Vec<_> = listed.iter().map(|listed| listed.name.as_str()).collect();
        assert_eq!(names, ["api", "docs", "web"]);
    }

    #[tokio::test]
    async fn a_session_host_of_another_version_is_incompatible_with_the_versions_it_offers() {
        let fixture = Fixture::new();
        let old = name("old");
        let hello = Hello {
            versions: vec![0],
            ..session_host_hello()
        };
        let host = Fixture::serve(fixture.bind(&old), hello, |_| async {});

        let listed = list(&fixture.dir).await.unwrap();

        host.join().unwrap();
        assert_eq!(
            listed,
            [Listed {
                name: old,
                state: ListedState::Incompatible { versions: vec![0] }
            }]
        );
    }

    #[tokio::test]
    async fn a_leftover_socket_is_removed_and_left_out() {
        let fixture = Fixture::new();
        let gone = name("gone");
        fixture.leave_socket(&gone);

        let listed = list(&fixture.dir).await.unwrap();

        assert_eq!(listed, []);
        assert!(!fixture.dir.socket_path(&gone).exists());
    }

    #[tokio::test]
    async fn a_socket_whose_name_is_claimed_is_kept_and_not_answering() {
        let fixture = Fixture::new();
        let starting = name("starting");
        fixture.leave_socket(&starting);
        let _claim = fixture.dir.claim(&starting).unwrap();

        let listed = list(&fixture.dir).await.unwrap();

        assert_eq!(
            listed,
            [Listed {
                name: starting.clone(),
                state: ListedState::NotAnswering
            }]
        );
        assert!(fixture.dir.socket_path(&starting).exists());
    }

    #[tokio::test]
    async fn a_session_that_closes_after_the_hello_is_unreadable() {
        let fixture = Fixture::new();
        let mute = name("mute");
        let host = Fixture::serve(fixture.bind(&mute), session_host_hello(), |_| async {});

        let listed = list(&fixture.dir).await.unwrap();

        host.join().unwrap();
        assert_eq!(
            listed,
            [Listed {
                name: mute,
                state: ListedState::Unreadable(
                    "it closed the connection without sending the session information".to_owned()
                )
            }]
        );
    }

    #[tokio::test]
    async fn a_session_that_sends_output_first_is_unreadable_and_does_not_hide_a_healthy_one() {
        let fixture = Fixture::new();
        let chatty = name("chatty");
        let healthy = name("healthy");
        let info = session_info(&healthy);
        let chatty_host = Fixture::serve(
            fixture.bind(&chatty),
            session_host_hello(),
            |mut stream| async move {
                protocol::write_message(&mut stream, &Message::Output(b"x".to_vec()))
                    .await
                    .unwrap();
            },
        );
        let healthy_host = Fixture::serve(fixture.bind(&healthy), session_host_hello(), {
            let info = info.clone();
            |stream| send_info(stream, info)
        });

        let listed = list(&fixture.dir).await.unwrap();

        chatty_host.join().unwrap();
        healthy_host.join().unwrap();
        assert_eq!(
            listed,
            [
                Listed {
                    name: chatty,
                    state: ListedState::Unreadable(
                        "it sent something other than the session information".to_owned()
                    )
                },
                Listed {
                    name: healthy,
                    state: ListedState::Running(info)
                },
            ]
        );
    }

    #[tokio::test]
    async fn a_session_that_breaks_the_protocol_is_unreadable() {
        let fixture = Fixture::new();
        let broken = name("broken");
        let host = Fixture::serve(
            fixture.bind(&broken),
            session_host_hello(),
            |mut stream| async move {
                use tokio::io::AsyncWriteExt;
                stream.write_all(&[0, 0, 0, 1]).await.unwrap();
            },
        );

        let listed = list(&fixture.dir).await.unwrap();

        host.join().unwrap();
        assert!(matches!(
            listed.as_slice(),
            [Listed {
                state: ListedState::Unreadable(_),
                ..
            }]
        ));
    }

    #[tokio::test]
    async fn a_socket_that_vanished_is_left_out() {
        let fixture = Fixture::new();

        let listed = inspect(&fixture.dir, name("vanished")).await;

        assert_eq!(listed, None);
    }

    #[tokio::test]
    async fn a_missing_directory_lists_nothing() {
        let fixture = Fixture::new();
        std::fs::remove_dir(fixture.dir.path()).unwrap();

        assert_eq!(list(&fixture.dir).await.unwrap(), []);
    }
}
