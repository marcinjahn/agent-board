//! `session-board serve`, run as a process. Every server gets its own free port, state directory
//! and home directory, so none of them can reach a board that is in use.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::rc::Rc;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use rustix::fs::{FlockOperation, flock};
use rustix::process::{Pid, Signal, kill_process};
use tempfile::TempDir;

const START_TIMEOUT: Duration = Duration::from_secs(10);
const STOP_TIMEOUT: Duration = Duration::from_secs(2);

const OPEN_DECISION_BOARD: &str = r#"{"version": 1, "seq": 10,
    "session": {"title": "S", "updatedAt": "2026-12-15T10:00:00Z"},
    "items": {"pick": {"kind": "decision", "status": "open"}}, "deliveries": {}}"#;

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .expect("a free port")
        .local_addr()
        .expect("a bound address")
        .port()
}

/// `serve` with nothing in its environment but what the test gives it.
fn command(state: &Path, port: u16, home: &Path) -> Command {
    let mut command = Command::new(assert_cmd::cargo::cargo_bin!("session-board"));
    command
        .arg("serve")
        .env_clear()
        .env("HOME", home)
        .env("SESSION_BOARD_STATE", state)
        .env("SESSION_BOARD_PORT", port.to_string())
        .env("SESSION_BOARD_REMIND_AFTER_SECONDS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn wait_for_exit(child: &mut Child, within: Duration) -> ExitStatus {
    let deadline = Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().expect("the process state") {
            return status;
        }
        assert!(Instant::now() < deadline, "the process did not exit");
        sleep(Duration::from_millis(10));
    }
}

fn read_to_end(stream: &mut impl Read) -> String {
    let mut text = String::new();
    stream.read_to_string(&mut text).expect("UTF-8 output");
    text
}

/// How a server that is expected to give up ended.
struct Exit {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

fn run_to_exit(mut command: Command) -> Exit {
    let mut child = command.spawn().expect("the server starts");
    let status = wait_for_exit(&mut child, START_TIMEOUT);
    Exit {
        status,
        stdout: read_to_end(&mut child.stdout.take().expect("piped stdout")),
        stderr: read_to_end(&mut child.stderr.take().expect("piped stderr")),
    }
}

fn last_line(text: &str) -> &str {
    text.lines().last().expect("a line")
}

fn body(reply: &str) -> &str {
    reply.split_once("\r\n\r\n").expect("a head and a body").1
}

/// Holds the lock on the state directory as the Python server does.
fn lock_like_python(state: &Path) -> File {
    let holder = OpenOptions::new()
        .append(true)
        .create(true)
        .open(state.join("server.lock"))
        .expect("lock file");
    flock(&holder, FlockOperation::NonBlockingLockExclusive).expect("nobody holds the lock");
    holder
}

fn lock_message(state: &Path) -> String {
    format!(
        "board-server: another board server uses the state directory {}",
        state.display()
    )
}

/// A running board server on a state directory of its own, unless one is given.
struct Server {
    child: Child,
    _stdout: BufReader<ChildStdout>,
    port: u16,
    state: Rc<TempDir>,
    _home: TempDir,
}

impl Server {
    fn start() -> Self {
        Self::start_on(
            Rc::new(tempfile::tempdir().expect("state directory")),
            free_port(),
        )
    }

    fn start_on(state: Rc<TempDir>, port: u16) -> Self {
        let home = tempfile::tempdir().expect("home directory");
        let mut child = command(state.path(), port, home.path())
            .spawn()
            .expect("the server starts");
        let mut stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        let mut banner = String::new();
        stdout.read_line(&mut banner).expect("the banner line");
        assert_eq!(banner, format!("Session board: http://127.0.0.1:{port}/\n"));
        Self {
            child,
            _stdout: stdout,
            port,
            state,
            _home: home,
        }
    }

    fn state_path(&self, relative: &str) -> PathBuf {
        self.state.path().join(relative)
    }

