//! The one way the server reaches the controllable session of a board's session, and what it
//! refuses when there is none to reach.

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use board_session_host::client::{self, ClientError, Connection};
use board_session_host::protocol::{Role, SessionInfo};
use board_session_host::socket_dir::{SessionName, SocketDirectory};

use crate::error::Error;
use crate::routes::Id;
use crate::session_hosts::{self, ASK_TIMEOUT};
use crate::state::AppState;

/// Why a session cannot be reached as a controllable session.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Refusal {
    /// The session has no board, or its board cannot be read, so the session is answered as an
    /// unknown one is wherever the board is looked up.
    #[error(transparent)]
    Board(#[from] Error),
    /// The session has no link to a session host, or this server has no control-socket directory
    /// to find one in, so nothing about the session can be controlled from here.
    #[error("this session is not controllable")]
    NotControllable,
    /// The session's program no longer runs, or its session host is gone, so there is nothing
    /// left to control.
    #[error("this session has ended")]
    Ended,
    /// The session host exists but cannot be talked to: nothing answers on its control socket, it
    /// does not answer in time, or it speaks no protocol version this server speaks.
    #[error("the session does not answer")]
    NotAnswering,
}

impl Refusal {
    pub(crate) const fn status(&self) -> StatusCode {
        match self {
            Self::Board(_) => StatusCode::INTERNAL_SERVER_ERROR,
            Self::NotControllable | Self::Ended => StatusCode::CONFLICT,
            Self::NotAnswering => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

impl From<Refusal> for Error {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Board(error) => error,
            refusal => Self::rejected(refusal.status(), refusal.to_string()),
        }
    }
}

/// A session of the board that is linked to a session host, which runs its program in a terminal
/// and listens on a control socket.
#[derive(Debug, Clone)]
pub(crate) struct ControllableSession {
    sid: Id,
    name: SessionName,
    directory: SocketDirectory,
}

impl ControllableSession {
    pub(crate) fn sid(&self) -> &Id {
        &self.sid
    }

    /// The session host's name.
    pub(crate) fn name(&self) -> &SessionName {
        &self.name
    }

    /// The control-socket directory the session host listens in.
    pub(crate) fn directory(&self) -> &SocketDirectory {
        &self.directory
    }

    /// Connects to the session host and completes the handshake as `role`.
    pub(crate) async fn connect(&self, role: Role) -> Result<Connection, Refusal> {
        client::connect(&self.directory, &self.name, role)
            .await
            .map_err(|error| self.unreachable(&error))
    }

    /// As [`connect`](Self::connect), with the session host given `handshake` to answer the
    /// handshake.
    pub(crate) async fn connect_within(
        &self,
        role: Role,
        handshake: Duration,
    ) -> Result<Connection, Refusal> {
        client::connect_within(&self.directory, &self.name, role, handshake)
            .await
            .map_err(|error| self.unreachable(&error))
    }

    /// The session information of the session host, which has [`ASK_TIMEOUT`] to send it.
    pub(crate) async fn info(&self) -> Result<SessionInfo, Refusal> {
        let asked = session_hosts::session_info(&self.directory, &self.name);
        tokio::time::timeout(ASK_TIMEOUT, asked)
            .await
            .unwrap_or(Err(ClientError::Timeout))
            .map_err(|error| self.unreachable(&error))
    }

