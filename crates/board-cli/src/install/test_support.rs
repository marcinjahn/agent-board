//! Temporary homes, checkouts, stand-in programs and a stub board server for the tests of
//! `install`. Nothing here reads the process environment, and every port is one the test picked.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use board_core::config::BOARD_NAME;
use board_session_host::socket_dir::SocketDirectory;
use tempfile::TempDir;

use super::InstallContext;
use crate::service::Systemctl;

pub const OLD_COMMAND: &str = "~/.claude/skills/board/bin/session-board";

/// A settings file in the shape Claude Code writes it, with hooks that are not the board's
/// around the board's two.
pub fn settings_text(old_command: &str) -> String {
    format!(
        r#"{{
  "$schema": "https://json.schemastore.org/claude-code-settings.json",
  "model": "opus",
  "hooks": {{
    "SessionStart": [
      {{
        "hooks": [
          {{
            "type": "command",
            "command": "~/bin/other-start",
            "timeout": 5
          }}
        ]
      }},
      {{
        "matcher": "resume",
        "hooks": [
          {{
            "type": "command",
            "command": "{old_command} relink",
            "timeout": 10
          }}
        ]
      }}
    ],
    "SessionEnd": [
      {{
        "hooks": [
          {{
            "type": "command",
            "command": "{old_command} ended",
            "timeout": 10
          }}
        ]
      }}
    ],
    "Stop": [
      {{
        "hooks": [
          {{
            "type": "command",
            "command": "~/.claude/skills/board/bin/session-board stop-like"
          }}
        ]
      }}
    ]
  }},
  "permissions": {{
    "allow": [
      "Bash(ls:*)"
    ]
  }}
}}
"#
    )
}

/// The head of `deploy-watch`'s test support, with the line that loads the board's test support.
pub const DEPLOY_WATCH_SUPPORT_TEXT: &str = r#"HERE = Path(__file__).resolve().parent
DEPLOY_WATCH = HERE.parent / "bin" / "deploy-watch"

# The board's tests are no package, and their module has the name of this one.
_board_support = importlib.util.spec_from_file_location("board_test_support", HERE.parent.parent / "board" / "tests" / "support.py")
board_support = importlib.util.module_from_spec(_board_support)
_board_support.loader.exec_module(board_support)
"#;

/// A `systemctl` stand-in that records its arguments, one call per line, and keeps each
/// unit's state in marker files beside itself: `enabled-<unit>`, and `active-<unit>` holding the
/// time of the last start in nanoseconds since the epoch. As with the real one, a unit without a
/// file cannot be started. A file `fail-<subcommand>` makes that subcommand print the file's text
/// to stderr and fail.
const SYSTEMCTL_SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/systemctl.log"
if [ -e "$here/fail-$2" ]; then
    cat "$here/fail-$2" >&2
    exit 1
fi
for unit; do :; done
case "$2" in
    is-active) [ -e "$here/active-$unit" ] || exit 3 ;;
    is-enabled) [ -e "$here/enabled-$unit" ] || exit 1 ;;
    enable) touch "$here/enabled-$unit" ;;
    disable) rm "$here/enabled-$unit" ;;
    stop) rm "$here/active-$unit" ;;
    start)
        [ -e "$here/../config/systemd/user/$unit" ] || exit 5
        date +%s%N > "$here/active-$unit" ;;
    restart) date +%s%N > "$here/active-$unit" ;;
esac
"#;

/// A temporary home next to a checkout, which is inside the home or outside it, with its own
/// state directory, configuration home and a stand-in for `systemctl`.
pub struct Fixture {
    root: TempDir,
    tools: PathBuf,
    pub ctx: InstallContext,
}

impl Fixture {
    /// A home holding only the empty `.claude` directory, and a checkout in `~/code/board`.
    pub fn bare(port: u16) -> Self {
        let root = TempDir::new().unwrap();
        let home = root.path().join("home");
        let repo_root = home.join("code/board");
        Self::build(root, home, repo_root, port)
    }

