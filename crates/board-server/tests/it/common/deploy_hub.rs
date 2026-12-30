//! Stand-in deploy hubs: a session host with a session key, a board linked to it and a held
//! lifeline, which together the server takes for a session that runs.
//!
//! No assertion message holds a key: a failed test must not print one.

use std::fs::{self, File};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use board_core::config::Config;
use board_core::json::to_file_text;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::secret::{SecretDigest, SessionKey};
use board_session_host::socket_dir::{NameClaim, SessionName, SocketDirectory};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::{Harness, Reply};

/// Longer than anything a test waits for takes.
const PATIENCE: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(10);

pub const PULL: &str = "https://github.com/example-org/shop/pull/42";
/// The queue entry of [`PULL`].
pub const ENTRY: &str = "deploy-example-org-shop-42";

/// Waits for `done`, which a test gives up on only when the server is stuck.
pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "never {what}");
        tokio::time::sleep(POLL).await;
    }
}

/// Whether a stand-in session host knows of session keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    Answers,
    /// Refuses to be asked, as a session host does that is older than session keys.
    KnowsNone,
}

/// A session that runs under a stand-in session host of its own.
pub struct DeployHub {
    pub sid: String,
    name: SessionName,
    key: SessionKey,
    typed: Arc<Mutex<Vec<String>>>,
    serving: JoinHandle<()>,
    claim: NameClaim,
    lifeline: File,
}

impl DeployHub {
    /// What was typed into it, oldest first.
    pub fn typed(&self) -> Vec<String> {
        self.typed.lock().expect("what was typed").clone()
    }

    pub async fn until_typed(&self, expected: &[&str]) {
        until(&format!("typed {expected:?}"), || {
            self.typed().len() >= expected.len()
        })
        .await;
        assert_eq!(self.typed(), expected);
    }

    /// Waits for `count` messages and answers with them.
    pub async fn until_typed_count(&self, count: usize) -> Vec<String> {
        until(&format!("typed {count} messages"), || {
            self.typed().len() >= count
        })
        .await;
        self.typed()
    }

    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.key.expose())
    }

    /// The address of an operation of this session on the deployments.
    pub fn path(&self, operation: &str) -> String {
        format!("/api/sessions/{}/deployments{operation}", self.sid)
    }
}

/// A board that takes deploy requests, with the directory its session hosts listen in.
pub struct HubDesk {
    pub board: Harness,
    sockets: TempDir,
}

impl HubDesk {
    pub fn new() -> Self {
        Self::over(|_| {})
    }

