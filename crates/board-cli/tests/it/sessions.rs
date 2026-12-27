#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::ffi::OsString;
use std::fs;
use std::net::{Ipv4Addr, TcpStream};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use board_session_host::Size;
use board_session_host::ledger::FIXED_RESET;
use board_session_host::protocol::{Message, Role};
use board_session_host::socket_dir::SessionName;
use rustix::process::Signal;
use tempfile::TempDir;

use crate::common::Board;
use crate::pty::{
    FakeSessionHost, PATIENCE, Peer, Running, Sandbox, Terminal, assert_refused, launch_args,
    path_arg, report_dir, wait_until,
};

const SIZE: Size = Size { cols: 97, rows: 31 };
const WIDE: Size = Size {
    cols: 120,
    rows: 40,
};
const NO_SESSIONS: &str = "no controllable sessions are running\n";
const CAGE_REFUSAL: &str = "this runs on the host, not inside a cage: a cage cannot reach the \
     sessions' control sockets; run it in a terminal on the host";
const NO_RUNTIME_DIRECTORY: &str =
    "$XDG_RUNTIME_DIR is not set, and the sessions' control sockets live there";

/// Prints `READY`, then waits for a line of input and exits 0.
const READY_THEN_A_LINE: &str = "#!/bin/sh\nprintf READY\nhead -c 1 >/dev/null\n";
/// Prints `READY`, then answers every line with `got:<line>` until it reads `quit`, and exits 0.
const ANSWERING_PROGRAM: &str = "#!/bin/sh\n\
    printf READY\n\
    while read -r line; do\n\
      printf 'got:%s\\n' \"$line\"\n\
      [ \"$line\" = quit ] && exit 0\n\
    done\n";

/// A sandbox whose `claude` and `claude-cage` both print `READY` and wait for a line of input.
fn sandbox() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.stand_in("claude", READY_THEN_A_LINE);
    sandbox.stand_in("claude-cage", READY_THEN_A_LINE);
    sandbox
}

/// A session started on a terminal of its own, in a directory of its own.
struct Launched {
    terminal: Terminal,
    launcher: Running,
    directory: TempDir,
}

fn launch<I, S>(sandbox: &Sandbox, args: I, size: Size) -> Launched
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let directory = report_dir();
    let terminal = Terminal::new(size);
    let mut command = sandbox.session_command(&terminal, args);
    command.current_dir(directory.path());
    let launcher = Running::spawn(command);
    terminal.wait_for(b"READY");
    Launched {
        terminal,
        launcher,
        directory,
    }
}

impl Launched {
    /// The directory the program was started in, as the session reports it.
    fn directory(&self) -> String {
        fs::canonicalize(self.directory.path())
            .expect("the working directory")
            .to_str()
            .expect("a UTF-8 path")
            .to_owned()
    }

    /// Ends the program, which exits 0 on a line of input, and waits for the launcher.
    fn end(mut self) {
        self.terminal.write(b"\r");
        assert_eq!(self.launcher.wait().code(), Some(0));
    }
}

/// One line of the listing.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    name: String,
    kind: String,
    location: String,
    size: String,
    viewers: String,
    directory: String,
}

impl Row {
    fn running(name: &str, location: &str, size: Size, viewers: &str, directory: &str) -> Self {
        Self {
            name: name.to_owned(),
            kind: "claude".to_owned(),
            location: location.to_owned(),
            size: format!("{}x{}", size.cols, size.rows),
            viewers: viewers.to_owned(),
            directory: directory.to_owned(),
        }
    }

    /// The row of a session that cannot be described, which says why in the last column.
    fn unavailable(name: &str, reason: &str) -> Self {
        Self {
            name: name.to_owned(),
            kind: "-".to_owned(),
            location: "-".to_owned(),
            size: "-".to_owned(),
            viewers: "-".to_owned(),
            directory: reason.to_owned(),
        }
    }
}

