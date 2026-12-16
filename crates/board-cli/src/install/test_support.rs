//! Temporary homes, checkouts, stand-in programs and a stub board server for the tests of
//! `install`. Nothing here reads the process environment, and every port is one the test picked.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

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

pub const DEPLOY_HUB_TEXT: &str = "Deploy hub.\n\nRun `~/.claude/skills/board/bin/session-board show`\n\
                                   or ~/.claude/skills/board/bin/session-board done.\n";

/// The head of `deploy-watch`'s test support, with the line that loads the board's test support.
pub const DEPLOY_WATCH_SUPPORT_TEXT: &str = r#"HERE = Path(__file__).resolve().parent
DEPLOY_WATCH = HERE.parent / "bin" / "deploy-watch"

# The board's tests are no package, and their module has the name of this one.
_board_support = importlib.util.spec_from_file_location("board_test_support", HERE.parent.parent / "board" / "tests" / "support.py")
board_support = importlib.util.module_from_spec(_board_support)
_board_support.loader.exec_module(board_support)
"#;

/// A `tmux` stand-in that reports a version.
const TMUX_SCRIPT: &str = "#!/bin/sh\necho 'tmux 3.4'\n";
/// A `systemctl` stand-in that records its arguments, one call per line.
const SYSTEMCTL_SCRIPT: &str = "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/systemctl.log\"\n";

/// A temporary home next to a checkout, which is inside the home or outside it, with its own
/// state directory, configuration home and stand-ins for `tmux` and `systemctl`.
pub struct Fixture {
    _root: TempDir,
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
        let tmux = tools.join("tmux");
        let systemctl = tools.join("systemctl");
        write_program(&tmux, TMUX_SCRIPT);
        write_program(&systemctl, SYSTEMCTL_SCRIPT);
        let state_dir = root.path().join("state");
        let config_home = root.path().join("config");
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(repo_root.join("bin")).unwrap();
        fs::create_dir_all(repo_root.join(".bin")).unwrap();
        fs::write(repo_root.join("SKILL.md"), "skill\n").unwrap();
        fs::write(repo_root.join("bin/session-board"), "#!/bin/sh\n").unwrap();
        fs::write(repo_root.join(".bin/session-board"), "binary").unwrap();
        let repo_root = fs::canonicalize(repo_root).unwrap();
        let home = fs::canonicalize(home).unwrap();
        Self {
            _root: root,
            ctx: InstallContext {
                home,
                repo_root,
                state_dir,
                port,
                config_home,
                systemctl: Systemctl::new(systemctl),
                tmux,
                in_cage: false,
            },
        }
    }

    /// As [`Fixture::bare`], with settings and a `deploy-hub` skill that name the old command, and
    /// a `deploy-watch` skill that loads the board's test support through the skill link.
    pub fn prepared(port: u16) -> Self {
        let fixture = Self::bare(port);
        fixture.write_settings(&settings_text(OLD_COMMAND));
        fixture.write_deploy_hub(DEPLOY_HUB_TEXT);
        fixture.write_deploy_watch(DEPLOY_WATCH_SUPPORT_TEXT);
        fixture
    }

    pub fn write_settings(&self, text: &str) {
        fs::write(self.ctx.settings_path(), text).unwrap();
    }

    pub fn settings(&self) -> String {
        fs::read_to_string(self.ctx.settings_path()).unwrap()
    }

    pub fn write_deploy_hub(&self, text: &str) {
        let path = self.ctx.deploy_hub_skill_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn deploy_hub(&self) -> String {
        fs::read_to_string(self.ctx.deploy_hub_skill_path()).unwrap()
    }

    pub fn write_deploy_watch(&self, text: &str) {
        let path = self.ctx.deploy_watch_test_support_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn deploy_watch(&self) -> String {
        fs::read_to_string(self.ctx.deploy_watch_test_support_path()).unwrap()
    }

    pub fn installed_binary(&self) -> PathBuf {
        self.ctx.repo_root.join(".bin/session-board")
    }

    /// Makes `tmux` exit with a failure after printing `stderr`.
    pub fn fail_tmux(&self, stderr: &str) {
        write_program(&self.ctx.tmux, &failing_script(stderr));
    }

    /// Makes `tmux` a program that does not exist.
    pub fn remove_tmux(&mut self) {
        self.ctx.tmux = self.tools_dir().join("absent-tmux");
    }

    /// Makes `systemctl` exit with a failure after printing `stderr`.
    pub fn fail_systemctl(&mut self, stderr: &str) {
        let program = self.tools_dir().join("failing-systemctl");
        write_program(&program, &failing_script(stderr));
        self.ctx.systemctl = Systemctl::new(program);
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

    fn tools_dir(&self) -> PathBuf {
        self.ctx.tmux.parent().unwrap().to_path_buf()
    }
}

fn failing_script(stderr: &str) -> String {
    format!("#!/bin/sh\necho '{stderr}' >&2\nexit 1\n")
}

fn write_program(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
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

/// What the stub server received in one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: String,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

const STUB_DEADLINE: Duration = Duration::from_secs(10);

/// A board server that answers `/health` with a given body and every other request with
/// `{"stopping": true}`, for a set number of connections.
pub struct StubServer {
    pub port: u16,
    requests: JoinHandle<Vec<Request>>,
}

impl StubServer {
    pub fn start(health_body: &'static str, connections: usize) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = thread::spawn(move || {
            let deadline = Instant::now() + STUB_DEADLINE;
            let mut seen = Vec::new();
            while seen.len() < connections && Instant::now() < deadline {
                match listener.accept() {
                    Ok((stream, _)) => seen.push(serve_one(stream, health_body)),
                    Err(_) => thread::sleep(Duration::from_millis(5)),
                }
            }
            seen
        });
        Self { port, requests }
    }

    /// Waits for the server to handle its connections and returns the requests it got.
    pub fn finish(self) -> Vec<Request> {
        self.requests.join().unwrap()
    }
}

fn serve_one(stream: TcpStream, health_body: &str) -> Request {
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(STUB_DEADLINE)).unwrap();
    let mut reader = BufReader::new(stream);

    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap().to_owned();
    let path = parts.next().unwrap().to_owned();

    let mut headers = Vec::new();
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        headers.push((name.to_owned(), value.trim().to_owned()));
    }
    let length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, value)| value.parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();

    let reply = if path == "/health" {
        health_body
    } else {
        r#"{"stopping": true}"#
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{reply}",
        reply.len()
    );
    reader.get_mut().write_all(response.as_bytes()).unwrap();

    Request {
        method,
        path,
        headers,
        body: String::from_utf8(body).unwrap(),
    }
}
