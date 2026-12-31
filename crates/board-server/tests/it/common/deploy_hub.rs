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
use board_core::config::{Config, DeployHubSettings};
use board_core::json::to_file_text;
use board_server::test_support::WallClockByHand;
use board_server::{GithubSettings, PullRequestRefreshSettings, StartTimings};
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::secret::{SecretDigest, SessionKey};
use board_session_host::socket_dir::{NameClaim, SessionName, SocketDirectory};
use serde_json::{Value, json};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::desktop::{self, Desktop, LAUNCHER, launcher_option, terminal_commands};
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

/// A stand-in session host, in which no session has registered yet or one runs.
pub struct SessionHost {
    name: SessionName,
    program_pid: u32,
    key: SessionKey,
    typed: Arc<Mutex<Vec<String>>>,
    serving: JoinHandle<()>,
    claim: NameClaim,
}

impl SessionHost {
    /// One that listens in `directory` and tells `info` of itself.
    fn serve(directory: &SocketDirectory, info: SessionInfo, keys: Keys) -> Self {
        let name: SessionName = info.name.parse().expect("a session name");
        let program_pid = info.program_pid;
        let key = SessionKey::random().expect("a session key");
        let claim = directory.claim(&name).expect("a free name");
        let listener = UnixListener::bind(directory.socket_path(&name)).expect("a control socket");
        let typed = Arc::new(Mutex::new(Vec::new()));
        let answers = (keys == Keys::Answers).then(|| key.digest());
        let serving = tokio::spawn(serve(listener, info, answers, Arc::clone(&typed)));
        Self {
            name,
            program_pid,
            key,
            typed,
            serving,
            claim,
        }
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.key.expose())
    }
}

/// A session that runs under a stand-in session host of its own.
pub struct DeployHub {
    pub sid: String,
    host: SessionHost,
    lifeline: File,
}

impl DeployHub {
    /// What was typed into it, oldest first.
    pub fn typed(&self) -> Vec<String> {
        self.host.typed.lock().expect("what was typed").clone()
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

    /// The address of an operation of this session on the deployments.
    pub fn path(&self, operation: &str) -> String {
        format!("/api/sessions/{}/deployments{operation}", self.sid)
    }
}

/// How a board starts deploy hubs.
#[derive(Clone)]
struct HubStarts {
    hub: DeployHubSettings,
    timings: StartTimings,
}

/// The launch of a deploy hub, which started nothing.
pub struct Launch {
    /// The terminal command.
    pub command: String,
    program_pid: u32,
}

impl Launch {
    fn option(&self, option: &str) -> String {
        launcher_option(&self.command, option).expect("an option of the launcher")
    }

    /// What the session host tells of itself that this launch would have started.
    pub fn session_info(&self) -> SessionInfo {
        let location = if self.command.contains("'--cage'") {
            SessionLocation::Cage
        } else {
            SessionLocation::Host
        };
        SessionInfo {
            location,
            program_pid: self.program_pid,
            session_host_pids: vec![self.program_pid - 2, 1],
            resumed_start: Some(self.option("--resumed-start")),
            ..session_info(&self.option("--name"))
        }
    }
}

/// How a board follows its queue on GitHub.
struct Following {
    github: GithubSettings,
    clock: WallClockByHand,
    is_on: bool,
    /// The wait between two reads of the pull requests.
    pause: Duration,
}

impl Following {
    fn settings(&self) -> PullRequestRefreshSettings {
        PullRequestRefreshSettings {
            github: self.github.clone(),
            pause: self.pause,
        }
    }
}

/// A board that takes deploy requests, with the desktop it starts its hubs on.
pub struct HubDesk {
    pub board: Harness,
    pub desktop: Desktop,
    starts: Option<HubStarts>,
    following: Option<Following>,
}

impl HubDesk {
    /// A desk that starts no hub.
    pub fn new() -> Self {
        Self::over(|_| {})
    }