    fn unreachable(&self, error: &ClientError) -> Refusal {
        if matches!(error, ClientError::NoSuchSession(_)) {
            return Refusal::Ended;
        }
        tracing::warn!(
            "cannot reach the session host of session {}: {error}",
            self.sid
        );
        Refusal::NotAnswering
    }
}

/// The controllable session of the board's session `sid`. The board is read once, under the
/// board-write lock, which is released before this returns.
pub(crate) async fn resolve(app: &Arc<AppState>, sid: &Id) -> Result<ControllableSession, Refusal> {
    let looked_up = sid.clone();
    let (link, live) = app
        .with_lock(move |locked| {
            let board = locked.load(&looked_up)?;
            let live = locked.store().is_live(looked_up.as_str())?;
            Ok((board.link(), live))
        })
        .await?;
    let name = link
        .and_then(|link| link.name.parse::<SessionName>().ok())
        .ok_or(Refusal::NotControllable)?;
    let directory = app
        .config
        .control_sockets
        .clone()
        .map(SocketDirectory::new)
        .ok_or(Refusal::NotControllable)?;
    if !live {
        return Err(Refusal::Ended);
    }
    Ok(ControllableSession {
        sid: sid.clone(),
        name,
        directory,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs::{self, File};
    use std::os::unix::net::UnixListener;

    use board_core::board::Link;
    use board_core::config::{
        Config, PushSettings, StartSettings, TaskActivitySetting, UsageSettings,
    };
    use board_core::listen::ListenAddresses;
    use board_core::store::{LoadError, Store};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::handlers::new_board;
    use crate::name_check::NameCheckSettings;

    struct Fixture {
        state: tempfile::TempDir,
        sockets: tempfile::TempDir,
        app: Arc<AppState>,
    }

    fn fixture(with_sockets: bool) -> Fixture {
        let state = tempfile::tempdir().unwrap();
        let sockets = tempfile::tempdir().unwrap();
        let config = Config {
            state_dir: state.path().to_owned(),
            port: 7433,
            projects_dir: state.path().join("projects"),
            deploy_owners: BTreeSet::new(),
            listen: ListenAddresses::default(),
            control_sockets: with_sockets.then(|| sockets.path().to_owned()),
            search_path: None,
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(Some(state.path().join("private"))),
            usage: UsageSettings::defaults(),
            task_activity: TaskActivitySetting::default(),
            changes_deny: board_core::task_changes::DenyList::default(),
            tag_edge: true,
            deploy_follow: false,
        };
        let app = Arc::new(AppState::new(
            config,
            CancellationToken::new(),
            NameCheckSettings::default(),
        ));
        Fixture {
            state,
            sockets,
            app,
        }
    }

    impl Fixture {
        fn store(&self) -> Store {
            Store::new(self.state.path())
        }

        fn write_board(&self, sid: &str, link: Option<&str>) {
            let mut board = new_board();
            if let Some(name) = link {
                board.set_link(&Link {
                    name: name.to_owned(),
                    program_pid: 42,
                    location: "host".to_owned(),
                    cwd: "/work".to_owned(),
                    takes_deliveries: false,
                });
            }
            self.store().save(sid, &board).unwrap();
        }
    }

    fn id(text: &str) -> Id {
        Id::parse(text).unwrap()
    }

    fn reply(refusal: Refusal) -> Option<(StatusCode, String)> {
        Error::from(refusal).reply()
    }

    #[test]
    fn each_refusal_has_its_status_and_text() {
        assert_eq!(
            reply(Refusal::NotControllable),
            Some((
                StatusCode::CONFLICT,
                "this session is not controllable".to_owned()
            ))
        );
        assert_eq!(
            reply(Refusal::Ended),
            Some((StatusCode::CONFLICT, "this session has ended".to_owned()))
        );
        assert_eq!(
            reply(Refusal::NotAnswering),
            Some((
                StatusCode::SERVICE_UNAVAILABLE,
                "the session does not answer".to_owned()
            ))
        );
    }

    #[test]
    fn a_failure_to_read_the_board_keeps_its_own_reply() {
        let missing = LoadError::NoBoard { sid: "s".into() };
        let refusal = Refusal::from(Error::from(missing));
        assert_eq!(
            reply(refusal).map(|(status, _)| status),
            Some(StatusCode::NOT_FOUND)
        );
    }

    #[tokio::test]
    async fn a_session_without_a_board_is_unknown() {
        let fixture = fixture(true);
        let refusal = resolve(&fixture.app, &id("s")).await.unwrap_err();
        assert_eq!(
            reply(refusal).map(|(status, _)| status),
            Some(StatusCode::NOT_FOUND)
        );
    }

    #[tokio::test]
    async fn a_board_without_a_link_is_not_controllable() {
        let fixture = fixture(true);
        fixture.write_board("s", None);
        let refusal = resolve(&fixture.app, &id("s")).await.unwrap_err();
        assert!(matches!(refusal, Refusal::NotControllable), "{refusal:?}");
    }

    #[tokio::test]
    async fn a_link_with_an_invalid_name_is_not_controllable() {
        let fixture = fixture(true);
        fixture.write_board("s", Some("../escape"));
        let refusal = resolve(&fixture.app, &id("s")).await.unwrap_err();
        assert!(matches!(refusal, Refusal::NotControllable), "{refusal:?}");
    }

    #[tokio::test]
    async fn a_server_without_a_control_socket_directory_controls_nothing() {
        let fixture = fixture(false);
        fixture.write_board("s", Some("work"));
        let refusal = resolve(&fixture.app, &id("s")).await.unwrap_err();
        assert!(matches!(refusal, Refusal::NotControllable), "{refusal:?}");
    }

    #[tokio::test]
    async fn a_linked_session_that_does_not_run_has_ended() {
        let fixture = fixture(true);
        fixture.write_board("s", Some("work"));
        let refusal = resolve(&fixture.app, &id("s")).await.unwrap_err();
        assert!(matches!(refusal, Refusal::Ended), "{refusal:?}");
    }

    #[tokio::test]
    async fn a_running_linked_session_is_controllable() {
        let fixture = fixture(true);
        fixture.write_board("s", Some("work"));
        let lifeline = fixture.store().lifeline_file("s");
        fs::create_dir_all(lifeline.parent().unwrap()).unwrap();
        let held = File::create(&lifeline).unwrap();
        held.lock().unwrap();

        let session = resolve(&fixture.app, &id("s")).await.unwrap();

        assert_eq!(session.sid(), &id("s"));
        assert_eq!(session.name().as_str(), "work");
        assert_eq!(session.directory().path(), fixture.sockets.path());
    }

    #[tokio::test]
    async fn a_session_host_that_is_gone_means_the_session_has_ended() {
        let fixture = fixture(true);
        let session = ControllableSession {
            sid: id("s"),
            name: "work".parse().unwrap(),
            directory: SocketDirectory::new(fixture.sockets.path().to_owned()),
        };
        let refusal = session.connect(Role::Server).await.unwrap_err();
        assert!(matches!(refusal, Refusal::Ended), "{refusal:?}");
    }

    #[tokio::test]
    async fn a_session_host_that_does_not_listen_does_not_answer() {
        let fixture = fixture(true);
        let name: SessionName = "work".parse().unwrap();
        let directory = SocketDirectory::new(fixture.sockets.path().to_owned());
        drop(UnixListener::bind(directory.socket_path(&name)).unwrap());
        let session = ControllableSession {
            sid: id("s"),
            name,
            directory,
        };
        let refusal = session.connect(Role::Server).await.unwrap_err();
        assert!(matches!(refusal, Refusal::NotAnswering), "{refusal:?}");
    }
}
