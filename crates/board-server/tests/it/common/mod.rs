//! A board application over a temporary state directory, driven in process.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket as StdUdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use board_core::board::Board;
use board_core::config::{
    Config, PushNotifications, PushSettings, StartSettings, TaskActivitySetting, UsageSettings,
};
use board_core::json::to_file_text;
use board_core::listen::ListenAddresses;
use board_core::task_changes::DenyList;
use board_server::test_support::{PairingClockByHand, PushStandIn, WallClockByHand};
use board_server::{
    App, GithubSettings, MachineSettings, NameCheckSettings, OwnersChannel,
    PullRequestRefreshSettings, ReadSettings, SessionHostTimings, StartTimings, UsageRunSettings,
    UserConfiguration,
};
use serde_json::Value;
use tempfile::TempDir;
use tokio::net::{TcpListener, UdpSocket};
use tokio::task::JoinHandle;
use tower::ServiceExt;
use tracing_subscriber::fmt::MakeWriter;

pub mod deploy_hub;
pub mod desktop;
pub mod followed_desk;
pub mod github;
pub mod lifeline;

pub const PORT: u16 = 47433;

pub struct Harness {
    pub dir: TempDir,
    pub app: App,
    pub port: u16,
}

/// The board served on a loopback port of its own, for as long as this is kept.
pub struct Served {
    address: SocketAddr,
    task: JoinHandle<()>,
}

impl Served {
    /// Where the board listens; the `Host` a request sends still names [`PORT`], as the
    /// configuration expects.
    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }

    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.body).expect("a UTF-8 body")
    }

    pub fn error(&self) -> String {
        self.json()["error"]
            .as_str()
            .expect("an error reply")
            .to_owned()
    }
}

impl Harness {
    pub fn new() -> Self {
        Self::with_config(|_| {})
    }

    pub fn with_config(adjust: impl FnOnce(&mut Config)) -> Self {
        Self::with_name_check(adjust, unanswered_name_check())
    }

    /// A board that starts sessions with `launcher`, waiting as `timings` say.
    ///
    /// The application takes the default name-check settings, which ask the mDNS group, so the
    /// configuration must have no local name: without one, the name check never runs.
    pub fn with_start(
        adjust: impl FnOnce(&mut Config),
        launcher: impl Into<PathBuf>,
        timings: StartTimings,
    ) -> Self {
        Self::build(adjust, |config| starting_app(config, launcher, timings))
    }

    /// A board that waits for the session hosts it ends or types into as `timings` say.
    ///
    /// As with [`Harness::with_start`], the configuration must have no local name.
    pub fn with_session_host_timings(
        adjust: impl FnOnce(&mut Config),
        timings: SessionHostTimings,
    ) -> Self {
        Self::build(adjust, |config| {
            assert!(
                config.listen.local_name().is_none(),
                "a board with waits of its own must not run the name check"
            );
            App::with_session_host_timings(config, timings)
        })
    }

    /// A board whose name check asks as `settings` say, such as a [`StandInResponder`].
    pub fn with_name_check(adjust: impl FnOnce(&mut Config), settings: NameCheckSettings) -> Self {
        Self::build(adjust, |config| App::with_name_check(config, settings))
    }

    /// A board with push notifications on, which sends to `stand_in` and takes its word on the
    /// user's presence.
    pub fn with_push(adjust: impl FnOnce(&mut Config), stand_in: &PushStandIn) -> Self {
        Self::build(
            |config| {
                let private_directory = config.state_dir.join("private");
                config.push.notifications = PushNotifications::On { private_directory };
                adjust(config);
            },
            |config| stand_in.app(config),
        )
    }

    /// A board whose pairing codes and terminal tickets expire by `clock`.
    ///
    /// As with [`Harness::with_start`], the configuration must have no local name.
    pub fn with_pairing_clock(clock: &PairingClockByHand) -> Self {
        Self::build(
            |_| {},
            |config| {
                assert!(
                    config.listen.local_name().is_none(),
                    "a board with a clock of its own must not run the name check"
                );
                clock.app(config)
            },
        )
    }

    /// A board that goes by `clock`.
    ///
    /// As with [`Harness::with_start`], the configuration must have no local name.
    pub fn with_wall_clock(adjust: impl FnOnce(&mut Config), clock: &WallClockByHand) -> Self {
        Self::build(adjust, |config| app_by(clock, config))
    }

    /// A board that refreshes its pull requests as `settings` say. Every other one is given a `gh`
    /// that does not exist.
    pub fn with_pull_request_refresh(settings: PullRequestRefreshSettings) -> Self {
        Self::new().asking_github(settings)
    }

    /// The same board, which asks GitHub as `settings` say.
    pub fn asking_github(mut self, settings: PullRequestRefreshSettings) -> Self {
        self.app = self.app.refreshing_pull_requests(settings);
        self
    }