    /// A desk whose state directory `prepare` fills before the server opens it.
    pub fn over(prepare: impl FnOnce(&Path)) -> Self {
        let desktop = Self::desktop();
        let adjust = Self::configuration(&desktop, None);
        let board = Harness::with_config(|config| {
            adjust(config);
            prepare(&config.state_dir);
        });
        Self {
            board,
            desktop,
            starts: None,
            following: None,
        }
    }

    /// A desk that starts no hub, goes by `clock` and asks GitHub as `github` says. It follows its
    /// queue there once its background tasks run, and reads the pull requests every `pause`.
    pub fn following(github: GithubSettings, clock: &WallClockByHand, pause: Duration) -> Self {
        let desktop = Self::desktop();
        let following = Following {
            github,
            clock: clock.clone(),
            is_on: true,
            pause,
        };
        let board = Harness::with_wall_clock(Self::configuration(&desktop, None), clock)
            .asking_github(following.settings());
        Self {
            board,
            desktop,
            starts: None,
            following: Some(following),
        }
    }

    /// The same desk, which follows its queue or not from its next start on.
    pub fn switch_following(&mut self, is_on: bool) {
        let following = self.following.as_mut().expect("a desk that follows");
        following.is_on = is_on;
    }

    /// A desk that starts its hubs in a cage, without a window.
    pub fn starting_hubs() -> Self {
        Self::starting_hubs_as(|_, _| {})
    }

    /// As [`HubDesk::starting_hubs`], with the settings and the waits changed by `adjust`.
    pub fn starting_hubs_as(
        adjust: impl FnOnce(&mut DeployHubSettings, &mut StartTimings),
    ) -> Self {
        let desktop = Self::desktop();
        desktop.record_commands();
        let mut hub = DeployHubSettings {
            directory: Some(desktop.directory()),
            ..DeployHubSettings::defaults()
        };
        let mut timings = desktop::timings(Duration::from_secs(5));
        timings.registration.ask_every = POLL;
        adjust(&mut hub, &mut timings);
        let starts = HubStarts { hub, timings };
        let board = Harness::with_start(
            Self::configuration(&desktop, Some(&starts)),
            LAUNCHER,
            timings,
        );
        Self {
            board,
            desktop,
            starts: Some(starts),
            following: None,
        }
    }

    /// The same desk with a server that was started anew.
    pub fn restarted(self) -> Self {
        let Self {
            board,
            desktop,
            starts,
            following,
        } = self;
        let adjust = Self::configuration(&desktop, starts.as_ref());
        let board = match (&starts, &following) {
            (Some(starts), _) => board.restarted_with_start(adjust, LAUNCHER, starts.timings),
            (None, Some(following)) => {
                let adjust = |config: &mut Config| {
                    adjust(config);
                    config.deploy_follow = following.is_on;
                };
                board
                    .restarted_with_wall_clock(adjust, &following.clock)
                    .asking_github(following.settings())
            }
            (None, None) => board.restarted(adjust),
        };
        Self {
            board,
            desktop,
            starts,
            following,
        }
    }

    /// The same desk, looked through for lines to type every `interval`.
    pub fn sweeping_every(self, interval: Duration) -> Self {
        Self {
            board: self.board.sweeping_every(interval),
            ..self
        }
    }

    fn desktop() -> Desktop {
        let desktop = Desktop::new();
        let sockets = desktop.sockets();
        sockets.ensure().expect("a control-socket directory");
        desktop
    }

    fn configuration(
        desktop: &Desktop,
        starts: Option<&HubStarts>,
    ) -> impl FnOnce(&mut Config) + use<> {
        let on_desktop = desktop.configuration();
        let hub = starts.map(|starts| starts.hub.clone());
        move |config| {
            on_desktop(config);
            config.deploy_owners = ["example-org".to_owned()].into();
            if let Some(hub) = hub {
                config.start.deploy_hub = hub;
            }
        }
    }

