//! A fake checkout with its own board server endpoint, and the `agent-board` binary run inside
//! it through the checkout's `bin/agent-board` shim, as sessions run it. Every board gets a free
//! port, a state directory and a home directory of its own, so none of them can reach a board
//! that is in use.
//!
//! A board made with [`Board::new`] is on the host, and its server is a stand-in for the board's
//! systemd user service, which `sb` starts through `systemctl --user`. A board made with
//! [`Board::serving`] runs the server itself, as the binary's `serve` command, and is driven over
//! HTTP and through the CLI, as the page and the sessions drive it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod cli;
mod deploy_hub;
mod failing_programs;
mod fake_server;
mod fixtures;
mod http;
mod listening;
mod relay;
mod service;
mod temporary;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::iter;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use assert_cmd::Command;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::json;
use tempfile::TempDir;
use ureq::Agent;

pub use failing_programs::write_failing_programs;
pub use fake_server::FakeServer;
pub use fixtures::{entry_id, pull_url, wait_until};
pub use http::{Asked, agent};
pub use listening::Listening;
pub use relay::Relay;
pub use service::TEST_SERVICE;
pub use temporary::{assert_temporary, assert_temporary_board};

use deploy_hub::StandInHost;
use service::StandIn;

pub const DEPLOY_OWNER: &str = "acmegroup";
pub const START_TIMEOUT: Duration = Duration::from_secs(5);
/// Far longer than the server takes to do what a request set off.
pub const REPORT_TIMEOUT: Duration = Duration::from_secs(6);
/// What "at once" may take on a busy machine: far less than any wait, pause or poll it is told from.
pub const AT_ONCE: Duration = Duration::from_secs(2);

const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(20);
/// How often a board's first server is started on a fresh port when its port was taken.
const FIRST_START_ATTEMPTS: u32 = 5;
/// How long a restarted server waits for its port to be released.
const PORT_RELEASE_TIMEOUT: Duration = Duration::from_secs(2);
const PORT_TAKEN: &str = "cannot listen on 127.0.0.1:";
const LOWEST_PORT: u16 = 10_000;
const DEFAULT_EPHEMERAL_LOW: u16 = 32_768;
const FREE_PORT_CANDIDATES: u32 = 1_000;
/// The port of the board in use, which no test may take.
const LIVE_PORT: u16 = 7433;

/// What a run of the binary left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    /// The output of a run that ended with `code`, wrote `stdout` and no error.
    pub fn of(code: i32, stdout: &str) -> Self {
        Self {
            code: Some(code),
            stdout: stdout.to_owned(),
            stderr: String::new(),
        }
    }
}

/// Who runs a board's server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Runner {
    /// The stand-in service, which `sb` starts on the host through `systemctl --user`.
    Service,
    /// Nobody: the board has its own state directory and port and no service.
    Nobody,
    /// The test, as a child process of its own.
    Test,
}

pub struct Board {
    checkout: TempDir,
    state: TempDir,
    home: TempDir,
    /// Under the system's temporary directory, which keeps socket paths short.
    runtime: TempDir,
    stand_in: StandIn,
    /// Holds the failing programs alone: `tools` is not on every board's `PATH`.
    failing: TempDir,
    pub port: u16,
    /// Set on top of the defaults of every run of the binary, the server included.
    extra_env: Vec<(String, String)>,
    runner: Runner,
    server: RefCell<Option<Child>>,
    /// Held for the rest of the test, which is what keeps the sessions running.
    lifelines: RefCell<Vec<File>>,
    /// The stand-in session hosts of the sessions that have one, by the session's id.
    hosts: RefCell<BTreeMap<String, StandInHost>>,
    agent: Agent,
}

impl Board {
    /// A board on the host whose server is the stand-in service: nothing runs until something
    /// starts the service.
    pub fn new() -> Self {
        Self::run_by(Runner::Service)
    }

    /// A board with its own state directory and port and no service, whose server nobody starts.
    pub fn without_service() -> Self {
        Self::run_by(Runner::Nobody)
    }

    /// A board that runs its own server, with no service to start one.
    pub fn serving() -> Self {
        Self::serving_with(&[])
    }

    /// A serving board whose server and every run of the binary have `env` on top of the
    /// defaults of a deploy hub test. A later pair for the same name wins.
    pub fn serving_with(env: &[(&str, &str)]) -> Self {
        let mut board = Self::run_by(Runner::Test);
        board.extra_env = [("AGENT_BOARD_DEPLOY_OWNERS", DEPLOY_OWNER)]
            .iter()
            .chain(env)
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        let mut attempts = 1;
        loop {
            match board.launch() {
                Launch::Answers => return board,
                Launch::PortTaken if attempts < FIRST_START_ATTEMPTS => {
                    attempts += 1;
                    board.port = free_port();
                }
                Launch::PortTaken | Launch::Failed => board.fail_to_start(),
            }
        }
    }