    /// A board that reads the usage as `settings` say, if `adjust` switches that on. Every other
    /// one is given a `systemd-run` and a `systemctl` that do not exist.
    pub fn with_usage_runs(adjust: impl FnOnce(&mut Config), settings: UsageRunSettings) -> Self {
        let mut harness = Self::with_config(adjust);
        harness.app = harness.app.running_usage_with(settings);
        harness
    }

    /// A board that reads the CPU and memory as `settings` say. Every other one is given files
    /// that do not exist.
    pub fn with_machine_files(adjust: impl FnOnce(&mut Config), settings: MachineSettings) -> Self {
        let mut harness = Self::with_config(adjust);
        harness.app = harness.app.reading_machine_with(settings);
        harness
    }

    /// The same board, looked through for input to type every `interval`.
    pub fn sweeping_every(mut self, interval: Duration) -> Self {
        self.app = self.app.sweeping_every(interval);
        self
    }

    /// The same board, with the titles of its sessions read every `interval`.
    pub fn reading_titles_every(mut self, interval: Duration) -> Self {
        self.app = self.app.reading_titles_every(interval);
        self
    }

    /// A new application over the same state directory, as after a restart of the server.
    pub fn restarted(self, adjust: impl FnOnce(&mut Config)) -> Self {
        let Self { dir, app, .. } = self;
        drop(app);
        Self::build_in(dir, adjust, |config| {
            App::with_name_check(config, unanswered_name_check())
        })
    }

    /// As [`Harness::restarted`], for a board that starts sessions as [`Harness::with_start`] says.
    pub fn restarted_with_start(
        self,
        adjust: impl FnOnce(&mut Config),
        launcher: impl Into<PathBuf>,
        timings: StartTimings,
    ) -> Self {
        let Self { dir, app, .. } = self;
        drop(app);
        Self::build_in(dir, adjust, |config| {
            starting_app(config, launcher, timings)
        })
    }

    /// As [`Harness::restarted`], for a board as [`Harness::with_wall_clock`] makes it.
    pub fn restarted_with_wall_clock(
        self,
        adjust: impl FnOnce(&mut Config),
        clock: &WallClockByHand,
    ) -> Self {
        let Self { dir, app, .. } = self;
        drop(app);
        Self::build_in(dir, adjust, |config| app_by(clock, config))
    }

    fn build(adjust: impl FnOnce(&mut Config), app: impl FnOnce(Config) -> App) -> Self {
        let dir = tempfile::tempdir().expect("a temporary state directory");
        Self::build_in(dir, adjust, app)
    }

    fn build_in(
        dir: TempDir,
        adjust: impl FnOnce(&mut Config),
        app: impl FnOnce(Config) -> App,
    ) -> Self {
        let mut config = Config {
            state_dir: dir.path().to_owned(),
            port: PORT,
            projects_dir: dir.path().join("projects"),
            deploy_owners: BTreeSet::from(["acmegroup".to_owned()]),
            listen: ListenAddresses::default(),
            control_sockets: None,
            search_path: None,
            start: StartSettings::defaults(None),
            push: PushSettings::defaults(Some(dir.path().join("private"))),
            usage: UsageSettings::defaults(),
            task_activity: TaskActivitySetting::default(),
            changes_deny: DenyList::default(),
            tag_edge: true,
            deploy_follow: true,
        };
        adjust(&mut config);
        let no_user_of_git = ReadSettings {
            user_configuration: UserConfiguration {
                home: Some(dir.path().join("home")),
                config_home: None,
            },
            ..ReadSettings::default()
        };
        let no_gh = PullRequestRefreshSettings {
            github: GithubSettings {
                program: dir.path().join("no-gh").into(),
                ..GithubSettings::default()
            },
            ..PullRequestRefreshSettings::default()
        };
        let missing = |program| {
            let path = dir.path().join(program);
            path.to_str().expect("a UTF-8 path").to_owned()
        };
        let no_user_manager = UsageRunSettings {
            systemd_run: missing("no-systemd-run"),
            systemctl: missing("no-systemctl"),
            ..UsageRunSettings::default()
        };
        let no_machine_files = no_machine_files(dir.path());
        let app = app(config)
            .refreshing_pull_requests(no_gh)
            .running_usage_with(no_user_manager)
            .reading_machine_with(no_machine_files)
            .reading_repositories_with(no_user_of_git);
        Self {
            dir,
            app,
            port: PORT,
        }
    }