    /// How many hubs were launched so far.
    pub fn launches(&self) -> usize {
        terminal_commands(&self.desktop.commands_file()).len()
    }

    /// Waits for the launch `number`, counted from one, which must be the last so far.
    pub async fn launched(&self, number: usize) -> Launch {
        until("launched a hub", || self.launches() >= number).await;
        let mut commands = terminal_commands(&self.desktop.commands_file());
        assert_eq!(commands.len(), number, "{commands:?}");
        Launch {
            command: commands.pop().expect("a launch"),
            program_pid: 4242 + 10 * u32::try_from(number).expect("a few launches"),
        }
    }

    /// Runs a session host that tells `info` of itself and has a session key.
    pub fn host(&self, info: SessionInfo) -> SessionHost {
        SessionHost::serve(&self.desktop.sockets(), info, Keys::Answers)
    }

    /// Has the session `sid` register with the session host it runs in.
    pub async fn register(&self, host: SessionHost, sid: &str) -> DeployHub {
        let report = json!({"hostPid": host.program_pid, "cwd": "/work"});
        let path = format!("/api/sessions/{sid}/registration");
        let reply = self
            .with_key(&host, Method::POST, &path, Some(&report))
            .await;
        assert_eq!(reply.json(), json!({"controllable": true}));
        DeployHub {
            sid: sid.to_owned(),
            host,
            lifeline: self.lifeline(sid),
        }
    }

    /// Has the hub of the launch `number` come up as the session `sid`, which has not said yet that
    /// it is the hub.
    pub async fn comes_up(&self, number: usize, sid: &str) -> DeployHub {
        let host = self.host(self.launched(number).await.session_info());
        self.register(host, sid).await
    }

    /// Waits until the hub stands as `state` says, and answers with it.
    pub async fn until_hub_is(&self, state: &str) -> Value {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let hub = self.deploys().await["hub"].clone();
            if hub["state"] == state {
                return hub;
            }
            assert!(Instant::now() < deadline, "never {state}: {hub}");
            tokio::time::sleep(POLL).await;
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
        DeployHub {
            sid: sid.to_owned(),
            host: SessionHost::serve(&self.desktop.sockets(), session_info(sid), keys),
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
        let DeployHub { host, lifeline, .. } = hub;
        self.end_host(host).await;
        drop(lifeline);
    }

    /// Ends a session host.
    pub async fn end_host(&self, host: SessionHost) {
        host.serving.abort();
        let _ = host.serving.await;
        fs::remove_file(self.desktop.sockets().socket_path(&host.name))
            .expect("its control socket");
        host.claim.release().expect("its name");
    }

    /// Goes on in the session host of `hub` as the session `sid`, as after `/clear`.
    pub async fn clear(&self, hub: DeployHub, sid: &str) -> DeployHub {
        let DeployHub { host, lifeline, .. } = hub;
        let moved = self.register(host, sid).await;
        drop(lifeline);
        moved
    }

    /// Sends a request with the session key of `hub`.
    pub async fn as_hub(
        &self,
        hub: &DeployHub,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Reply {
        self.with_key(&hub.host, method, path, body).await
    }

    async fn with_key(
        &self,
        host: &SessionHost,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Reply {
        let request = self
            .board
            .request(method, path)
            .header(header::AUTHORIZATION, host.bearer())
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

    /// Starts a session that is the accepted deploy hub, reads notes and takes the lines about
    /// what GitHub says.
    pub async fn accepted_for_lines(&self, sid: &str) -> DeployHub {
        let hub = self.session(sid);
        let body = json!({"declared": true, "notes": true, "lines": true});
        assert_eq!(
            done(&self.hub_post(&hub, "/hub", &body).await)["lines"],
            true
        );
        self.accept(&hub).await;
        hub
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
            "name": hub.host.name.as_str(),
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

fn session_info(name: &str) -> SessionInfo {
    SessionInfo {
        name: name.to_owned(),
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