    /// A desk whose state directory `prepare` fills before the server opens it.
    pub fn over(prepare: impl FnOnce(&Path)) -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let adjust = Self::configuration(&sockets);
        let board = Harness::with_config(|config| {
            adjust(config);
            prepare(&config.state_dir);
        });
        Self { board, sockets }
    }

    /// The same desk with a server that was started anew.
    pub fn restarted(self) -> Self {
        let Self { board, sockets } = self;
        let board = board.restarted(Self::configuration(&sockets));
        Self { board, sockets }
    }

    /// The same desk, looked through for lines to type every `interval`.
    pub fn sweeping_every(self, interval: Duration) -> Self {
        let Self { board, sockets } = self;
        Self {
            board: board.sweeping_every(interval),
            sockets,
        }
    }

    fn configuration(sockets: &TempDir) -> impl FnOnce(&mut Config) + use<> {
        let path = sockets.path().to_owned();
        move |config| {
            config.control_sockets = Some(path);
            config.deploy_owners = ["example-org".to_owned()].into();
        }
    }

    /// Starts the session `sid` with an empty board.
    pub fn session(&self, sid: &str) -> DeployHub {
        self.session_with(sid, &json!({}))
    }

    /// Starts the session `sid` whose board has `items`.
    pub fn session_with(&self, sid: &str, items: &Value) -> DeployHub {
        self.board.write_board(sid, &running_board(sid, items));
        self.run(sid, Keys::Answers)
    }

    /// Runs the session `sid`, whose board is there and linked to the session host of that name.
    pub fn run(&self, sid: &str, keys: Keys) -> DeployHub {
        let name: SessionName = sid.parse().expect("a session name");
        let key = SessionKey::random().expect("a session key");
        let directory = SocketDirectory::new(self.sockets.path().to_owned());
        let claim = directory.claim(&name).expect("a free name");
        let listener =
            UnixListener::bind(directory.socket_path(&name)).expect("a control socket");
        let typed = Arc::new(Mutex::new(Vec::new()));
        let answers = (keys == Keys::Answers).then(|| key.digest());
        let serving = tokio::spawn(serve(
            listener,
            session_info(&name),
            answers,
            Arc::clone(&typed),
        ));
        DeployHub {
            sid: sid.to_owned(),
            name,
            key,
            typed,
            serving,
            claim,
            lifeline: self.lifeline(sid),
        }
    }

    fn lifeline(&self, sid: &str) -> File {
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("a lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    /// Ends the session with its session host.
    pub async fn end(&self, hub: DeployHub) {
        let DeployHub {
            name,
            serving,
            claim,
            lifeline,
            ..
        } = hub;
        serving.abort();
        let _ = serving.await;
        let directory = SocketDirectory::new(self.sockets.path().to_owned());
        fs::remove_file(directory.socket_path(&name)).expect("its control socket");
        claim.release().expect("its name");
        drop(lifeline);
    }

    /// Goes on in the session host of `hub` as the session `sid`, as after `/clear`.
    pub async fn clear(&self, mut hub: DeployHub, sid: &str) -> DeployHub {
        let report = json!({"hostPid": std::process::id(), "cwd": "/work"});
        let reply = self
            .as_hub(
                &hub,
                Method::POST,
                &format!("/api/sessions/{sid}/registration"),
                Some(&report),
            )
            .await;
        assert_eq!(reply.json(), json!({"controllable": true}));
        hub.lifeline = self.lifeline(sid);
        sid.clone_into(&mut hub.sid);
        hub
    }

    /// Sends a request with the session key of `hub`.
    pub async fn as_hub(
        &self,
        hub: &DeployHub,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Reply {
        let request = self
            .board
            .request(method, path)
            .header(header::AUTHORIZATION, hub.bearer())
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
            .expect("a request");
        self.board.send(request).await
    }

    /// Posts to an operation of `hub` on the deployments.
    pub async fn hub_post(&self, hub: &DeployHub, operation: &str, body: &Value) -> Reply {
        self.as_hub(hub, Method::POST, &hub.path(operation), Some(body))
            .await
    }

    /// As [`HubDesk::hub_post`], for an operation on [`ENTRY`] that is done.
    pub async fn hub_does(&self, hub: &DeployHub, operation: &str, body: &Value) -> Value {
        let reply = self
            .hub_post(hub, &format!("/{ENTRY}/{operation}"), body)
            .await;
        done(&reply)
    }

    pub async fn hub_get(&self, hub: &DeployHub, operation: &str) -> Reply {
        self.as_hub(hub, Method::GET, &hub.path(operation), None)
            .await
    }

    /// Has the session say that it is the deploy hub, one that reads notes or not.
    pub async fn declare(&self, hub: &DeployHub, notes: bool) {
        let body = json!({"declared": true, "notes": notes});
        done(&self.hub_post(hub, "/hub", &body).await);
    }

    /// Accepts the session for the owner. Answers with the hub.
    pub async fn accept(&self, hub: &DeployHub) -> Value {
        let accepted = self.owner("/hub/accept", &json!({"sid": hub.sid})).await;
        done(&accepted)["hub"].clone()
    }

    /// Starts a session that is the accepted deploy hub and reads notes.
    pub async fn accepted(&self, sid: &str) -> DeployHub {
        let hub = self.session(sid);
        self.declare(&hub, true).await;
        self.accept(&hub).await;
        hub
    }

    /// Posts to a path under the deploys as the owner.
    pub async fn owner(&self, path: &str, body: &Value) -> Reply {
        self.board.post(&format!("/api/deploys{path}"), body).await
    }

    /// Presses a button of [`ENTRY`]. Answers with the entry after it.
    pub async fn press(&self, action: &str, body: &Value) -> Value {
        let reply = self.owner(&format!("/{ENTRY}/{action}"), body).await;
        done(&reply)["entry"].clone()
    }

    pub async fn request(&self, body: &Value) -> Reply {
        self.board.post("/api/deploy-requests", body).await
    }

    /// Requests the deployment of [`PULL`].
    pub async fn request_pull(&self) -> Value {
        done(&self.request(&json!({"url": PULL})).await)
    }

    pub async fn deploys(&self) -> Value {
        done(&self.board.get("/api/deploys").await)
    }

    /// The entry `id` as the owner reads it, null when there is none.
    pub async fn entry(&self, id: &str) -> Value {
        self.deploys().await["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .find(|entry| entry["id"] == id)
            .cloned()
            .unwrap_or_default()
    }

    /// The stored queue, or nothing when there is no file.
    pub fn stored_queue(&self) -> Option<String> {
        fs::read_to_string(self.board.path(QUEUE_FILE)).ok()
    }

    /// Reports a prompt of `hub` with `marks`, as its hook does.
    pub async fn prompt(&self, hub: &DeployHub, marks: &[&str]) {
        let event = json!({
            "name": hub.name.as_str(),
            "event": "UserPromptSubmit",
            "at": "2025-12-15T10:00:05Z",
            "marks": marks,
        });
        let path = format!("/api/sessions/{}/events", hub.sid);
        done(&self.board.post(&path, &event).await);
    }

    /// The names of the events so far that begin with one of `prefixes`, in their order.
    pub fn told(&self, prefixes: &[&str]) -> Vec<String> {
        self.board
            .events()
            .iter()
            .filter_map(|event| event["event"].as_str())
            .filter(|name| prefixes.iter().any(|prefix| name.starts_with(prefix)))
            .map(str::to_owned)
            .collect()
    }
}

/// Where the queue is stored below the state directory.
pub const QUEUE_FILE: &str = "private/deploy-queue.json";

/// The body of a reply that must say that it was done.
pub fn done(reply: &Reply) -> Value {
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    reply.json()
}

/// Checks that a request was refused with `sentence`.
pub fn assert_refused(reply: &Reply, status: StatusCode, sentence: &str) {
    assert_eq!(reply.status, status, "{}", reply.text());
    assert_eq!(reply.json(), json!({"error": sentence}));
}

/// The mark in a message that was typed.
pub fn mark_of(typed: &str) -> &str {
    &typed[typed.find("[[board:").expect("a mark")..]
}

/// The messages without their marks.
pub fn without_marks(typed: &[String]) -> Vec<&str> {
    typed
        .iter()
        .map(|text| text[..text.len() - mark_of(text).len()].trim_end())
        .collect()
}

/// The board of a session linked to the session host that has its id as name.
pub fn running_board(sid: &str, items: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 10,
        "session": {"title": "Deploys"},
        "items": items,
        "deliveries": {},
        "link": {
            "name": sid,
            "programPid": std::process::id(),
            "location": "host",
            "cwd": "/work",
            "takesDeliveries": true,
        },
    })
}

/// Writes a board into a state directory that no server has opened yet.
pub fn write_board_into(state_dir: &Path, sid: &str, board: &Value) {
    let boards = state_dir.join("boards");
    fs::create_dir_all(&boards).expect("boards directory");
    fs::write(boards.join(format!("{sid}.json")), to_file_text(board)).expect("board file");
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

async fn serve(
    listener: UnixListener,
    info: SessionInfo,
    digest: Option<SecretDigest>,
    typed: Arc<Mutex<Vec<String>>>,
) {
    while let Ok((stream, _)) = listener.accept().await {
        tokio::spawn(answer(stream, info.clone(), digest, Arc::clone(&typed)));
    }
}

async fn answer(
    mut stream: UnixStream,
    info: SessionInfo,
    digest: Option<SecretDigest>,
    typed: Arc<Mutex<Vec<String>>>,
) {
    let Ok(opened) = protocol::accept(&mut stream, &Hello::new(Role::SessionHost)).await else {
        return;
    };
    if opened.peer.role == Role::SessionKey {
        let message = digest.map_or_else(
            || Message::Refused {
                reason: "unknown role".to_owned(),
            },
            |digest| Message::SessionKey { digest },
        );
        let _ = protocol::write_message(&mut stream, &message).await;
        return;
    }
    let mut written = protocol::write_message(&mut stream, &Message::SessionInfo(info)).await;
    while written.is_ok() {
        match protocol::read_message(&mut stream).await {
            Ok(Some(Message::Deliver { text })) => {
                typed.lock().expect("what was typed").push(text);
            }
            Ok(Some(Message::ConfirmHandled)) => {
                written = protocol::write_message(&mut stream, &Message::Handled).await;
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => return,
        }
    }
}