    /// As [`Fixture::bare`], with the checkout outside the home.
    pub fn with_checkout_outside_home(port: u16) -> Self {
        let root = TempDir::new().unwrap();
        let home = root.path().join("home");
        let repo_root = root.path().join("checkout");
        Self::build(root, home, repo_root, port)
    }

    fn build(root: TempDir, home: PathBuf, repo_root: PathBuf, port: u16) -> Self {
        let tools = root.path().join("tools");
        fs::create_dir_all(&tools).unwrap();
        let systemctl = tools.join("systemctl");
        write_program(&systemctl, SYSTEMCTL_SCRIPT);
        let state_dir = root.path().join("state");
        let config_home = root.path().join("config");
        let socket_dir = SocketDirectory::new(root.path().join("session-sockets"));
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(repo_root.join("bin")).unwrap();
        fs::create_dir_all(repo_root.join(".bin")).unwrap();
        fs::write(repo_root.join("Cargo.toml"), "").unwrap();
        fs::create_dir_all(repo_root.join("crates/board-cli")).unwrap();
        fs::write(repo_root.join("bin/agent-board"), "#!/bin/sh\n").unwrap();
        fs::write(repo_root.join(".bin/agent-board"), "binary").unwrap();
        let repo_root = fs::canonicalize(repo_root).unwrap();
        let home = fs::canonicalize(home).unwrap();
        Self {
            root,
            tools,
            ctx: InstallContext {
                home,
                repo_root,
                state_dir,
                port,
                socket_dir,
                config_home,
                systemctl: Systemctl::new(systemctl),
                in_cage: false,
            },
        }
    }

    /// As [`Fixture::bare`], with settings that name the old command, and a `deploy-watch` skill
    /// that loads the board's test support through the skill link's path.
    pub fn prepared(port: u16) -> Self {
        let fixture = Self::bare(port);
        fixture.write_settings(&settings_text(OLD_COMMAND));
        fixture.write_deploy_watch(DEPLOY_WATCH_SUPPORT_TEXT);
        fixture
    }

    pub fn write_settings(&self, text: &str) {
        fs::write(self.ctx.settings_path(), text).unwrap();
    }

    pub fn settings(&self) -> String {
        fs::read_to_string(self.ctx.settings_path()).unwrap()
    }

