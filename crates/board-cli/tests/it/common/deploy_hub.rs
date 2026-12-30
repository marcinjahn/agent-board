//! Sessions that run under a stand-in session host with a session key, which is what the server
//! asks of a deploy hub.
//!
//! No assertion message holds a key: a failed test must not print one.

use std::fs;
use std::os::unix::net::UnixListener as StdUnixListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use board_core::config::SESSION_KEY_VARIABLE;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::secret::{SecretDigest, SessionKey};
use board_session_host::socket_dir::{NameClaim, SessionName, SocketDirectory};
use serde_json::json;
use tokio::net::{UnixListener, UnixStream};
use tokio::runtime::Builder;
use tokio::sync::oneshot;

use super::{Board, Output};

/// The session host of a session that a test runs. It takes what is typed into the session, until
/// it is dropped.
pub(super) struct StandInHost {
    key: SessionKey,
    typed: Arc<Mutex<Vec<String>>>,
    socket: PathBuf,
    claim: Option<NameClaim>,
    stop: Option<oneshot::Sender<()>>,
    server: Option<JoinHandle<()>>,
}

impl StandInHost {
    fn start(directory: &SocketDirectory, sid: &str) -> Self {
        let name: SessionName = sid.parse().expect("a session name");
        directory.ensure().expect("the socket directory");
        let claim = directory.claim(&name).expect("the name is free");
        let socket = directory.socket_path(&name);
        let listener = StdUnixListener::bind(&socket).expect("the socket binds");
        listener
            .set_nonblocking(true)
            .expect("the listener is non-blocking");
        let key = SessionKey::random().expect("a session key");
        let typed = Arc::new(Mutex::new(Vec::new()));
        let answer = Answer {
            info: session_info(&name),
            digest: key.digest(),
            typed: Arc::clone(&typed),
        };
        let (stop, stopped) = oneshot::channel();
        let server = thread::Builder::new()
            .name("stand-in-session-host".into())
            .spawn(move || serve(listener, answer, stopped))
            .expect("the stand-in session host starts");
        Self {
            key,
            typed,
            socket,
            claim: Some(claim),
            stop: Some(stop),
            server: Some(server),
        }
    }
}

impl Drop for StandInHost {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
        let _ = fs::remove_file(&self.socket);
        if let Some(claim) = self.claim.take() {
            let _ = claim.release();
        }
    }
}

impl Board {
    /// The accepted deploy hub, one that does not read deploy notes: its Claude Code runs under a
    /// stand-in session host. It takes the place of any hub before it.
    pub fn make_hub(&self, sid: &str) {
        self.make_hub_with(sid, &[]);
    }

    /// As [`Board::make_hub`], for a hub that reads deploy notes.
    pub fn make_hub_that_reads_notes(&self, sid: &str) {
        self.make_hub_with(sid, &["--notes"]);
    }

    fn make_hub_with(&self, sid: &str, options: &[&str]) {
        self.run_session(sid);
        let declare = ["deployment", "hub", "--session", sid];
        self.sb_ok_as(sid, &[&declare[..], options].concat());
        self.accept_hub(sid);
    }

    /// Accepts the session, which said that it is the deploy hub, for the owner.
    pub fn accept_hub(&self, sid: &str) {
        self.api("POST", "deploys/hub/accept", Some(&json!({"sid": sid})));
    }

    /// Runs the session `sid` under a stand-in session host of its name, whose key
    /// [`Board::sb_as`] uses.
    pub fn run_session(&self, sid: &str) {
        self.session(sid, &json!({"title": "deploy hub"}));
        self.link(sid);
        let directory = SocketDirectory::new(self.runtime().join("agent-board"));
        self.hosts
            .borrow_mut()
            .insert(sid.to_owned(), StandInHost::start(&directory, sid));
        self.make_live(sid);
    }

    /// Runs the binary inside the session `sid` that [`Board::run_session`] started.
    pub fn sb_as(&self, sid: &str, args: &[&str]) -> Output {
        self.sb_with(args, "", &[(SESSION_KEY_VARIABLE, &self.key_of(sid))])
    }

    /// What [`Board::sb_as`] printed, for a run that must succeed.
    pub fn sb_ok_as(&self, sid: &str, args: &[&str]) -> String {
        let output = self.sb_as(sid, args);
        assert!(output.success(), "sb {args:?}: {}", output.stderr);
        output.stdout
    }

    /// The session key of `sid`.
    pub fn key_of(&self, sid: &str) -> String {
        let hosts = self.hosts.borrow();
        let host = hosts.get(sid).expect("a session under a stand-in host");
        host.key.expose().to_owned()
    }

    /// What was typed into `sid`, oldest first.
    pub fn typed_into(&self, sid: &str) -> Vec<String> {
        let hosts = self.hosts.borrow();
        let host = hosts.get(sid).expect("a session under a stand-in host");
        host.typed.lock().expect("what was typed").clone()
    }

    /// Moves an entry of the deploy queue on to `state`, as the accepted hub `sid`.
    pub fn deployment_state(&self, sid: &str, entry: &str, state: &str) {
        self.sb_ok_as(
            sid,
            &["deployment", "state", "--session", sid, entry, state],
        );
    }
}

fn session_info(name: &SessionName) -> SessionInfo {
    SessionInfo {
        name: name.to_string(),
        kind: SessionKind::Claude,
        location: SessionLocation::Host,
        directory: "/work".to_owned(),
        program_pid: std::process::id(),
        session_host_pids: vec![1],
        size: Size { cols: 80, rows: 24 },
        viewers: Vec::new(),
        size_owner: None,
        takes_deliveries: true,
        resumed_start: None,
    }
}

fn serve(listener: StdUnixListener, answer: Answer, mut stopped: oneshot::Receiver<()>) {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the stand-in session host's runtime");
    runtime.block_on(async move {
        let listener = UnixListener::from_std(listener).expect("the listener");
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { return };
                    tokio::spawn(answer.clone().to(stream));
                }
                _ = &mut stopped => return,
            }
        }
    });
}

/// What a stand-in session host answers a connection with.
#[derive(Clone)]
struct Answer {
    info: SessionInfo,
    digest: SecretDigest,
    typed: Arc<Mutex<Vec<String>>>,
}

impl Answer {
    async fn to(self, mut stream: UnixStream) {
        let hello = Hello::new(Role::SessionHost);
        let Ok(opened) = protocol::accept(&mut stream, &hello).await else {
            return;
        };
        if opened.peer.role == Role::SessionKey {
            let digest = self.digest;
            let _ = protocol::write_message(&mut stream, &Message::SessionKey { digest }).await;
            return;
        }
        let info = Message::SessionInfo(self.info);
        let mut written = protocol::write_message(&mut stream, &info).await;
        while written.is_ok() {
            match protocol::read_message(&mut stream).await {
                Ok(Some(Message::Deliver { text })) => {
                    self.typed.lock().expect("what was typed").push(text);
                }
                Ok(Some(Message::ConfirmHandled)) => {
                    written = protocol::write_message(&mut stream, &Message::Handled).await;
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => return,
            }
        }
    }
}