    fn run_by(runner: Runner) -> Self {
        let checkout = temp_dir();
        let root = checkout.path();
        fs::create_dir(root.join(".bin")).expect("the .bin directory");
        fs::create_dir(root.join("bin")).expect("the bin directory");
        let binary = assert_cmd::cargo::cargo_bin!("agent-board");
        let link = root.join(".bin/agent-board");
        if fs::hard_link(binary, &link).is_err() {
            fs::copy(binary, &link).expect("a copy of the binary");
        }
        copy_from_workspace("bin/agent-board", &root.join("bin"));
        let state = temp_dir();
        let stand_in = StandIn::new(temp_dir(), root, state.path());
        let failing = temp_dir();
        write_failing_programs(failing.path());
        Self {
            checkout,
            state,
            home: temp_dir(),
            runtime: TempDir::new().expect("a runtime directory"),
            stand_in,
            failing,
            port: free_port(),
            extra_env: Vec::new(),
            runner,
            server: RefCell::new(None),
            lifelines: RefCell::new(Vec::new()),
            hosts: RefCell::default(),
            agent: http::agent(),
        }
    }

    pub fn checkout(&self) -> &Path {
        self.checkout.path()
    }

    pub fn state(&self) -> &Path {
        self.state.path()
    }

    pub fn home(&self) -> &Path {
        self.home.path()
    }

    /// The runtime directory of every run of the binary, the server included.
    pub fn runtime(&self) -> PathBuf {
        self.extra_env
            .iter()
            .rev()
            .find(|(name, _)| name == "AGENT_BOARD_RUNTIME_DIR")
            .map_or_else(
                || self.runtime.path().to_owned(),
                |(_, value)| PathBuf::from(value),
            )
    }

    /// The socket of the owner's channel, which a running server has.
    pub fn owners_channel(&self) -> PathBuf {
        self.runtime()
            .join(format!("agent-board/owner-{}.channel", self.port))
    }

    /// The checkout's `bin/agent-board`, which every run of the binary goes through.
    pub fn entry(&self) -> PathBuf {
        self.checkout().join("bin/agent-board")
    }

    pub fn state_file(&self, name: &str) -> PathBuf {
        self.state().join(name)
    }

    pub fn sb(&self, args: &[&str]) -> Output {
        self.sb_with(args, "", &[])
    }

    /// Runs the binary with the given standard input and extra environment variables on top of
    /// the board's own. Nothing else of the test's environment but `PATH` reaches it.
    pub fn sb_with(&self, args: &[&str], stdin: &str, extra_env: &[(&str, &str)]) -> Output {
        let mut command = self.command(args);
        command.envs(extra_env.iter().copied());
        assert_temporary_board(&command);
        let mut command = Command::from_std(command);
        command.write_stdin(stdin).timeout(Duration::from_secs(60));
        let output = command.output().expect("the binary runs");
        Output {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("UTF-8 on stdout"),
            stderr: String::from_utf8(output.stderr).expect("UTF-8 on stderr"),
        }
    }

    /// Runs the binary like [`Board::sb_with`], but cut off from the test run's process tree: it
    /// is started through `setsid -f`, so once `setsid` has ended its ancestors are only the
    /// process that adopts it and the ones above that. For a command that looks at the processes
    /// above it, which must not see the test run's own (a `claude` running the tests).
    pub fn sb_detached(&self, args: &[&str], stdin: &str, extra_env: &[(&str, &str)]) -> Output {
        self.sb_detached_under(&[], args, stdin, extra_env)
    }

    /// Runs the binary like [`Board::sb_detached`], as the command line `wrappers`, outermost
    /// first, end with: each wrapper is a program that runs the rest of its arguments, so it is a
    /// process above the binary.
    pub fn sb_detached_under(
        &self,
        wrappers: &[&Path],
        args: &[&str],
        stdin: &str,
        extra_env: &[(&str, &str)],
    ) -> Output {
        const SCRIPT: &str = r#"dir=$1; shift; "$@" <"$dir/stdin" >"$dir/stdout" 2>"$dir/stderr"; echo "$?" >"$dir/status.part"; mv "$dir/status.part" "$dir/status""#;
        let dir = temp_dir();
        fs::write(dir.path().join("stdin"), stdin).expect("the standard input is written");
        let mut command = self.command(args);
        command.envs(extra_env.iter().copied());
        assert_temporary_board(&command);
        let status = std::process::Command::new("setsid")
            .env_clear()
            .envs(
                command
                    .get_envs()
                    .filter_map(|(name, value)| value.map(|value| (name, value))),
            )
            .args(["-f", "sh", "-c", SCRIPT, "sh"])
            .arg(dir.path())
            .args(wrappers)
            .arg(command.get_program())
            .args(command.get_args())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("setsid runs");
        assert!(status.success(), "setsid failed: {status}");
        let status_file = dir.path().join("status");
        assert!(
            wait_until(Duration::from_secs(60), || status_file.exists()),
            "the detached run did not end within 60 s"
        );
        let read = |name: &str| {
            String::from_utf8(fs::read(dir.path().join(name)).expect("the output is kept"))
                .unwrap_or_else(|_| panic!("UTF-8 on {name}"))
        };
        Output {
            code: Some(read("status").trim().parse().expect("an exit status")),
            stdout: read("stdout"),
            stderr: read("stderr"),
        }
    }

