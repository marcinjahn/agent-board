use std::sync::Arc;
use std::time::Instant;

use board_session_host::socket_dir::SocketDirectory;
use serde_json::{Value, json};

use crate::error::Error;
use crate::starting::Answering;
use crate::state::{AppState, Locked};

/// Every session, the boards that cannot be read or shown, and the starting sessions. The session
/// hosts of the remembered starts are asked before the board lock is taken.
pub(crate) async fn get(app: Arc<AppState>) -> Result<Value, Error> {
    let answering = match app.config.control_sockets.clone() {
        Some(path) => app.starting.ask(&SocketDirectory::new(path)).await,
        None => Answering::default(),
    };
    app.with_lock(move |locked| payload(locked, &answering))
        .await
}

/// Every session, and apart from them the boards that cannot be read or shown, so that one
/// broken board hides neither the others nor itself, and the starting sessions among
/// `answering`.
fn payload(locked: &mut Locked<'_>, answering: &Answering) -> Result<Value, Error> {
    let mut sessions = Vec::new();
    let mut unreadable = Vec::new();
    for (sid, board) in locked.all_boards()? {
        let reason = match board {
            Ok(board) => match locked.view(&sid, &board) {
                Ok(view) => {
                    locked.forget_unreadable(&sid);
                    sessions.push(Value::Object(view));
                    continue;
                }
                Err(error) => {
                    locked.report_unshowable(&sid, &error);
                    error.to_string()
                }
            },
            Err(unreadable) => unreadable.reason,
        };
        let live = locked.store().is_live(&sid)?;
        unreadable.push(json!({"id": sid, "error": reason, "live": live}));
    }
    let starting = locked.app().starting.listed(answering, |name| {
        locked.linked_session(name).map(|session| session.is_some())
    })?;
    Ok(json!({
        "sessions": sessions,
        "unreadable": unreadable,
        "moved": locked.moves().moved(Instant::now()),
        "starting": starting,
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs::{self, File};
    use std::time::Duration;

    use board_core::board::Link;
    use board_core::config::{Config, StartSettings};
    use board_core::listen::ListenAddresses;
    use board_session_host::Size;
    use board_session_host::protocol::{self, Hello, Message, Role, SessionInfo, SessionLocation};
    use board_session_host::socket_dir::SessionName;
    use tokio::net::UnixListener;
    use tokio::task::JoinHandle;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::handlers::new_board;
    use crate::name_check::NameCheckSettings;
    use crate::starting::{HostIdentity, RememberedStart};

    const IDENTITY: HostIdentity = HostIdentity {
        session_host_pid: 4240,
        program_pid: 4242,
    };

    struct Fixture {
        _state: tempfile::TempDir,
        sockets: tempfile::TempDir,
        app: Arc<AppState>,
    }

    fn fixture() -> Fixture {
        let state = tempfile::tempdir().unwrap();
        let sockets = tempfile::tempdir().unwrap();
        let config = Config {
            state_dir: state.path().to_owned(),
            port: 7433,
            projects_dir: state.path().join("projects"),
            deploy_owners: BTreeSet::new(),
            redeliver_after: Duration::from_secs(300),
            unwatched_after: Duration::from_secs(60),
            remind_after: None,
            listen: ListenAddresses::default(),
            control_sockets: Some(sockets.path().to_owned()),
            search_path: None,
            start: StartSettings::defaults(None),
        };
        let app = Arc::new(AppState::new(
            config,
            CancellationToken::new(),
            NameCheckSettings::default(),
        ));
        Fixture {
            _state: state,
            sockets,
            app,
        }
    }

    fn app_name() -> SessionName {
        "app".parse().unwrap()
    }

    impl Fixture {
        fn remember_app(&self) {
            self.app.starting.remember(
                app_name(),
                RememberedStart {
                    identity: IDENTITY,
                    location: SessionLocation::Cage,
                    directory: "/work/app".to_owned(),
                },
            );
        }

        /// Stands in for the session host of `app` that was started, answering every listing.
        fn serve_app(&self) -> JoinHandle<()> {
            let directory = SocketDirectory::new(self.sockets.path().to_owned());
            let listener = UnixListener::bind(directory.socket_path(&app_name())).unwrap();
            tokio::spawn(async move {
                loop {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                        .await
                        .unwrap();
                    let info = SessionInfo {
                        name: "app".to_owned(),
                        location: SessionLocation::Cage,
                        directory: "/work/app".to_owned(),
                        program_pid: IDENTITY.program_pid,
                        session_host_pids: vec![IDENTITY.session_host_pid, 1],
                        size: Size { cols: 80, rows: 24 },
                        viewers: Vec::new(),
                        size_owner: None,
                    };
                    protocol::write_message(&mut stream, &Message::SessionInfo(info))
                        .await
                        .unwrap();
                }
            })
        }

        fn link_board_to_app(&self, sid: &str) {
            let mut board = new_board();
            board.set_link(&Link {
                name: "app".to_owned(),
                program_pid: IDENTITY.program_pid,
                location: "cage".to_owned(),
                cwd: "/work/app".to_owned(),
            });
            self.app.lock().store().save(sid, &board).unwrap();
        }

        /// Holds the lifeline of `sid` for as long as the returned file is kept.
        fn hold_lifeline(&self, sid: &str) -> File {
            let lifeline = self.app.lock().store().lifeline_file(sid);
            fs::create_dir_all(lifeline.parent().unwrap()).unwrap();
            let held = File::create(&lifeline).unwrap();
            held.lock().unwrap();
            held
        }
    }

    #[tokio::test]
    async fn with_no_start_remembered_nothing_is_starting() {
        let fixture = fixture();

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(board["starting"], json!([]));
    }

    #[tokio::test]
    async fn a_starting_session_is_listed_with_its_name_location_and_directory() {
        let fixture = fixture();
        fixture.remember_app();
        let host = fixture.serve_app();

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(
            board["starting"],
            json!([{"name": "app", "location": "cage", "directory": "/work/app"}])
        );
        assert_eq!(board["sessions"], json!([]));
        host.abort();
    }

    #[tokio::test]
    async fn a_start_a_live_session_is_linked_to_is_not_starting_and_stays_remembered() {
        let fixture = fixture();
        fixture.remember_app();
        let host = fixture.serve_app();
        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(board["starting"], json!([]));
        assert_eq!(board["sessions"][0]["id"], json!("s"));
        assert!(fixture.app.starting.is_remembered(&app_name()));
        host.abort();
    }

    #[tokio::test]
    async fn a_session_linked_without_a_lifeline_leaves_the_start_starting() {
        let fixture = fixture();
        fixture.remember_app();
        let host = fixture.serve_app();
        fixture.link_board_to_app("s");

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(board["starting"][0]["name"], json!("app"));
        host.abort();
    }

    #[tokio::test]
    async fn a_start_whose_session_host_is_gone_is_forgotten() {
        let fixture = fixture();
        fixture.remember_app();

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(board["starting"], json!([]));
        assert!(!fixture.app.starting.is_remembered(&app_name()));
    }
}