/// The rows of a listing, cut at the columns that its header starts.
fn rows(listing: &str) -> Vec<Row> {
    if listing == NO_SESSIONS {
        return Vec::new();
    }
    let mut lines = listing.lines();
    let header = lines.next().expect("a header");
    let [name, kind, location, size, viewers, directory] =
        ["NAME", "KIND", "WHERE", "SIZE", "VIEWERS", "DIRECTORY"].map(|column| {
            header
                .find(column)
                .unwrap_or_else(|| panic!("no {column} column in {header:?}"))
        });
    lines
        .map(|line| {
            let cell = |from: usize, to: usize| line[from..to].trim_end().to_owned();
            Row {
                name: cell(name, kind),
                kind: cell(kind, location),
                location: cell(location, size),
                size: cell(size, viewers),
                viewers: cell(viewers, directory),
                directory: line[directory..].to_owned(),
            }
        })
        .collect()
}

fn list_with(mut command: Command) -> String {
    let output = command.output().expect("list runs");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8 on stdout")
}

fn list(sandbox: &Sandbox) -> String {
    list_with(sandbox.command(["list"]))
}

fn listed(sandbox: &Sandbox) -> Vec<Row> {
    rows(&list(sandbox))
}

fn viewers_of(sandbox: &Sandbox, name: &str) -> Option<String> {
    listed(sandbox)
        .into_iter()
        .find(|row| row.name == name)
        .map(|row| row.viewers)
}

fn wait_for_viewers(sandbox: &Sandbox, name: &str, viewers: &str) {
    wait_until(
        || viewers_of(sandbox, name).as_deref() == Some(viewers),
        PATIENCE,
        &format!("session {name} to show {viewers} as its viewers"),
    );
}

fn detach(sandbox: &Sandbox, name: &str) -> String {
    let output = sandbox
        .command(["detach", name])
        .output()
        .expect("detach runs");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8 on stdout")
}

/// The names in the control socket directory, sorted; none when it does not exist.
fn entries(sandbox: &Sandbox) -> Vec<String> {
    let Ok(read) = fs::read_dir(sandbox.socket_dir()) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .into_string()
                .expect("a UTF-8 name")
        })
        .collect();
    names.sort();
    names
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).expect("the file").permissions().mode() & 0o777
}

fn lock_path(sandbox: &Sandbox, name: &str) -> PathBuf {
    sandbox.socket_dir().join(format!("{name}.lock"))
}

fn environment(sandbox: &Sandbox, variable: &str) -> OsString {
    sandbox
        .env()
        .into_iter()
        .find(|(name, _)| name == variable)
        .map(|(_, value)| value)
        .expect("the sandbox sets the variable")
}