    /// The binary with the board's environment, for a test that runs it in the background.
    pub fn command(&self, args: &[&str]) -> std::process::Command {
        let mut command = std::process::Command::new(self.entry());
        command
            .args(args)
            .env_clear()
            .env("PATH", self.path())
            .env("HOME", self.home())
            .env("AGENT_BOARD_STATE", self.state())
            .env("AGENT_BOARD_PRIVATE_DIR", self.home().join("private"))
            .env("AGENT_BOARD_PORT", self.port.to_string())
            .env("AGENT_BOARD_RUNTIME_DIR", self.runtime.path())
            .env(
                "AGENT_BOARD_PROJECTS_DIR",
                self.home().join(".claude/projects"),
            );
        if self.runner == Runner::Service {
            command.env("AGENT_BOARD_SERVICE", TEST_SERVICE);
        }
        command.envs(self.extra_env.iter().map(|(name, value)| (name, value)));
        assert_temporary_board(&command);
        command
    }

    /// The test's `PATH`, behind the directory of the failing programs and, ahead of that one on a
    /// board whose server is the service, the `systemctl` stand-in's.
    fn path(&self) -> OsString {
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let tools = (self.runner == Runner::Service).then(|| self.tools().to_owned());
        let directories = tools
            .into_iter()
            .chain(iter::once(self.failing.path().to_owned()))
            .chain(std::env::split_paths(&inherited));
        std::env::join_paths(directories).expect("a PATH")
    }

    /// The directory of the `systemctl` stand-in and of what it keeps.
    pub fn tools(&self) -> &Path {
        self.stand_in.dir()
    }

    /// The arguments of every run of the stand-in, one line each.
    pub fn systemctl_calls(&self) -> Vec<String> {
        self.stand_in.calls()
    }

    /// Makes every later start of the service fail with `stderr`.
    pub fn service_fails_to_start(&self, stderr: &str) {
        self.stand_in.fail_start(stderr);
    }

    /// Makes every later start of the service succeed without starting a server.
    pub fn service_starts_nothing(&self) {
        self.stand_in.start_nothing();
    }

    /// Starts the board's own server and waits until it answers. A restart after
    /// [`Board::stop_serving`] keeps the port and the state the first server left, and waits for
    /// the port to be released if it is still in use.
    pub fn start_serving(&self) {
        let deadline = Instant::now() + PORT_RELEASE_TIMEOUT;
        loop {
            match self.launch() {
                Launch::Answers => return,
                Launch::PortTaken if Instant::now() < deadline => sleep(POLL),
                Launch::PortTaken | Launch::Failed => self.fail_to_start(),
            }
        }
    }