    pub fn write_deploy_watch(&self, text: &str) {
        let path = self.ctx.deploy_watch_test_support_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn deploy_watch(&self) -> String {
        fs::read_to_string(self.ctx.deploy_watch_test_support_path()).unwrap()
    }

    /// The directory that holds everything of the fixture.
    pub fn root(&self) -> &Path {
        self.root.path()
    }

    pub fn installed_binary(&self) -> PathBuf {
        self.ctx.repo_root.join(".bin/agent-board")
    }

    /// Makes `systemctl` exit with a failure after printing `stderr`.
    pub fn fail_systemctl(&mut self, stderr: &str) {
        let program = self.tools_dir().join("failing-systemctl");
        write_program(&program, &failing_script(stderr));
        self.ctx.systemctl = Systemctl::new(program);
    }

    /// Makes `systemctl {subcommand}` exit with a failure after printing `stderr`.
    pub fn fail_systemctl_command(&self, subcommand: &str, stderr: &str) {
        fs::write(
            self.tools_dir().join(format!("fail-{subcommand}")),
            format!("{stderr}\n"),
        )
        .unwrap();
    }

    /// The file whose presence makes the board's unit active; the `systemctl` stand-in's `restart`
    /// creates it.
    pub fn active_marker(&self) -> PathBuf {
        self.active_marker_of(BOARD_NAME)
    }

    /// As [`Fixture::active_marker`], for the unit of an install that goes by `install_name`.
    pub fn active_marker_of(&self, install_name: &str) -> PathBuf {
        self.tools_dir()
            .join(format!("active-{install_name}.service"))
    }

    /// As [`Fixture::active_marker_of`], for the file that makes the unit enabled.
    pub fn enabled_marker_of(&self, install_name: &str) -> PathBuf {
        self.tools_dir()
            .join(format!("enabled-{install_name}.service"))
    }

    /// Makes the unit active, as if a session had started it before.
    pub fn mark_active(&self) {
        fs::write(self.active_marker(), "").unwrap();
    }

    /// Makes the unit enabled, as if an earlier install had enabled it.
    pub fn mark_enabled(&self) {
        fs::write(self.enabled_marker_of(BOARD_NAME), "").unwrap();
    }

    /// When the `systemctl` stand-in last restarted the unit.
    pub fn restarted_at(&self) -> SystemTime {
        let nanos: u64 = fs::read_to_string(self.active_marker())
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        UNIX_EPOCH + Duration::from_nanos(nanos)
    }

    /// Makes `systemctl` a program that does not exist.
    pub fn remove_systemctl(&mut self) {
        self.ctx.systemctl = Systemctl::new(self.tools_dir().join("absent-systemctl"));
    }

    /// The arguments of every `systemctl` call so far, one string per call.
    pub fn systemctl_calls(&self) -> Vec<String> {
        fs::read_to_string(self.tools_dir().join("systemctl.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn tools_dir(&self) -> &Path {
        &self.tools
    }
}

fn failing_script(stderr: &str) -> String {
    format!("#!/bin/sh\necho '{stderr}' >&2\nexit 1\n")
}

fn write_program(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Every file and link below `directory`, with its content or target.
pub fn contents_below(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut contents = BTreeMap::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let metadata = fs::symlink_metadata(&path).unwrap();
        if metadata.is_dir() {
            contents.insert(path.clone(), Vec::new());
            contents.extend(contents_below(&path));
        } else if metadata.is_symlink() {
            let target = fs::read_link(&path).unwrap();
            contents.insert(path, target.into_os_string().into_encoded_bytes());
        } else if metadata.is_file() {
            let content = fs::read(&path).unwrap();
            contents.insert(path, content);
        }
    }
    contents
}

/// Backdates the file's modification time, so that a later rewrite shows.
pub fn backdate(path: &Path) -> std::time::SystemTime {
    let past = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(past)
        .unwrap();
    past
}

pub fn modified(path: &Path) -> std::time::SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

/// A port nothing listens on.
pub fn unused_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Where a request reached the stub server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Port,
    OwnersChannel,
}

/// What the stub server received in one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub way: Way,
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: String,
    pub received_at: SystemTime,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

const HEALTH_BODY: &str = r#"{"service": "session-board"}"#;
const STUB_POLL: Duration = Duration::from_millis(5);
const STUB_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// What a stub board server does with `POST /api/shutdown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnShutdown {
    /// Answers it and stops listening, as a board server does.
    Exit,
    /// Answers it and keeps serving.
    Ignore,
}

/// A board server that answers every `/health` request with the board's health body and every
/// other request with `{"stopping": true}`, and records what it received. It serves until it
/// exits on a shutdown request or is dropped.
pub struct StubServer {
    pub port: u16,
    requests: Arc<Mutex<Vec<Request>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl StubServer {
    /// A server listening on a port of its own from the start.
    pub fn start(on_shutdown: OnShutdown) -> Self {
        let (port, listener) = bind_free_port();
        Self::spawn(port, on_shutdown, move |_| Some(Listeners::port(listener)))
    }

    /// As [`StubServer::start`], with an owner's channel in `directory`.
    pub fn start_with_owners_channel(on_shutdown: OnShutdown, directory: &SocketDirectory) -> Self {
        let (port, listener) = bind_free_port();
        directory.ensure().unwrap();
        let channel = UnixListener::bind(directory.owners_channel_path(port)).unwrap();
        Self::spawn(port, on_shutdown, move |_| {
            Some(Listeners {
                port: listener,
                channel: Some(channel),
            })
        })
    }

    /// A server that starts listening on `port` only once `trigger` exists, as the service's
    /// server appears once `systemctl` has started the unit.
    pub fn start_when(trigger: PathBuf, port: u16, on_shutdown: OnShutdown) -> Self {
        Self::spawn(port, on_shutdown, move |stop| {
            while !stop.load(Ordering::Relaxed) {
                if trigger.exists()
                    && let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
                {
                    return Some(Listeners::port(listener));
                }
                thread::sleep(STUB_POLL);
            }
            None
        })
    }

    fn spawn(
        port: u16,
        on_shutdown: OnShutdown,
        listen: impl FnOnce(&AtomicBool) -> Option<Listeners> + Send + 'static,
    ) -> Self {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = thread::spawn({
            let requests = Arc::clone(&requests);
            let stop = Arc::clone(&stop);
            move || {
                if let Some(listeners) = listen(&stop) {
                    serve(&listeners, &stop, on_shutdown, &requests);
                }
            }
        });
        Self {
            port,
            requests,
            stop,
            thread: Some(thread),
        }
    }

    /// The requests received so far, in the order they arrived.
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for StubServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn bind_free_port() -> (u16, TcpListener) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    (listener.local_addr().unwrap().port(), listener)
}

/// What a stub server listens on.
struct Listeners {
    port: TcpListener,
    channel: Option<UnixListener>,
}

impl Listeners {
    fn port(port: TcpListener) -> Self {
        Self {
            port,
            channel: None,
        }
    }