    /// Serves the application over a real socket, which an upgrade to a WebSocket needs.
    pub async fn serve(&self) -> Served {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("a free loopback port");
        let address = listener.local_addr().expect("a bound address");
        let service = self
            .app
            .router()
            .into_make_service_with_connect_info::<SocketAddr>();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, service).await;
        });
        Served { address, task }
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    pub fn write_board(&self, sid: &str, board: &Value) {
        self.write_board_text(sid, &to_file_text(board));
    }

    pub fn write_board_text(&self, sid: &str, text: &str) {
        let boards = self.path("boards");
        fs::create_dir_all(&boards).expect("boards directory");
        fs::write(boards.join(format!("{sid}.json")), text).expect("board file");
    }

    pub fn read_board(&self, sid: &str) -> Value {
        let text =
            fs::read_to_string(self.path(&format!("boards/{sid}.json"))).expect("board file");
        serde_json::from_str(&text).expect("board JSON")
    }

    /// Changes the board file of the session as `change` does, and answers what `change` does.
    pub fn change_board<T>(&self, sid: &str, change: impl FnOnce(&mut Board) -> T) -> T {
        let mut board = Board::from_value(self.read_board(sid)).expect("a board");
        let answer = change(&mut board);
        self.write_board(sid, &serde_json::to_value(&board).expect("board JSON"));
        answer
    }

    /// The events recorded so far, oldest first.
    pub fn events(&self) -> Vec<Value> {
        match fs::read_to_string(self.path("events.jsonl")) {
            Ok(text) => text
                .lines()
                .map(|line| serde_json::from_str(line).expect("event JSON"))
                .collect(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("event log: {error}"),
        }
    }

    pub async fn send(&self, mut request: Request<Body>) -> Reply {
        if request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .is_none()
        {
            request
                .extensions_mut()
                .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 47434))));
        }
        self.send_as_is(request).await
    }

    /// Sends the request with the peer address it has, also when it has none.
    pub async fn send_as_is(&self, request: Request<Body>) -> Reply {
        let response = self
            .app
            .router()
            .oneshot(request)
            .await
            .expect("the service never fails");
        let (parts, body) = response.into_parts();
        Reply {
            status: parts.status,
            headers: parts.headers,
            body: to_bytes(body, usize::MAX).await.expect("a body").to_vec(),
        }
    }

    /// Sends the request as one that came over the owner's channel, so without a peer address.
    pub async fn send_over_owners_channel(&self, mut request: Request<Body>) -> Reply {
        request.extensions_mut().insert(OwnersChannel);
        self.send_as_is(request).await
    }

    /// As [`Harness::post`], over the owner's channel.
    pub async fn post_over_owners_channel(&self, path: &str, body: &Value) -> Reply {
        self.send_over_owners_channel(self.json(Method::POST, path, body))
            .await
    }

    pub async fn get(&self, path: &str) -> Reply {
        self.send(
            self.request(Method::GET, path)
                .body(Body::empty())
                .expect("request"),
        )
        .await
    }

    pub async fn post(&self, path: &str, body: &Value) -> Reply {
        self.send(self.json(Method::POST, path, body)).await
    }

    pub async fn patch(&self, path: &str, body: &Value) -> Reply {
        self.send(self.json(Method::PATCH, path, body)).await
    }

    fn json(&self, method: Method, path: &str, body: &Value) -> Request<Body> {
        self.request(method, path)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("request")
    }

    /// A request to the board under its own address, to add headers and a body to.
    pub fn request(&self, method: Method, path: &str) -> axum::http::request::Builder {
        Self::request_to(&format!("127.0.0.1:{}", self.port), method, path)
    }

    /// A request to the board under another `Host`.
    pub fn request_to(host: &str, method: Method, path: &str) -> axum::http::request::Builder {
        Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, host)
    }
}

fn starting_app(config: Config, launcher: impl Into<PathBuf>, timings: StartTimings) -> App {
    assert!(
        config.listen.local_name().is_none(),
        "a board that starts sessions must not run the name check"
    );
    App::with_start_timings(config, launcher, timings)
}

fn app_by(clock: &WallClockByHand, config: Config) -> App {
    assert!(
        config.listen.local_name().is_none(),
        "a board with a clock of its own must not run the name check"
    );
    clock.app(config)
}

/// Settings that read the CPU and memory of nothing: `directory` has none of their files, and
/// there is no runtime directory.
pub fn no_machine_files(directory: &Path) -> MachineSettings {
    MachineSettings {
        stat_file: directory.join("no-stat"),
        meminfo_file: directory.join("no-meminfo"),
        proc_directory: directory.join("no-proc"),
        control_groups: directory.join("no-control-groups"),
        runtime_directory: None,
        ..MachineSettings::default()
    }
}

/// Stops the test unless `directory` really lies below the directory for temporary files.
pub fn assert_is_temporary(directory: &Path) {
    let temporary = fs::canonicalize(std::env::temp_dir()).expect("a temporary directory");
    let directory = fs::canonicalize(directory).expect("a directory");
    assert!(
        directory.starts_with(&temporary) && directory != temporary,
        "{} is not below {}",
        directory.display(),
        temporary.display()
    );
}

