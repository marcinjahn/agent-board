//! What the unit tests of requests about starting sessions run against.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::Arc;

use board_core::board::Link;
use board_core::config::{Config, PushSettings, StartSettings, TaskActivitySetting, UsageSettings};
use board_core::listen::ListenAddresses;
use board_core::store::Store;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::handlers::new_board;
use crate::name_check::NameCheckSettings;
use crate::start::StartTimings;
use crate::starting::{HostIdentity, RememberedStart};
use crate::state::AppState;

/// The identity of the session host of `app`.
pub(crate) const IDENTITY: HostIdentity = HostIdentity {
    session_host_pid: 4240,
    program_pid: 4242,
};

/// Answers a listing as the session host of `app` that runs in `location`.
pub(crate) async fn answer_listing(mut stream: UnixStream, location: SessionLocation) {
    protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
        .await
        .unwrap();
    let info = SessionInfo {
        name: "app".to_owned(),
        kind: SessionKind::Claude,
        location,
        directory: "/work/app".to_owned(),
        program_pid: IDENTITY.program_pid,
        session_host_pids: vec![IDENTITY.session_host_pid, 1],
        size: Size { cols: 80, rows: 24 },
        viewers: Vec::new(),
        size_owner: None,
        takes_deliveries: false,
        resumed_start: None,
    };
    protocol::write_message(&mut stream, &Message::SessionInfo(info))
        .await
        .unwrap();
}

/// A board server's state with directories of its own, and a session host named `app`.
pub(crate) struct Fixture {
    _state: tempfile::TempDir,
    pub sockets: tempfile::TempDir,
    pub app: Arc<AppState>,
}

pub(crate) fn app_name() -> SessionName {
    "app".parse().unwrap()
}

impl Fixture {
    pub fn new() -> Self {
        Self::configured(StartTimings::default(), |_| {})
    }

    /// A state that waits as `timings` say, with the configuration changed by `adjust`.
    pub fn configured(timings: StartTimings, adjust: impl FnOnce(&mut Config)) -> Self {
        let state = tempfile::tempdir().unwrap();
        let sockets = tempfile::tempdir().unwrap();
        let mut config = Config {
            state_dir: state.path().to_owned(),
            port: 7433,
            projects_dir: state.path().join("projects"),
            deploy_owners: BTreeSet::new(),
            listen: ListenAddresses::default(),
            control_sockets: Some(sockets.path().to_owned()),
            search_path: None,
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(Some(state.path().join("private"))),
            usage: UsageSettings::defaults(),
            task_activity: TaskActivitySetting::default(),
            changes_deny: board_core::task_changes::DenyList::default(),
            tag_edge: true,
            deploy_follow: false,
        };
        adjust(&mut config);
        let app = AppState::new(
            config,
            CancellationToken::new(),
            NameCheckSettings::default(),
        );
        let app = Arc::new(app.starting_with(None, timings));
        Self {
            _state: state,
            sockets,
            app,
        }
    }

    pub fn remember_app(&self) {
        self.remember_app_with(None);
    }

    /// As [`Self::remember_app`], with something to say of the window of `app`.
    pub fn remember_app_with(&self, window_notice: Option<&str>) {
        self.app.starting.remember(
            app_name(),
            RememberedStart {
                identity: IDENTITY,
                location: SessionLocation::Cage,
                directory: "/work/app".to_owned(),
                window_notice: window_notice.map(str::to_owned),
                without_window: false,
            },
        );
    }

    /// Stands in for the session host of `app` that was started, answering every listing.
    pub fn serve_app(&self) -> JoinHandle<()> {
        let listener = self.listen_as_app();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                answer_listing(stream, SessionLocation::Cage).await;
            }
        })
    }

    /// As [`Self::serve_app`], for a session host that is gone as soon as it has answered once:
    /// its socket is removed before the answer is sent.
    pub fn serve_app_once(&self) -> JoinHandle<()> {
        let socket = self.app_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            fs::remove_file(socket).unwrap();
            answer_listing(stream, SessionLocation::Cage).await;
        })
    }

    pub fn listen_as_app(&self) -> UnixListener {
        UnixListener::bind(self.app_socket()).unwrap()
    }

    fn app_socket(&self) -> PathBuf {
        SocketDirectory::new(self.sockets.path().to_owned()).socket_path(&app_name())
    }

    pub fn link_board_to_app(&self, sid: &str) {
        let mut board = new_board();
        board.set_link(&Link {
            name: "app".to_owned(),
            program_pid: IDENTITY.program_pid,
            location: "cage".to_owned(),
            cwd: "/work/app".to_owned(),
            takes_deliveries: false,
        });
        self.app.lock().store().save(sid, &board).unwrap();
    }

    /// Holds the lifeline of `sid` for as long as the returned file is kept.
    pub fn hold_lifeline(&self, sid: &str) -> File {
        hold_lifeline(self.app.lock().store(), sid)
    }
}

/// Holds the lifeline that `sid` has in `store` for as long as the returned file is kept.
pub(crate) fn hold_lifeline(store: &Store, sid: &str) -> File {
    let lifeline = store.lifeline_file(sid);
    fs::create_dir_all(lifeline.parent().unwrap()).unwrap();
    let held = File::create(&lifeline).unwrap();
    held.lock().unwrap();
    held
}