    fn set_nonblocking(&self) {
        self.port.set_nonblocking(true).unwrap();
        if let Some(channel) = &self.channel {
            channel.set_nonblocking(true).unwrap();
        }
    }

    /// Answers the next request that waits, or fails when none does.
    fn serve_next(&self) -> io::Result<Request> {
        if let Some(channel) = &self.channel
            && let Ok((stream, _)) = channel.accept()
        {
            stream.set_nonblocking(false)?;
            stream.set_read_timeout(Some(STUB_READ_TIMEOUT))?;
            return serve_one(stream, Way::OwnersChannel);
        }
        let (stream, _) = self.port.accept()?;
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(STUB_READ_TIMEOUT))?;
        serve_one(stream, Way::Port)
    }
}

fn serve(
    listeners: &Listeners,
    stop: &AtomicBool,
    on_shutdown: OnShutdown,
    requests: &Mutex<Vec<Request>>,
) {
    listeners.set_nonblocking();
    while !stop.load(Ordering::Relaxed) {
        match listeners.serve_next() {
            Ok(request) => {
                let exits = request.path == "/api/shutdown" && on_shutdown == OnShutdown::Exit;
                requests.lock().unwrap().push(request);
                if exits {
                    return;
                }
            }
            Err(_) => thread::sleep(STUB_POLL),
        }
    }
}

fn serve_one(stream: impl Read + Write, way: Way) -> io::Result<Request> {
    let received_at = SystemTime::now();
    let mut reader = BufReader::new(stream);
    let malformed = || io::Error::new(io::ErrorKind::InvalidData, "malformed request");

    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or_else(malformed)?.to_owned();
    let path = parts.next().ok_or_else(malformed)?.to_owned();

    let mut headers = Vec::new();
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or_else(malformed)?;
        headers.push((name.to_owned(), value.trim().to_owned()));
    }
    let length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(Ok(0), |(_, value)| value.parse().map_err(|_| malformed()))?;
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;

    let reply = if path == "/health" {
        HEALTH_BODY
    } else {
        r#"{"stopping": true}"#
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{reply}",
        reply.len()
    );
    reader.get_mut().write_all(response.as_bytes())?;

    Ok(Request {
        way,
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
        received_at,
    })
}
