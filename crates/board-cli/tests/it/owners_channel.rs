//! The owner's channel, end to end: the socket a server opens, and which of the commands go over
//! it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::io;
use std::net::{Ipv4Addr, Shutdown, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;

use crate::cleanup::{DAY, dead_session};
use crate::common::{Board, FakeServer, Output, wait_until};
use crate::push::{ID, store_subscription};

const PATIENCE: Duration = Duration::from_secs(10);
const NOT_RUNNING: &str = "the board server is not running, and this command does not start it";

fn failed(message: &str) -> Output {
    Output {
        code: Some(1),
        stdout: String::new(),
        stderr: format!("agent-board: {message}\n"),
    }
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).expect("the file").permissions().mode() & 0o777
}

/// A running server whose runtime directory does not exist, and the directory it would be in.
fn serving_without_a_runtime_directory() -> (Board, TempDir) {
    let parent = tempfile::tempdir().expect("a temporary directory");
    let runtime = parent.path().join("missing");
    let runtime = runtime.to_str().expect("a UTF-8 path");
    let board = Board::serving_with(&[("AGENT_BOARD_RUNTIME_DIR", runtime)]);
    (board, parent)
}

/// Stands between the commands and the owner's channel of a running server, and counts the
/// connections it passes on.
struct Relay {
    connections: Arc<AtomicUsize>,
}

impl Relay {
    fn before(board: &Board) -> Self {
        let path = board.owners_channel();
        let aside = path.with_extension("aside");
        fs::rename(&path, &aside).expect("the server's socket is moved aside");
        let listener = UnixListener::bind(&path).expect("the relay's socket");
        let connections = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&connections);
        thread::spawn(move || {
            for client in listener.incoming() {
                count.fetch_add(1, Ordering::SeqCst);
                let client = client.expect("a connection");
                let server = UnixStream::connect(&aside).expect("the server");
                pass_on(&client, &server);
                pass_on(&server, &client);
            }
        });
        Self { connections }
    }

    /// The connections since the last call.
    fn taken(&self) -> usize {
        self.connections.swap(0, Ordering::SeqCst)
    }
}

/// Copies what `from` sends to `to` until it ends, on a thread of its own.
fn pass_on(from: &UnixStream, to: &UnixStream) {
    let mut from = from.try_clone().expect("a second handle");
    let mut to = to.try_clone().expect("a second handle");
    thread::spawn(move || {
        let _ = io::copy(&mut from, &mut to);
        let _ = to.shutdown(Shutdown::Write);
    });
}

/// Runs each command the owner has with what it should leave, where the server holds one
/// subscription and has push notifications and the usage switched off.
fn run_the_owners_commands(board: &Board, mut after_each: impl FnMut(&[&str])) {
    let mut run = |args: &[&str]| {
        let output = board.sb(args);
        after_each(args);
        output
    };

    let list = run(&["push", "list"]);
    assert_eq!(list.code, Some(0), "{list:?}");
    assert!(list.stdout.starts_with(ID), "{list:?}");
    let status = run(&["push", "status"]);
    assert_eq!(status.code, Some(0), "{status:?}");
    assert!(
        status.stdout.contains("subscriptions: 1 of 8\n"),
        "{status:?}"
    );
    assert_eq!(
        run(&["push", "test"]),
        failed("push notifications are off: the setting is not on")
    );
    let removed = run(&["push", "remove", ID]);
    assert_eq!(removed.code, Some(0), "{removed:?}");
    assert_eq!(
        run(&["push", "list"]),
        Output::of(0, "no device is subscribed\n")
    );
    let usage = run(&["usage"]);
    assert_eq!(usage.code, Some(0), "{usage:?}");
    assert!(
        usage.stdout.starts_with("reading the usage is off"),
        "{usage:?}"
    );
}

#[test]
fn what_the_owner_does_goes_over_the_socket() {
    let board = Board::serving();
    store_subscription(&board);
    let dead = dead_session(board.state(), "gone", 10 * DAY);
    let relay = Relay::before(&board);

    run_the_owners_commands(&board, |args| assert!(relay.taken() > 0, "{args:?}"));

    let listed = board.sb(&["cleanup", "--dry-run"]);
    assert_eq!(listed.code, Some(0), "{listed:?}");
    assert!(listed.stdout.contains("  gone\n"), "{listed:?}");
    assert!(relay.taken() > 0);
    assert!(dead.exists());
    let removed = board.sb(&["cleanup", "--yes"]);
    assert_eq!(removed.code, Some(0), "{removed:?}");
    assert!(relay.taken() > 0);
    assert!(!dead.exists());
}

#[test]
fn a_command_of_a_session_goes_over_the_port_also_when_the_user_types_it() {
    let board = Board::serving();
    board.session("s1", &json!({"title": "Made up"}));
    let relay = Relay::before(&board);

    let shown = board.sb(&["show", "--session", "s1"]);

    assert_eq!(shown.code, Some(0), "{shown:?}");
    assert_eq!(relay.taken(), 0);
}

