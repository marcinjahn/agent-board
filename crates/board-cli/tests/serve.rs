//! `session-board serve`, run as a process. Every server gets its own free port, state directory
//! and home directory, so none of them can reach a board that is in use.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::collections::hash_map::RandomState;
use std::fs::{self, File, OpenOptions};
use std::hash::BuildHasher;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::rc::Rc;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use common::{assert_temporary, assert_temporary_board, free_port};
use rustix::fs::{FlockOperation, flock};
use rustix::process::{Pid, Signal, kill_process};
use tempfile::TempDir;

const START_TIMEOUT: Duration = Duration::from_secs(10);
const STOP_TIMEOUT: Duration = Duration::from_secs(2);

const OPEN_DECISION_BOARD: &str = r#"{"version": 1, "seq": 10,
    "session": {"title": "S", "updatedAt": "2026-12-15T10:00:00Z"},
    "items": {"pick": {"kind": "decision", "status": "open"}}, "deliveries": {}}"#;

/// `serve` with nothing in its environment but what the test gives it. Its `PATH` holds no program
/// at all: without a `PATH` it would search the system's directories, where a real `gh` may be.
fn command(state: &Path, port: u16, home: &Path) -> Command {
    let mut command = Command::new(assert_cmd::cargo::cargo_bin!("session-board"));
    command
        .arg("serve")
        .env_clear()
        .env("HOME", home)
        .env("PATH", home.join("no-programs"))
        .env("SESSION_BOARD_STATE", state)
        .env("SESSION_BOARD_PORT", port.to_string())
        .env("SESSION_BOARD_RUNTIME_DIR", home.join("run"))
        .env("SESSION_BOARD_PROJECTS_DIR", home.join(".claude/projects"))
        .env("SESSION_BOARD_REMIND_AFTER_SECONDS", "0")
        // No server here gets to run another program, the desktop's and `gh` among them.
        .env("PATH", home.join("no-programs"))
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
    assert_temporary_board(&command);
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

    fn start_with(env: &[(&str, &str)]) -> Self {
        Self::start_on_with(
            Rc::new(tempfile::tempdir().expect("state directory")),
            free_port(),
            env,
        )
    }

    fn start_on(state: Rc<TempDir>, port: u16) -> Self {
        Self::start_on_with(state, port, &[])
    }

    fn start_on_with(state: Rc<TempDir>, port: u16, env: &[(&str, &str)]) -> Self {
        let home = tempfile::tempdir().expect("home directory");
        let mut serve = command(state.path(), port, home.path());
        serve.envs(env.iter().copied());
        assert_temporary_board(&serve);
        let mut child = serve.spawn().expect("the server starts");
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
        let host = format!("127.0.0.1:{}", self.port);
        self.send_to(Ipv4Addr::LOCALHOST.into(), &host, method, path, body)
    }

    /// Sends a request to `address` on the server's port, naming `host` in its `Host` header, and
    /// leaves its reply unread.
    fn send_to(
        &self,
        address: IpAddr,
        host: &str,
        method: &str,
        path: &str,
        body: &str,
    ) -> TcpStream {
        let mut stream = TcpStream::connect((address, self.port)).expect("connected to the server");
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\n\
             Content-Type: application/json\r\nContent-Length: {length}\r\n\
             Connection: close\r\n\r\n{body}",
            length = body.len(),
        )
        .expect("request sent");
        stream
    }

    /// The whole reply to a `GET` sent to `address` with the given `Host` header.
    fn get_from(&self, address: IpAddr, host: &str, path: &str) -> String {
        read_to_end(&mut self.send_to(address, host, "GET", path, ""))
    }

    /// The whole reply to a `GET` sent to `address` with the given `Host` header, split into its
    /// head and its body, which need not be text.
    fn get_bytes_from(&self, address: IpAddr, host: &str, path: &str) -> (String, Vec<u8>) {
        let mut reply = Vec::new();
        self.send_to(address, host, "GET", path, "")
            .read_to_end(&mut reply)
            .expect("the reply");
        let split = reply
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("a head and a body");
        let head = String::from_utf8(reply[..split].to_vec()).expect("a text head");
        (head, reply[split + 4..].to_vec())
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

/// What the server wrote to stderr, once it has stopped at a shutdown request.
fn stderr_after_shutdown(mut server: Server) -> String {
    server.request("POST", "/api/shutdown", "{}");
    assert!(server.wait_for_exit(STOP_TIMEOUT).success());
    read_to_end(&mut server.child.stderr.take().expect("piped stderr"))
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
fn the_shutdown_request_with_no_page_open_ends_the_server_promptly() {
    // Well below the two seconds a stop request gives the open pages to be closed.
    const PROMPTLY: Duration = Duration::from_secs(1);
    let mut server = Server::start();

    let reply = server.request("POST", "/api/shutdown", "{}");
    let asked = Instant::now();
    let status = server.wait_for_exit(PROMPTLY);

    assert_eq!(body(&reply), r#"{"stopping": true}"#);
    assert!(status.success(), "{status}");
    assert!(asked.elapsed() < PROMPTLY);
}

fn set_age_in_days(path: &Path, days: u64) {
    File::open(path)
        .expect("the file")
        .set_modified(SystemTime::now() - Duration::from_hours(days * 24))
        .expect("modification time");
}

#[test]
fn start_up_removes_unfinished_writes_and_old_boards_with_their_lifelines() {
    let state = tempfile::tempdir().expect("state directory");
    let boards = state.path().join("boards");
    let lifelines = state.path().join("lifelines");
    fs::create_dir_all(&boards).expect("boards directory");
    fs::create_dir_all(&lifelines).expect("lifelines directory");
    for (sid, board) in [
        ("old", r#"{"session": {}, "items": {}}"#),
        ("recent", r#"{"session": {"title": "Recent"}}"#),
    ] {
        fs::write(boards.join(format!("{sid}.json")), board).expect("board file");
        fs::write(lifelines.join(sid), "").expect("lifeline");
    }
    fs::write(boards.join("recent.tmp"), "{").expect("unfinished write");
    fs::write(boards.join("other.tmp"), "{").expect("unfinished write");
    set_age_in_days(&boards.join("old.json"), 31);
    set_age_in_days(&lifelines.join("old"), 31);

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

#[test]
fn start_up_removes_bare_boards_that_are_not_linked_or_live() {
    let state = tempfile::tempdir().expect("state directory");
    let boards = state.path().join("boards");
    let lifelines = state.path().join("lifelines");
    fs::create_dir_all(&boards).expect("boards directory");
    fs::create_dir_all(&lifelines).expect("lifelines directory");
    fs::write(
        boards.join("leftover.json"),
        r#"{"version": 1, "session": {"archived": false}, "items": {}}"#,
    )
    .expect("board file");
    fs::write(lifelines.join("leftover"), "").expect("lifeline");
    fs::write(boards.join("newer.json"), r#"{"version": 2}"#).expect("board file");

    let server = Server::start_on(Rc::new(state), free_port());

    assert!(!boards.join("leftover.json").exists());
    assert!(!lifelines.join("leftover").exists());
    let reply = server.get("/api/board");
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    let document: serde_json::Value = serde_json::from_str(body(&reply)).expect("a JSON document");
    let unreadable: Vec<_> = document["unreadable"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|board| board["id"].clone())
        .collect();
    assert_eq!(unreadable, ["newer"], "{document}");
    assert_eq!(document["sessions"], serde_json::json!([]), "{document}");
}

mod old_sessions {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

    use board_session_host::socket_dir::{SessionName, SocketDirectory};

    use super::*;

    const UNLINKED: &str = r#"{"version": 1, "session": {"title": "Old"}, "items": {}}"#;
    const LINKED: &str = r#"{"version": 1, "session": {"title": "Old"}, "items": {},
        "link": {"name": "work", "programPid": 1, "location": "host", "cwd": "/"}}"#;

    /// A state directory and a runtime directory as a server finds them when it starts.
    struct Left {
        state: Rc<TempDir>,
        runtime: TempDir,
    }

    impl Left {
        fn new() -> Self {
            let left = Self {
                state: Rc::new(tempfile::tempdir().expect("state directory")),
                runtime: tempfile::tempdir().expect("runtime directory"),
            };
            assert_temporary(left.state.path());
            assert_temporary(left.runtime.path());
            left
        }

        fn path(&self, relative: &str) -> PathBuf {
            self.state.path().join(relative)
        }

        fn write(&self, relative: &str, content: &str, days: u64) {
            let file = self.path(relative);
            fs::create_dir_all(file.parent().expect("a directory")).expect("the directory");
            fs::write(&file, content).expect("the file");
            set_age_in_days(&file, days);
        }

        /// A session's board, registration record and lifeline file, last changed `days` ago.
        fn session(&self, sid: &str, board: &str, days: u64) {
            for (file, content) in session_files(sid).iter().zip([board, "{}", ""]) {
                self.write(file, content, days);
            }
        }

        fn has(&self, sid: &str) -> [bool; 3] {
            session_files(sid).map(|file| self.path(&file).exists())
        }

        fn sockets(&self) -> SocketDirectory {
            SocketDirectory::new(self.runtime.path().join("session-board"))
        }

        fn start(&self) -> Server {
            let runtime = self.runtime.path().to_str().expect("a UTF-8 path");
            Server::start_on_with(
                Rc::clone(&self.state),
                free_port(),
                &[("SESSION_BOARD_RUNTIME_DIR", runtime)],
            )
        }
    }

    fn session_files(sid: &str) -> [String; 3] {
        [
            format!("boards/{sid}.json"),
            format!("sessions/{sid}.json"),
            format!("lifelines/{sid}"),
        ]
    }

    const KEPT: [bool; 3] = [true; 3];
    const REMOVED: [bool; 3] = [false; 3];

    #[test]
    fn a_live_session_keeps_its_old_board() {
        let left = Left::new();
        left.session("live", UNLINKED, 31);
        let holder = File::open(left.path("lifelines/live")).expect("lifeline");
        flock(&holder, FlockOperation::NonBlockingLockExclusive).expect("nobody holds it");

        let _server = left.start();

        assert_eq!(left.has("live"), KEPT);
    }

    #[test]
    fn a_session_whose_session_host_is_there_keeps_its_old_board() {
        let left = Left::new();
        left.session("hosted", LINKED, 31);
        let sockets = left.sockets();
        sockets.ensure().expect("the socket directory");
        let name: SessionName = "work".parse().expect("a session name");
        let _claim = sockets.claim(&name).expect("the name is free");

        let _server = left.start();

        assert_eq!(left.has("hosted"), KEPT);
    }

    #[test]
    fn a_dead_session_of_30_days_goes_and_a_younger_one_stays() {
        let left = Left::new();
        left.session("dead", LINKED, 31);
        left.session("younger", UNLINKED, 29);

        let server = left.start();

        assert_eq!(left.has("dead"), REMOVED);
        assert_eq!(left.has("younger"), KEPT);
        let stderr = stderr_after_shutdown(server);
        assert!(
            stderr.contains(" board-server: removed the old session dead\n"),
            "{stderr}"
        );
    }

    #[test]
    fn what_belongs_to_no_session_stays_however_old() {
        let left = Left::new();
        let leftovers = [
            "sessions/gone.json",
            "sessions/gone.json.tmp",
            "lifelines/gone",
            "layouts/1.json",
            "recent-directories.tmp",
        ];
        for leftover in leftovers {
            left.write(leftover, "", 31);
        }
        let watcher = left.path("watchers/w1");
        fs::create_dir_all(&watcher).expect("watcher directory");
        set_age_in_days(&watcher, 31);
        let sockets = left.sockets();
        sockets.ensure().expect("the socket directory");
        let lock = sockets.path().join("gone.lock");
        fs::write(&lock, "").expect("lock file");
        set_age_in_days(&lock, 31);

        let _server = left.start();

        for leftover in leftovers {
            assert!(left.path(leftover).exists(), "{leftover}");
        }
        assert!(watcher.exists());
        assert!(lock.exists());
    }

    #[test]
    fn a_session_that_cannot_be_removed_is_a_warning_and_the_server_starts() {
        let left = Left::new();
        left.session("stuck", UNLINKED, 31);
        let records = left.path("sessions");
        fs::set_permissions(&records, Permissions::from_mode(0o500)).expect("read-only");
        if File::create(records.join("probe")).is_ok() {
            eprintln!("permissions do not keep this user from writing");
            return;
        }

        let server = left.start();
        let health = server.get("/health");
        let stderr = stderr_after_shutdown(server);
        fs::set_permissions(&records, Permissions::from_mode(0o700)).expect("writable again");

        assert!(health.starts_with("HTTP/1.1 200"), "{health}");
        assert_eq!(left.has("stuck"), KEPT);
        assert!(
            stderr.contains(" board-server: cannot remove session/stuck: "),
            "{stderr}"
        );
    }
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

#[test]
fn the_icons_are_served_with_their_types_and_only_to_the_board_s_own_host() {
    let server = Server::start();
    let own_host = format!("127.0.0.1:{}", server.port);
    let foreign_host = format!("evil.example:{}", server.port);
    let loopback = Ipv4Addr::LOCALHOST.into();

    for (path, content_type) in [
        ("favicon.svg", "image/svg+xml"),
        ("favicon-badge.svg", "image/svg+xml"),
        ("favicon.ico", "image/x-icon"),
        ("apple-touch-icon.png", "image/png"),
    ] {
        let file = fs::read(format!("{}/../../icons/{path}", env!("CARGO_MANIFEST_DIR")))
            .expect("the icon file");

        let (head, body) = server.get_bytes_from(loopback, &own_host, &format!("/{path}"));
        assert!(head.starts_with("HTTP/1.1 200"), "{path}: {head}");
        assert!(
            head.contains(&format!("\r\ncontent-type: {content_type}")),
            "{path}: {head}"
        );
        assert_eq!(body, file, "{path}");

        let (head, _) = server.get_bytes_from(loopback, &foreign_host, &format!("/{path}"));
        assert!(head.starts_with("HTTP/1.1 403"), "{path}: {head}");
    }
}

mod listen_addresses {
    use super::*;

    const LISTEN_ADDRESSES: &str = "SESSION_BOARD_LISTEN_ADDRESSES";
    const HOST_NAMES: &str = "SESSION_BOARD_HOST_NAMES";
    const ALLOW_PUBLIC_ADDRESSES: &str = "SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES";

    /// A public address that is assigned to no machine, so it is never bound or connected to.
    const PUBLIC: &str = "203.0.113.5";
    const REFUSED: &str = "not served, public address";

    const LAN: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));
    const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

    /// What the server reports on `GET /api/addresses`.
    fn document(server: &Server) -> serde_json::Value {
        let reply = server.get("/api/addresses");
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        serde_json::from_str(body(&reply)).expect("a JSON document")
    }

    fn addresses(server: &Server) -> Vec<serde_json::Value> {
        match document(server)["addresses"].take() {
            serde_json::Value::Array(entries) => entries,
            other => panic!("addresses is not a list: {other}"),
        }
    }

    fn entry(server: &Server, address: &str) -> serde_json::Value {
        addresses(server)
            .into_iter()
            .find(|entry| entry["address"] == address)
            .unwrap_or_else(|| panic!("no entry for {address}"))
    }

    fn assert_health(reply: &str) {
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert_eq!(body(reply), r#"{"service": "session-board"}"#);
    }

    fn wait_until(what: &str, within: Duration, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + within;
        while !done() {
            assert!(Instant::now() < deadline, "{what}");
            sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn with_no_listen_addresses_only_loopback_answers() {
        let server = Server::start();

        let entries = addresses(&server);
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0]["address"], "127.0.0.1");
        assert!(TcpStream::connect((LAN, server.port)).is_err());
        let foreign = server.get_from(LOOPBACK, &format!("127.0.0.2:{}", server.port), "/health");
        assert!(foreign.starts_with("HTTP/1.1 403"), "{foreign}");
        assert_eq!(stderr_after_shutdown(server), "");
    }

    #[test]
    fn a_configured_address_serves_the_board_under_its_own_host() {
        let server = Server::start_with(&[(LISTEN_ADDRESSES, "127.0.0.2")]);
        let port = server.port;

        assert_health(&server.get_from(LAN, &format!("127.0.0.2:{port}"), "/health"));
        let other_name = server.get_from(LAN, &format!("evil.example:{port}"), "/health");
        assert!(other_name.starts_with("HTTP/1.1 403"), "{other_name}");
        let other_port = server.get_from(LAN, &format!("127.0.0.2:{}", port ^ 1), "/health");
        assert!(other_port.starts_with("HTTP/1.1 403"), "{other_port}");
        let listed = entry(&server, "127.0.0.2");
        assert_eq!(listed["listening"], true);
        assert_eq!(listed["url"], format!("http://127.0.0.2:{port}/"));
        let stderr = stderr_after_shutdown(server);
        assert!(
            stderr.contains(&format!(
                " board-server: listening on http://127.0.0.2:{port}/\n"
            )),
            "{stderr}"
        );
    }

    #[test]
    fn a_host_name_is_accepted() {
        let server = Server::start_with(&[(HOST_NAMES, "board.test")]);

        let reply = server.get_from(LOOPBACK, &format!("board.test:{}", server.port), "/health");

        assert_health(&reply);
    }

    /// A unique-local IPv6 address that no interface of this machine can have: it is private, so
    /// the server accepts it, yet binding it fails.
    fn unassigned_private_address() -> Ipv6Addr {
        let random = |salt: u8| u128::from(RandomState::new().hash_one(salt));
        let bits = random(0) << 64 | random(1);
        Ipv6Addr::from(bits & (u128::MAX >> 8) | 0xfd << 120)
    }

    #[test]
    fn an_address_that_cannot_be_bound_leaves_loopback_serving() {
        if let Err(error) = TcpListener::bind("[::1]:0") {
            eprintln!("no IPv6 loopback here: {error}");
            return;
        }
        let address = unassigned_private_address().to_string();
        let server = Server::start_with(&[(LISTEN_ADDRESSES, &address)]);
        let port = server.port;

        assert_health(&server.get("/health"));
        let listed = entry(&server, &address);
        assert_eq!(listed["listening"], false);
        assert!(listed["problem"].is_string(), "{listed}");
        sleep(Duration::from_secs(5));
        assert_eq!(entry(&server, &address)["listening"], false);
        let stderr = stderr_after_shutdown(server);
        let wanted = format!("cannot listen on [{address}]:{port} yet: ");
        let lines: Vec<_> = stderr.lines().collect();
        assert_eq!(lines.len(), 1, "{stderr}");
        assert!(lines[0].contains(&wanted), "{stderr}");
        assert!(lines[0].ends_with("; trying again every 2 s"), "{stderr}");
    }

    fn assert_refused(listed: &serde_json::Value) {
        assert_eq!(listed["listening"], false, "{listed}");
        assert_eq!(listed["problem"], REFUSED, "{listed}");
        assert_eq!(listed["class"], "public", "{listed}");
        assert!(listed.get("url").is_none(), "{listed}");
    }

    #[test]
    fn a_public_address_is_refused_without_a_bind() {
        let server = Server::start_with(&[(LISTEN_ADDRESSES, PUBLIC)]);

        assert_refused(&entry(&server, PUBLIC));
        assert_health(&server.get("/health"));
        let stderr = stderr_after_shutdown(server);
        assert!(
            stderr.contains(&format!(
                " board-server: not serving {PUBLIC}: it is a public address; set SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES=1 to serve public addresses\n"
            )),
            "{stderr}"
        );
        assert!(
            !stderr.contains(&format!("cannot listen on {PUBLIC}")),
            "{stderr}"
        );
    }

    #[test]
    fn a_public_address_next_to_a_wildcard_is_refused() {
        let server = Server::start_with(&[(LISTEN_ADDRESSES, &format!("0.0.0.0 {PUBLIC}"))]);

        let reported = document(&server);
        drop(server);

        assert_eq!(reported["wildcardConfigured"], true, "{reported}");
        let listed = reported["addresses"]
            .as_array()
            .and_then(|entries| entries.iter().find(|entry| entry["address"] == PUBLIC))
            .unwrap_or_else(|| panic!("no entry for {PUBLIC}: {reported}"));
        assert_refused(listed);
    }

    #[test]
    fn with_public_addresses_allowed_a_public_address_is_bound() {
        let server =
            Server::start_with(&[(LISTEN_ADDRESSES, PUBLIC), (ALLOW_PUBLIC_ADDRESSES, "1")]);
        let port = server.port;

        assert_eq!(document(&server)["publicAddressesAllowed"], true);
        let listed = entry(&server, PUBLIC);
        assert_eq!(listed["listening"], false, "{listed}");
        assert!(listed["problem"].is_string(), "{listed}");
        assert_ne!(listed["problem"], REFUSED, "{listed}");
        let stderr = stderr_after_shutdown(server);
        assert!(
            stderr.contains(
                " board-server: public addresses are allowed (SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES): the board may be reachable from the internet, with no authentication\n"
            ),
            "{stderr}"
        );
        assert!(
            stderr.contains(&format!("cannot listen on {PUBLIC}:{port} yet: ")),
            "{stderr}"
        );
    }

    #[test]
    fn a_bad_allow_public_addresses_value_ends_the_server_with_the_reason() {
        let state = tempfile::tempdir().expect("state directory");
        let home = tempfile::tempdir().expect("home directory");
        let mut serve = command(state.path(), free_port(), home.path());
        serve.env(ALLOW_PUBLIC_ADDRESSES, "maybe");

        let exit = run_to_exit(serve);

        assert_eq!(exit.status.code(), Some(1));
        assert_eq!(exit.stdout, "");
        assert_eq!(
            exit.stderr,
            "board-server: SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES must be 1, true or yes to switch it on, or 0, false or no, got \"maybe\"\n"
        );
    }

    /// An address in `100.64.0.0/10`, which this machine may or may not have.
    fn shared_range_address() -> Ipv4Addr {
        let host = RandomState::new().hash_one("shared range") & u64::from(u32::MAX >> 10);
        let host = u32::try_from(host).expect("22 bits fit in an IPv4 address");
        Ipv4Addr::from(host | 100 << 24 | 64 << 16)
    }

    #[test]
    fn a_shared_range_address_is_not_refused() {
        let address = shared_range_address().to_string();
        let server = Server::start_with(&[(LISTEN_ADDRESSES, &address)]);

        let listed = entry(&server, &address);
        assert_eq!(listed["class"], "tailnet", "{listed}");
        assert_ne!(listed["problem"], REFUSED, "{listed}");
        let port = server.port;
        let stderr = stderr_after_shutdown(server);
        assert!(!stderr.contains("not serving"), "{stderr}");
        if listed["listening"] == true {
            return;
        }
        assert_eq!(listed["listening"], false, "{listed}\n{stderr}");
        assert!(listed["problem"].is_string(), "{listed}\n{stderr}");
        let wanted = format!("cannot listen on {address}:{port} yet: ");
        assert!(
            stderr
                .lines()
                .any(|line| line.contains(&wanted) && line.ends_with("; trying again every 2 s")),
            "{listed}\n{stderr}"
        );
    }

    #[test]
    fn an_address_that_frees_up_is_bound_by_the_retry() {
        let port = free_port();
        let holder = TcpListener::bind((LAN, port)).expect("the address is free");
        let server = Server::start_on_with(
            Rc::new(tempfile::tempdir().expect("state directory")),
            port,
            &[(LISTEN_ADDRESSES, "127.0.0.2")],
        );
        assert_eq!(entry(&server, "127.0.0.2")["listening"], false);

        drop(holder);

        wait_until(
            "the address was never bound",
            Duration::from_secs(5),
            || entry(&server, "127.0.0.2")["listening"] == true,
        );
        assert_health(&server.get_from(LAN, &format!("127.0.0.2:{port}"), "/health"));
    }

    #[test]
    fn all_ipv4_interfaces_replace_the_loopback_socket() {
        let server =
            Server::start_with(&[(LISTEN_ADDRESSES, "0.0.0.0"), (HOST_NAMES, "127.0.0.2")]);
        let port = server.port;

        assert_health(&server.get("/health"));
        assert_health(&server.get_from(LAN, &format!("127.0.0.2:{port}"), "/health"));
        let all = entry(&server, "0.0.0.0");
        assert_eq!(all["listening"], true);
        assert!(all.get("url").is_none(), "{all}");
    }

    #[test]
    fn an_ipv6_address_gets_a_socket_of_its_own() {
        if let Err(error) = TcpListener::bind("[::1]:0") {
            eprintln!("no IPv6 loopback here: {error}");
            return;
        }
        let server = Server::start_with(&[(LISTEN_ADDRESSES, "::1")]);
        let port = server.port;

        assert_health(&server.get_from(
            IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
            &format!("[::1]:{port}"),
            "/health",
        ));
        assert_health(&server.get("/health"));
    }

    #[test]
    fn all_ipv6_interfaces_serve_the_other_ipv6_addresses() {
        for address in ["[::1]:0", "[::]:0"] {
            if let Err(error) = TcpListener::bind(address) {
                eprintln!("cannot bind {address} here: {error}");
                return;
            }
        }
        let server = Server::start_with(&[(LISTEN_ADDRESSES, "::1 ::")]);
        let port = server.port;

        assert_health(&server.get_from(
            IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
            &format!("[::1]:{port}"),
            "/health",
        ));
        wait_until(
            "the IPv6 wildcard was never bound",
            Duration::from_secs(5),
            || entry(&server, "::")["listening"] == true,
        );
        assert_eq!(entry(&server, "::1")["listening"], true);
        let stderr = stderr_after_shutdown(server);
        assert!(!stderr.contains("cannot listen"), "{stderr}");
    }

    #[test]
    fn a_listen_address_that_is_not_an_ip_address_ends_the_server_with_the_reason() {
        let state = tempfile::tempdir().expect("state directory");
        let home = tempfile::tempdir().expect("home directory");
        let mut serve = command(state.path(), free_port(), home.path());
        serve.env(LISTEN_ADDRESSES, "pc.lan");

        let exit = run_to_exit(serve);

        assert_eq!(exit.status.code(), Some(1));
        assert_eq!(exit.stdout, "");
        assert_eq!(
            exit.stderr,
            "board-server: SESSION_BOARD_LISTEN_ADDRESSES must list IP addresses, got \"pc.lan\"\n"
        );
    }

    #[test]
    fn the_shutdown_request_ends_a_server_with_a_listen_address() {
        let mut server = Server::start_with(&[(LISTEN_ADDRESSES, "127.0.0.2")]);
        assert_eq!(entry(&server, "127.0.0.2")["listening"], true);

        let reply = server.request("POST", "/api/shutdown", "{}");
        let asked = Instant::now();
        let status = server.wait_for_exit(STOP_TIMEOUT);

        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert!(status.success(), "{status}");
        assert!(asked.elapsed() < STOP_TIMEOUT);
    }
}