    fn launch(&self) -> Launch {
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.state_file("server.log"))
            .expect("the server log");
        let logged_before = self.server_log().len();
        let child = self
            .command(&["serve"])
            .stdin(Stdio::null())
            .stdout(log.try_clone().expect("a second handle of the log"))
            .stderr(log)
            .spawn()
            .expect("the server starts");
        *self.server.borrow_mut() = Some(child);
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if self.is_healthy() {
                return Launch::Answers;
            }
            let ended = self
                .server
                .borrow_mut()
                .as_mut()
                .and_then(|server| server.try_wait().expect("the server's status"));
            if ended.is_some() {
                self.server.borrow_mut().take();
                let log = self.server_log();
                let logged = log.get(logged_before..).unwrap_or_default();
                return if logged.contains(PORT_TAKEN) {
                    Launch::PortTaken
                } else {
                    Launch::Failed
                };
            }
            if Instant::now() >= deadline {
                return Launch::Failed;
            }
            sleep(POLL);
        }
    }

    fn fail_to_start(&self) -> ! {
        self.kill_server();
        panic!("the board server did not start: {}", self.server_log());
    }

    /// Ends the board's own server with SIGTERM, as a session's machine does, and waits for it.
    pub fn stop_serving(&self) {
        let Some(mut server) = self.server.borrow_mut().take() else {
            return;
        };
        let _ = kill_process(Pid::from_child(&server), Signal::TERM);
        let deadline = Instant::now() + START_TIMEOUT;
        while server.try_wait().expect("the server's status").is_none() {
            if Instant::now() >= deadline {
                let _ = server.kill();
                let _ = server.wait();
                return;
            }
            sleep(POLL);
        }
    }

    /// What the server wrote while it ran, empty if it never did.
    pub fn server_log(&self) -> String {
        fs::read_to_string(self.state_file("server.log")).unwrap_or_default()
    }

    fn is_healthy(&self) -> bool {
        matches!(
            self.request("GET", "/health", &[], ""),
            Ok((200, text)) if serde_json::from_str(&text).ok() == Some(json!({"service": "session-board"}))
        )
    }

    fn kill_server(&self) {
        if let Some(mut server) = self.server.borrow_mut().take() {
            let _ = server.kill();
            let _ = server.wait();
        }
    }

    /// Whether anything accepts connections on the board's port.
    pub fn answers(&self) -> bool {
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok()
    }

    /// Replaces what differs from run to run with fixed placeholders.
    pub fn redact(&self, text: &str) -> String {
        text.replace(&path_text(self.checkout()), "[checkout]")
            .replace(&path_text(self.state()), "[state]")
            .replace(&path_text(self.home()), "[home]")
            .replace(&path_text(self.tools()), "[tools]")
            .replace(&self.port.to_string(), "[port]")
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        self.stop_serving();
        // A server that a command or the stand-in started is no child of the test: it is asked to
        // shut down, and the stand-in's is killed if that did not end it.
        if self.is_healthy() {
            let _ = self.request(
                "POST",
                "/api/shutdown",
                &[("Content-Type", "application/json")],
                "{}",
            );
            wait_until(STOP_TIMEOUT, || !self.answers());
        }
        if self.runner == Runner::Service {
            self.stand_in.kill_server();
        }
        // The log goes with the test's directory.
        if std::thread::panicking() {
            eprintln!("The log of the board server:\n{}", self.server_log());
        }
    }
}

/// How a start of the board's own server ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Launch {
    Answers,
    PortTaken,
    Failed,
}

fn path_text(path: &Path) -> String {
    path.to_str().expect("a UTF-8 path").to_owned()
}

/// Under the target directory, so that the binary can be hard-linked into it.
fn temp_dir() -> TempDir {
    TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("a temporary directory")
}

fn copy_from_workspace(relative: &str, into: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    let name = source.file_name().expect("a file name");
    fs::copy(&source, into.join(name)).expect("a copy of the workspace file");
}

/// A port that nothing listens on, for a server that the test starts later.
///
/// The kernel hands out ports of its ephemeral range as the local end of every outgoing
/// connection, so one of them can be taken between this check and the server's bind. Below the
/// range only a listener takes a port. Against the tests running beside this one, the port is
/// reserved until this test's process ends: one of them could otherwise draw it as well, and send
/// its requests to this test's server.
pub fn free_port() -> u16 {
    let low = ephemeral_low();
    assert!(
        low > LOWEST_PORT,
        "the ephemeral port range starts at {low}, which leaves no port from {LOWEST_PORT} below it"
    );
    let seed = RandomState::new();
    (0..FREE_PORT_CANDIDATES)
        .map(|attempt| {
            let mut hasher = seed.build_hasher();
            hasher.write_u32(attempt);
            let offset = hasher.finish() % u64::from(low - LOWEST_PORT);
            LOWEST_PORT + u16::try_from(offset).expect("an offset below the range")
        })
        .find(|&port| {
            port != LIVE_PORT
                && reserve(port)
                && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
        })
        .expect("a free port below the ephemeral range")
}

/// The file whose lock reserves `port` for one test process.
pub fn port_lock_path(port: u16) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("port-{port}.lock"))
}

fn reserve(port: u16) -> bool {
    static RESERVED: Mutex<Vec<File>> = Mutex::new(Vec::new());
    let Ok(file) = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(port_lock_path(port))
    else {
        return false;
    };
    let locked = file.try_lock().is_ok();
    if locked {
        RESERVED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(file);
    }
    locked
}

/// The first port of the kernel's ephemeral range.
pub fn ephemeral_low() -> u16 {
    fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range")
        .ok()
        .and_then(|range| range.split_whitespace().next()?.parse().ok())
        .unwrap_or(DEFAULT_EPHEMERAL_LOW)
}