#[test]
fn a_server_without_a_runtime_directory_says_so_once_and_answers_all_but_a_cleanup() {
    let (board, parent) = serving_without_a_runtime_directory();
    store_subscription(&board);
    let dead = dead_session(board.state(), "gone", 10 * DAY);

    run_the_owners_commands(&board, |_| {});

    for args in [&["cleanup", "--dry-run"][..], &["cleanup", "--yes"]] {
        let refused = board.sb(args);
        assert_eq!(refused.code, Some(1), "{refused:?}");
        assert_eq!(
            refused.stderr,
            "agent-board: cleanup: nothing was removed: cleanup is not answered on the port; run \
             `agent-board cleanup` on the board's computer\n"
        );
    }
    assert!(dead.exists());
    let log = board.server_log();
    assert_eq!(log.matches("no owner's channel").count(), 1, "{log}");
    assert_eq!(
        fs::read_dir(parent.path())
            .expect("the directory above")
            .count(),
        0
    );
}

#[test]
fn only_the_user_can_reach_the_socket_and_no_list_of_sessions_has_it() {
    let board = Board::serving();
    let channel = board.owners_channel();

    assert_eq!(mode_of(&channel), 0o600);
    assert_eq!(
        mode_of(channel.parent().expect("the socket directory")),
        0o700
    );
    assert_eq!(
        board.sb(&["list"]),
        Output::of(0, "no controllable sessions are running\n")
    );
}

#[test]
fn a_server_that_is_asked_to_stop_removes_its_socket() {
    let board = Board::serving();
    let channel = board.owners_channel();
    assert!(channel.exists());

    board.api("POST", "shutdown", Some(&json!({})));

    assert!(wait_until(PATIENCE, || !channel.exists()));
}

#[test]
fn what_a_killed_server_leaves_is_passed_over_and_then_replaced() {
    let board = Board::serving();
    let channel = board.owners_channel();
    board.stop_serving();
    assert!(channel.exists());

    assert_eq!(board.sb(&["usage"]), failed(NOT_RUNNING));
    {
        let answer = json!({"enabled": false});
        let server = FakeServer::start(board.port, vec![(200, answer)]);
        let usage = board.sb(&["usage"]);
        assert_eq!((usage.code, usage.stderr.as_str()), (Some(0), ""));
        assert_eq!(server.requests().len(), 1);
    }

    board.start_serving();
    let cleaned = board.sb(&["cleanup", "--yes"]);
    assert_eq!(cleaned, Output::of(0, "Nothing to remove.\n"));
}

#[test]
fn a_channel_that_answers_stops_the_start_and_stays_usable() {
    let board = Board::without_service();
    let channel = board.owners_channel();
    fs::create_dir(channel.parent().expect("the socket directory")).expect("the directory");
    let other = UnixListener::bind(&channel).expect("the other server's socket");

    let refused = board.sb(&["serve"]);

    assert_eq!(refused.code, Some(1), "{refused:?}");
    assert_eq!(refused.stdout, "", "no banner");
    let sentence = format!(
        "board-server: another board server answers on the owner's channel {}",
        channel.display()
    );
    assert_eq!(refused.stderr.lines().last(), Some(&*sentence));
    assert!(!board.answers());
    other
        .set_nonblocking(true)
        .expect("a socket that does not wait");
    other.accept().expect("the connection that checked it");
    let _client = UnixStream::connect(&channel).expect("the socket still answers");
    other.accept().expect("the client");
}

/// A proxy that all the variables name which a client takes one from, and that lets every connection
/// wait.
struct NamedProxy {
    listener: TcpListener,
    address: String,
}

impl NamedProxy {
    fn new() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
        listener
            .set_nonblocking(true)
            .expect("a listener that does not wait");
        let address = listener.local_addr().expect("a bound address");
        Self {
            listener,
            address: format!("http://{address}"),
        }
    }

    fn environment(&self) -> [(&str, &str); 6] {
        [
            "ALL_PROXY",
            "all_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
        ]
        .map(|name| (name, &*self.address))
    }

    /// Runs `args` with the proxy named, which has to go as it does without one.
    fn assert_passed_over(&self, board: &Board, args: &[&str]) {
        let output = board.sb_with(args, "", &self.environment());

        assert_eq!(output, board.sb(args), "{args:?}");
        assert_eq!(output.code, Some(0), "{output:?}");
        let connection = self.listener.accept().map_err(|error| error.kind());
        assert!(
            matches!(connection, Err(io::ErrorKind::WouldBlock)),
            "{args:?} asked the proxy: {connection:?}"
        );
    }
}

#[test]
fn no_request_over_the_port_goes_through_a_proxy_of_the_environment() {
    let (board, _parent) = serving_without_a_runtime_directory();
    board.session("s1", &json!({"title": "Made up"}));
    let proxy = NamedProxy::new();

    for args in [&["show", "--session", "s1"][..], &["usage"]] {
        proxy.assert_passed_over(&board, args);
    }
}

#[test]
fn no_request_over_the_socket_goes_through_a_proxy_of_the_environment() {
    let board = Board::serving();
    let relay = Relay::before(&board);
    let proxy = NamedProxy::new();

    for args in [&["usage"][..], &["push", "list"], &["cleanup", "--dry-run"]] {
        proxy.assert_passed_over(&board, args);
        assert!(relay.taken() > 0, "{args:?}");
    }
}