    /// Sends a request and leaves its reply unread.
    fn send(&self, method: &str, path: &str, body: &str) -> TcpStream {
        let mut stream =
            TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).expect("connected to the server");
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
             Content-Type: application/json\r\nContent-Length: {length}\r\n\
             Connection: close\r\n\r\n{body}",
            port = self.port,
            length = body.len(),
        )
        .expect("request sent");
        stream
    }

    /// The whole reply to a request.
    fn request(&self, method: &str, path: &str, body: &str) -> String {
        read_to_end(&mut self.send(method, path, body))
    }

    fn get(&self, path: &str) -> String {
        self.request("GET", path, "")
    }

    fn terminate(&self) {
        let pid = Pid::from_raw(self.child.id().try_into().expect("a process id"))
            .expect("a process id is not zero");
        kill_process(pid, Signal::TERM).expect("signal sent");
    }

    fn wait_for_exit(&mut self, within: Duration) -> ExitStatus {
        wait_for_exit(&mut self.child, within)
    }

    /// The state directory, for a server that follows this one.
    fn state(&self) -> Rc<TempDir> {
        Rc::clone(&self.state)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // A server that has ended already cannot be killed again.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn it_prints_the_banner_and_answers_the_health_check() {
    let server = Server::start();

    let health = server.get("/health");
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");
    assert_eq!(body(&health), r#"{"service": "session-board"}"#);

    let page = server.get("/");
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(body(&page).contains("<title>Session Board</title>"));
}

#[test]
fn a_second_server_on_the_state_directory_exits_with_the_lock_message() {
    let first = Server::start();
    let home = tempfile::tempdir().expect("home directory");

    let exit = run_to_exit(command(first.state.path(), free_port(), home.path()));

    assert_eq!(exit.status.code(), Some(1));
    assert_eq!(exit.stdout, "", "no banner");
    assert_eq!(last_line(&exit.stderr), lock_message(first.state.path()));
}

#[test]
fn a_lock_held_the_way_the_python_server_holds_it_keeps_the_server_out() {
    let state = tempfile::tempdir().expect("state directory");
    let _holder = lock_like_python(state.path());
    let home = tempfile::tempdir().expect("home directory");

    let exit = run_to_exit(command(state.path(), free_port(), home.path()));

    assert_eq!(exit.status.code(), Some(1));
    assert_eq!(exit.stdout, "", "no banner");
    assert_eq!(exit.stderr, format!("{}\n", lock_message(state.path())));
}

#[test]
fn a_taken_port_ends_the_server_with_the_reason_as_its_last_line() {
    // Not a board server: one on the port is reported by the check `serve` makes first.
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
    let port = taken.local_addr().expect("a bound address").port();
    let state = tempfile::tempdir().expect("state directory");
    let home = tempfile::tempdir().expect("home directory");

    let exit = run_to_exit(command(state.path(), port, home.path()));

    assert_eq!(exit.status.code(), Some(1));
    assert_eq!(exit.stdout, "", "no banner");
    let message = format!("board-server: cannot listen on 127.0.0.1:{port}: ");
    assert!(
        last_line(&exit.stderr).starts_with(&message),
        "{}",
        exit.stderr
    );
}

#[test]
fn a_bad_configuration_ends_the_server_with_the_reason() {
    let state = tempfile::tempdir().expect("state directory");
    let home = tempfile::tempdir().expect("home directory");
    let mut serve = command(state.path(), free_port(), home.path());
    serve.env("SESSION_BOARD_PORT", "http");

    let exit = run_to_exit(serve);

    assert_eq!(exit.status.code(), Some(1));
    assert_eq!(
        exit.stderr,
        "board-server: SESSION_BOARD_PORT must be a port number, got \"http\"\n"
    );
}

#[test]
fn sigterm_ends_the_server_at_once_and_a_successor_takes_over_the_port_and_state() {
    let mut first = Server::start();
    let port = first.port;
    first.terminate();
    let status = first.wait_for_exit(STOP_TIMEOUT);
    assert_eq!(status.signal(), Some(Signal::TERM.as_raw()));

    let second = Server::start_on(first.state(), port);

    assert_eq!(
        body(&second.get("/health")),
        r#"{"service": "session-board"}"#
    );
}

#[test]
fn the_shutdown_request_ends_the_server_with_success_while_a_watcher_is_held() {
    let mut server = Server::start();
    fs::create_dir_all(server.state_path("boards")).expect("boards directory");
    fs::write(server.state_path("boards/s.json"), OPEN_DECISION_BOARD).expect("board file");
    let _held = server.send(
        "POST",
        "/api/sessions/s/input",
        r#"{"watcher": "w1", "start": true, "wait": 30}"#,
    );
    let deadline = Instant::now() + START_TIMEOUT;
    while !server
        .get("/api/sessions/s")
        .contains(r#""listening": true"#)
    {
        assert!(Instant::now() < deadline, "the watcher was never held");
        sleep(Duration::from_millis(20));
    }

    let reply = server.request("POST", "/api/shutdown", "{}");
    let asked = Instant::now();
    let status = server.wait_for_exit(STOP_TIMEOUT);

    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert_eq!(body(&reply), r#"{"stopping": true}"#);
    assert!(status.success(), "{status}");
    assert!(asked.elapsed() < STOP_TIMEOUT);
}

#[test]
fn start_up_removes_unfinished_writes_and_old_boards_with_their_lifelines() {
    let state = tempfile::tempdir().expect("state directory");
    let boards = state.path().join("boards");
    let lifelines = state.path().join("lifelines");
    fs::create_dir_all(&boards).expect("boards directory");
    fs::create_dir_all(&lifelines).expect("lifelines directory");
    for sid in ["old", "recent"] {
        fs::write(boards.join(format!("{sid}.json")), "{}").expect("board file");
        fs::write(lifelines.join(sid), "").expect("lifeline");
    }
    fs::write(boards.join("recent.tmp"), "{").expect("unfinished write");
    fs::write(boards.join("other.tmp"), "{").expect("unfinished write");
    File::options()
        .write(true)
        .open(boards.join("old.json"))
        .expect("board file")
        .set_modified(SystemTime::now() - Duration::from_hours(31 * 24))
        .expect("modification time");

    let server = Server::start_on(Rc::new(state), free_port());

    let mut left: Vec<_> = fs::read_dir(server.state_path("boards"))
        .expect("boards directory")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["recent.json"]);
    assert!(!lifelines.join("old").exists());
    assert!(lifelines.join("recent").exists());
}

/// Whether `stamp` is written `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn is_millisecond_timestamp(stamp: &str) -> bool {
    const PATTERN: &str = "dddd-dd-ddTdd:dd:dd.dddZ";
    stamp.len() == PATTERN.len()
        && stamp.chars().zip(PATTERN.chars()).all(|(found, wanted)| {
            if wanted == 'd' {
                found.is_ascii_digit()
            } else {
                found == wanted
            }
        })
}

#[test]
fn a_log_line_has_the_time_the_prefix_and_the_message_only() {
    let mut server = Server::start();
    fs::create_dir_all(server.state_path("boards")).expect("boards directory");
    let broken = server.state_path("boards/broken.json");
    fs::write(&broken, "{ not json").expect("board file");

    let board = server.get("/api/board");
    server.request("POST", "/api/shutdown", "{}");
    assert!(server.wait_for_exit(STOP_TIMEOUT).success());

    assert!(board.starts_with("HTTP/1.1 200"), "{board}");
    let stderr = read_to_end(&mut server.child.stderr.take().expect("piped stderr"));
    let mut lines = stderr.lines();
    let line = lines.next().expect("the line about the unreadable board");
    assert_eq!(lines.next(), None, "{stderr}");
    let (stamp, message) = line.split_once(" board-server: ").expect("the prefix");
    assert!(is_millisecond_timestamp(stamp), "{line}");
    assert!(
        message.starts_with(&format!("cannot read {}: ", broken.display())),
        "{line}"
    );
}