/// Whether anything accepts connections on the board server port the sandbox gives its processes.
fn board_port_is_taken(sandbox: &Sandbox) -> bool {
    let port: u16 = environment(sandbox, "AGENT_BOARD_PORT")
        .to_str()
        .and_then(|port| port.parse().ok())
        .expect("a port");
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// Starts a session, kills its session host and waits until the terminal guard has reset the
/// terminal, which leaves the control socket and the lock file behind. The terminal is returned
/// so that it stays open.
fn leave_a_leftover(sandbox: &Sandbox, name: &str) -> Terminal {
    let mut session = launch(sandbox, launch_args(name, &[]), SIZE);
    assert!(sandbox.socket_path(name).exists());

    session.launcher.signal(Signal::KILL);
    session.launcher.wait();

    session.terminal.wait_for(FIXED_RESET);
    assert!(sandbox.socket_path(name).exists());
    assert!(lock_path(sandbox, name).exists());
    session.terminal
}

#[test]
fn list_says_so_when_there_is_no_session() {
    let sandbox = sandbox();
    assert_eq!(list(&sandbox), NO_SESSIONS);

    fs::create_dir(sandbox.socket_dir()).expect("the socket directory");
    assert_eq!(list(&sandbox), NO_SESSIONS);

    for name in ["api.error", "web.error"] {
        fs::write(sandbox.socket_dir().join(name), "{}\n").expect("an error file");
    }
    assert_eq!(list(&sandbox), NO_SESSIONS);
    assert_eq!(entries(&sandbox), ["api.error", "web.error"]);
}

#[test]
fn list_shows_the_running_sessions_in_name_order_and_how_many_viewers_each_has() {
    let sandbox = sandbox();
    let web = launch(&sandbox, launch_args("web", &[]), SIZE);
    let api = launch(&sandbox, ["launch", "--name", "api"], WIDE);
    let (web_directory, api_directory) = (web.directory(), api.directory());
    let web_row = |viewers: &str| Row::running("web", "host", SIZE, viewers, &web_directory);
    let api_row = |viewers: &str| Row::running("api", "cage", WIDE, viewers, &api_directory);

    assert_eq!(
        listed(&sandbox),
        [api_row("1 desktop"), web_row("1 desktop")]
    );

    let viewer = Terminal::new(SIZE);
    let mut attach = sandbox.attach(&viewer, "web");
    wait_for_viewers(&sandbox, "web", "2 desktop");
    assert_eq!(
        listed(&sandbox),
        [api_row("1 desktop"), web_row("2 desktop")]
    );

    let mut browser = Peer::connect(&sandbox, "api", Role::Server);
    browser.info();
    browser.join();
    browser.wait_for(
        |message| matches!(message, Message::Responder { .. }),
        PATIENCE,
    );
    wait_for_viewers(&sandbox, "api", "1 desktop, 1 browser");
    assert_eq!(
        listed(&sandbox),
        [api_row("1 desktop, 1 browser"), web_row("2 desktop")]
    );

    browser.close();
    wait_for_viewers(&sandbox, "api", "1 desktop");
    web.end();
    assert_eq!(attach.wait().code(), Some(0));
    api.end();
    assert_eq!(listed(&sandbox), []);
}

#[test]
fn list_is_the_same_with_and_without_a_board_server_and_never_starts_one() {
    let sandbox = sandbox();
    let session = launch(&sandbox, launch_args("steady", &[]), SIZE);
    let state = environment(&sandbox, "AGENT_BOARD_STATE");

    let without_server = list(&sandbox);

    assert!(!board_port_is_taken(&sandbox));
    assert_eq!(
        fs::read_dir(&state).expect("the state directory").count(),
        0,
        "list left something in the state directory"
    );
    let board = Board::serving();
    let mut command = sandbox.command(["list"]);
    command
        .env("AGENT_BOARD_STATE", board.state())
        .env("AGENT_BOARD_PORT", board.port.to_string());

    let with_server = list_with(command);

    assert_eq!(with_server, without_server);
    assert_eq!(rows(&with_server).len(), 1, "{with_server}");
    assert!(board.answers(), "the board server runs on");
    session.end();
}

#[test]
fn list_removes_the_leftovers_of_a_killed_session_host_and_nothing_else() {
    let sandbox = sandbox();
    let _terminal = leave_a_leftover(&sandbox, "ghost");
    let error_file = sandbox.socket_dir().join("ghost.error");
    fs::write(&error_file, "{}\n").expect("an error file");
    let live = launch(&sandbox, launch_args("live", &[]), SIZE);

    let rows = listed(&sandbox);

    assert_eq!(
        rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
        ["live"]
    );
    assert_eq!(entries(&sandbox), ["ghost.error", "live.lock", "live.sock"]);
    assert!(error_file.exists());
    live.end();
}

#[test]
fn detach_removes_the_leftovers_of_a_killed_session_host_and_says_there_is_no_session() {
    let sandbox = sandbox();
    let _terminal = leave_a_leftover(&sandbox, "ghost");

    let output = sandbox
        .command(["detach", "ghost"])
        .output()
        .expect("detach runs");

    assert_refused(&output, "detach: there is no session named ghost");
    assert_eq!(entries(&sandbox), Vec::<String>::new());
}

#[test]
fn a_socket_whose_name_is_claimed_is_listed_as_not_answering_and_kept_until_it_is_let_go() {
    let sandbox = sandbox();
    let directory = sandbox.socket_directory();
    directory.ensure().expect("the socket directory");
    let [silent, starting] =
        ["silent", "starting"].map(|name| name.parse::<SessionName>().expect("a name"));
    let silent_claim = directory.claim(&silent).expect("the name is free");
    let starting_claim = directory.claim(&starting).expect("the name is free");
    // Connecting to a listener that never accepts succeeds and then gets no answer; connecting to
    // a socket nobody listens on is refused.
    let never_accepting = UnixListener::bind(directory.socket_path(&silent)).expect("a socket");
    drop(UnixListener::bind(directory.socket_path(&starting)).expect("a socket"));

    let held = listed(&sandbox);

    let not_answering = |name: &str| Row::unavailable(name, "not answering");
    assert_eq!(held, [not_answering("silent"), not_answering("starting")]);
    assert_eq!(
        entries(&sandbox),
        [
            "silent.lock",
            "silent.sock",
            "starting.lock",
            "starting.sock"
        ]
    );

    drop(never_accepting);
    silent_claim.release().expect("the claim is given up");
    starting_claim.release().expect("the claim is given up");

    assert_eq!(listed(&sandbox), []);
    assert_eq!(entries(&sandbox), Vec::<String>::new());
}

#[test]
fn list_shows_a_session_host_it_cannot_read_and_still_lists_the_running_sessions() {
    let sandbox = sandbox();
    let live = launch(&sandbox, launch_args("live", &[]), SIZE);
    let _old = FakeSessionHost::start(&sandbox, "old", &[0]);
    let _mute = FakeSessionHost::start(&sandbox, "mute", &[1]);

    let rows = listed(&sandbox);

    assert_eq!(
        rows,
        [
            Row::running("live", "host", SIZE, "1 desktop", &live.directory()),
            Row::unavailable(
                "mute",
                "cannot be read: it closed the connection without sending the session information"
            ),
            Row::unavailable(
                "old",
                "cannot be reached: started by an agent-board that speaks protocol version 0; \
                 this one speaks 1"
            ),
        ]
    );
    live.end();
}

#[test]
fn a_running_session_holds_a_private_socket_and_lock_and_an_unnamed_one_leaves_nothing() {
    let sandbox = sandbox();
    let session = launch(&sandbox, ["launch", "--host"], SIZE);

    let [lock, socket] = &entries(&sandbox)[..] else {
        panic!("a lock and a socket: {:?}", entries(&sandbox));
    };
    let name = socket.strip_suffix(".sock").expect("a socket");
    assert_eq!(lock, &format!("{name}.lock"));
    assert_eq!(mode_of(&sandbox.socket_dir()), 0o700);
    assert_eq!(mode_of(&sandbox.socket_dir().join(socket)), 0o600);
    assert_eq!(mode_of(&sandbox.socket_dir().join(lock)), 0o600);
    assert!(
        fs::symlink_metadata(sandbox.socket_dir().join(socket))
            .expect("the control socket")
            .file_type()
            .is_socket()
    );

    session.end();

    assert_eq!(entries(&sandbox), Vec::<String>::new());
}

#[test]
fn a_named_session_whose_program_ended_before_a_server_joined_leaves_only_its_error_file() {
    let sandbox = sandbox();
    let session = launch(&sandbox, launch_args("named", &[]), SIZE);
    assert_eq!(entries(&sandbox), ["named.lock", "named.sock"]);
    assert_eq!(mode_of(&lock_path(&sandbox, "named")), 0o600);

    session.end();

    assert_eq!(entries(&sandbox), ["named.error"]);
    assert_eq!(mode_of(&sandbox.socket_dir().join("named.error")), 0o600);
}

#[test]
fn detach_lets_go_of_every_desktop_viewer_and_the_session_carries_on_for_a_new_attach() {
    let sandbox = sandbox();
    sandbox.stand_in("claude", ANSWERING_PROGRAM);
    let mut session = launch(&sandbox, launch_args("carry", &[]), SIZE);
    let viewer = Terminal::new(SIZE);
    let mut attach = sandbox.attach(&viewer, "carry");
    wait_for_viewers(&sandbox, "carry", "2 desktop");

    let said = detach(&sandbox, "carry");

    assert_eq!(said, "session carry carries on; 2 desktop viewers let go\n");
    assert_eq!(attach.wait().code(), Some(0));
    session
        .terminal
        .wait_for(b"agent-board: this terminal has let go of session carry, which carries on.");
    session
        .terminal
        .wait_for(b"Rejoin it with: agent-board attach carry. You can close this terminal.");
    assert!(
        session.launcher.try_wait().is_none(),
        "the launcher runs on"
    );
    wait_for_viewers(&sandbox, "carry", "none");
    assert_eq!(
        detach(&sandbox, "carry"),
        "session carry carries on; it had no desktop viewer\n"
    );

    let rejoining = Terminal::new(SIZE);
    let mut rejoined = sandbox.attach(&rejoining, "carry");
    wait_for_viewers(&sandbox, "carry", "1 desktop");
    rejoining.write(b"ping\r");
    rejoining.wait_for(b"got:ping");
    rejoining.write(b"quit\r");
    assert_eq!(rejoined.wait().code(), Some(0));
    assert_eq!(session.launcher.wait().code(), Some(0));
}

/// The commands that need the control sockets, with the arguments they are given.
fn socket_commands() -> [Vec<&'static str>; 3] {
    [
        vec!["list"],
        vec!["detach", "nowhere"],
        vec!["attach", "nowhere"],
    ]
}

#[test]
fn list_detach_and_attach_are_refused_inside_a_cage() {
    let sandbox = sandbox();

    for args in socket_commands() {
        let output = sandbox
            .command(&args)
            .env("AGENT_CAGE", "1")
            .output()
            .expect("the command runs");

        assert_refused(&output, &format!("{}: {CAGE_REFUSAL}", args[0]));
    }
    assert!(!sandbox.socket_dir().exists());
}

#[test]
fn list_detach_and_attach_are_refused_without_a_runtime_directory() {
    let sandbox = sandbox();

    for args in socket_commands() {
        let output = sandbox
            .command(&args)
            .env_remove("AGENT_BOARD_RUNTIME_DIR")
            .output()
            .expect("the command runs");

        assert_refused(&output, &format!("{}: {NO_RUNTIME_DIRECTORY}", args[0]));
    }
    assert!(!sandbox.socket_dir().exists());
}

#[test]
fn detach_of_an_unknown_session_is_refused() {
    let sandbox = sandbox();

    let output = sandbox
        .command(["detach", "nowhere"])
        .output()
        .expect("detach runs");

    assert_refused(&output, "detach: there is no session named nowhere");
}

#[test]
fn a_session_goes_on_after_its_launching_terminal_has_gone_and_attach_rejoins_it() {
    let sandbox = sandbox();
    let reports = report_dir();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         printf READY\n\
         while [ ! -e \"$1/gone\" ]; do sleep 0.05; done\n\
         printf WHILE-GONE\n\
         touch \"$1/produced\"\n\
         while [ ! -e \"$1/rejoined\" ]; do sleep 0.05; done\n\
         printf AFTER-REJOIN\n\
         head -c 1 >/dev/null\n",
    );
    let mut session = launch(
        &sandbox,
        launch_args("headless", &[path_arg(reports.path())]),
        SIZE,
    );

    session.terminal.hang_up();
    fs::write(reports.path().join("gone"), "").expect("the gone file");
    wait_until(
        || reports.path().join("produced").exists(),
        PATIENCE,
        "the program to produce output without a terminal",
    );

    assert!(
        session.launcher.try_wait().is_none(),
        "the launcher runs on"
    );
    assert_eq!(
        listed(&sandbox),
        [Row::running(
            "headless",
            "host",
            SIZE,
            "none",
            &session.directory()
        )]
    );
    let rejoining = Terminal::new(SIZE);
    let mut attach = sandbox.attach(&rejoining, "headless");
    fs::write(reports.path().join("rejoined"), "").expect("the rejoined file");
    rejoining.wait_for(b"AFTER-REJOIN");
    rejoining.write(b"\r");
    assert_eq!(attach.wait().code(), Some(0));
    assert_eq!(session.launcher.wait().code(), Some(0));
}