/// Name-check settings that ask a loopback port on which nothing answers, so that no test sends
/// to the mDNS group.
pub fn unanswered_name_check() -> NameCheckSettings {
    let socket = StdUdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback UDP socket");
    let port = socket.local_addr().expect("a bound socket").port();
    NameCheckSettings {
        destination: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
        ..NameCheckSettings::default()
    }
}

/// An mDNS responder on loopback that answers every query with fixed addresses, or never answers,
/// and counts the queries.
pub struct StandInResponder {
    destination: SocketAddrV4,
    queries: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl StandInResponder {
    /// A responder that answers the name in every query with `addresses`.
    pub async fn answering(addresses: Vec<IpAddr>) -> Self {
        Self::start(Some(addresses)).await
    }

    /// A responder that receives queries and never answers.
    pub async fn silent() -> Self {
        Self::start(None).await
    }

    async fn start(answers: Option<Vec<IpAddr>>) -> Self {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("a loopback UDP socket");
        let SocketAddr::V4(destination) = socket.local_addr().expect("a bound socket") else {
            unreachable!("bound to an IPv4 address");
        };
        let queries = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&queries);
        let task = tokio::spawn(async move {
            let mut buffer = vec![0; 512];
            while let Ok((length, sender)) = socket.recv_from(&mut buffer).await {
                counted.fetch_add(1, Ordering::SeqCst);
                if let Some(addresses) = &answers {
                    let response = response(&buffer[..length], addresses);
                    let _ = socket.send_to(&response, sender).await;
                }
            }
        });
        Self {
            destination,
            queries,
            task,
        }
    }

    /// Where to send queries to it.
    pub fn destination(&self) -> SocketAddrV4 {
        self.destination
    }

    /// How many queries have arrived.
    pub fn queries(&self) -> usize {
        self.queries.load(Ordering::SeqCst)
    }
}

impl Drop for StandInResponder {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The response to `query`, which has one question: its ID and question echoed, with one answer
/// per address for the name of the question.
fn response(query: &[u8], addresses: &[IpAddr]) -> Vec<u8> {
    const NAME_OF_THE_QUESTION: [u8; 2] = [0xc0, 0x0c];
    const CLASS_IN: u16 = 1;
    const TTL: u32 = 10;
    let mut packet = query.to_vec();
    packet[2..4].copy_from_slice(&0x8400u16.to_be_bytes());
    let count = u16::try_from(addresses.len()).expect("a few addresses");
    packet[6..8].copy_from_slice(&count.to_be_bytes());
    for address in addresses {
        let (record_type, data): (u16, Vec<u8>) = match address {
            IpAddr::V4(address) => (1, address.octets().to_vec()),
            IpAddr::V6(address) => (28, address.octets().to_vec()),
        };
        packet.extend_from_slice(&NAME_OF_THE_QUESTION);
        packet.extend_from_slice(&record_type.to_be_bytes());
        packet.extend_from_slice(&CLASS_IN.to_be_bytes());
        packet.extend_from_slice(&TTL.to_be_bytes());
        let length = u16::try_from(data.len()).expect("a short address");
        packet.extend_from_slice(&length.to_be_bytes());
        packet.extend_from_slice(&data);
    }
    packet
}

/// What the server logged, as bare messages, of every test in this process.
pub fn logged() -> String {
    String::from_utf8(captured().lock().expect("log buffer").clone()).expect("UTF-8 log")
}

/// Starts capturing log events; a server task runs on another thread than the test, so the
/// capture is global.
pub fn capture_logs() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        tracing_subscriber::fmt()
            .with_writer(Capture)
            .with_ansi(false)
            .without_time()
            .with_level(false)
            .with_target(false)
            .init();
    });
}

fn captured() -> &'static Arc<Mutex<Vec<u8>>> {
    static BUFFER: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    BUFFER.get_or_init(Arc::default)
}

struct Capture;

struct CaptureWriter;

impl MakeWriter<'_> for Capture {
    type Writer = CaptureWriter;

    fn make_writer(&self) -> CaptureWriter {
        CaptureWriter
    }
}

impl io::Write for CaptureWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        captured()
            .lock()
            .expect("log buffer")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn page_build() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist")
}

/// The names of the files of the page build, relative to it.
pub fn page_build_names() -> Vec<String> {
    let root = page_build();
    let mut names = Vec::new();
    let mut directories = vec![root.clone()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).expect("a directory of the page build") {
            let path = entry.expect("an entry of the page build").path();
            if path.is_dir() {
                directories.push(path);
            } else {
                let name = path.strip_prefix(&root).expect("a path in the page build");
                names.push(name.to_str().expect("a name in UTF-8").to_owned());
            }
        }
    }
    names
}

pub fn page_build_file(name: &str) -> Vec<u8> {
    fs::read(page_build().join(name)).expect("a file of the page build")
}
