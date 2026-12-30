//! The socket protocol's compatibility rules against the real session host and the real clients:
//! the handshake picks the highest common version, unknown message types and fields are ignored,
//! and a peer with no common version is ignored by the clients and labelled by `list`.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener as StdUnixListener;
use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::pty::{
    FakeSessionHost, Frame, PATIENCE, Peer, RawClient, Running, Sandbox, Terminal, assert_refused,
    assert_same_settings, contains, frame_type, launch_args, path_arg, report_dir, size_stand_in,
    wait_for_line, wait_until,
};
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, MAX_PAYLOAD, Message, Role, SessionInfo, SessionKind, SessionLocation, ViewerInfo,
    ViewerKind,
};
use board_session_host::socket_dir::{NameClaim, SessionName};
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::runtime::Builder;
use tokio::sync::oneshot;

const SIZE: Size = Size { cols: 80, rows: 24 };
/// How long a test waits after a message that is to change nothing, to see that nothing changes.
const SETTLE: Duration = Duration::from_millis(500);
/// Prints `READY`, then runs until it is ended.
const READY_THEN_SLEEP: &str = "#!/bin/sh\nprintf READY\nexec sleep 30\n";
/// Prints `READY`, and appends every line typed at it to `input` in the directory given as its
/// first argument. Its terminal does not echo.
const INPUT_RECORDER: &str = "#!/bin/sh\n\
    stty -echo\n\
    printf READY\n\
    while IFS= read -r line; do printf '%s\\n' \"$line\" >>\"$1/input\"; done\n";
/// Message types that no version of the protocol uses, or that are retired.
const UNKNOWN_TYPES: [u16; 4] = [3, 7, 999, 65535];

/// Runs the `claude` stand-in `script` with `program_args` as session `name`, once it has printed
/// `READY`.
fn launch(
    sandbox: &Sandbox,
    name: &str,
    script: &str,
    program_args: &[&str],
) -> (Terminal, Running) {
    sandbox.stand_in("claude", script);
    let terminal = Terminal::new(SIZE);
    let launcher = sandbox.start(&terminal, launch_args(name, program_args));
    terminal.wait_for(b"READY");
    (terminal, launcher)
}

fn types(frames: &[Frame]) -> Vec<u16> {
    frames.iter().map(|frame| frame.message_type).collect()
}

fn session_info(sandbox: &Sandbox, name: &str) -> SessionInfo {
    Peer::connect(sandbox, name, Role::Listing).info()
}

/// A client of session `name` that has said hello as `role` and been told the session information.
fn client_as(sandbox: &Sandbox, name: &str, role: &str) -> RawClient {
    let mut client = RawClient::connect(sandbox, name);
    client.write_hello(&[1], role);
    client.read_frame_of_type(frame_type::SESSION_INFO);
    client
}

/// What `attach` and `detach` say of a session host that offers `versions`.
fn cannot_reach(name: &str, versions: &str) -> String {
    format!(
        "session {name} was started by an agent-board that speaks protocol version(s) \
         {versions}, and this one speaks [1]; it keeps running, but this agent-board cannot \
         reach it"
    )
}

#[test]
fn a_client_gets_the_session_host_hello_and_the_session_information_whatever_else_it_offers() {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "shared", READY_THEN_SLEEP, &[]);

    for offered in [&[1][..], &[1, 2], &[1, 7, 65535]] {
        let mut client = RawClient::connect(&sandbox, "shared");
        client.write_hello(offered, "listing");

        let frames = client.wait_for_close();

        assert_eq!(
            types(&frames),
            [frame_type::HELLO, frame_type::SESSION_INFO],
            "offering {offered:?}"
        );
        assert_eq!(
            frames[0].json(),
            json!({ "versions": [1], "role": "session-host" })
        );
        assert_eq!(frames[1].json()["name"], "shared");
    }
}

#[test]
fn a_client_with_no_common_version_gets_the_hello_and_nothing_else() {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "alone", READY_THEN_SLEEP, &[]);

    for offered in [&[0][..], &[2], &[0, 2], &[]] {
        let mut client = RawClient::connect(&sandbox, "alone");
        client.write_hello(offered, "desktop-viewer");

        let frames = client.wait_for_close();

        assert_eq!(types(&frames), [frame_type::HELLO], "offering {offered:?}");
        assert_eq!(
            frames[0].json(),
            json!({ "versions": [1], "role": "session-host" })
        );
    }
}

#[test]
fn a_client_whose_first_frame_is_not_a_hello_is_closed_without_an_answer() {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "strict", READY_THEN_SLEEP, &[]);

    for (message_type, payload) in [
        (frame_type::JOIN, &b"{}"[..]),
        (frame_type::INPUT, b"typed"),
        (frame_type::SESSION_INFO, b"{}"),
    ] {
        let mut client = RawClient::connect(&sandbox, "strict");
        client.write_frame(message_type, payload);

        assert_eq!(
            client.wait_for_close(),
            Vec::<Frame>::new(),
            "starting with type {message_type}"
        );
    }
}

#[test]
fn unknown_frames_before_the_hello_are_skipped() {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "early", READY_THEN_SLEEP, &[]);
    let mut client = RawClient::connect(&sandbox, "early");

    client.write_frame(999, b"from a later version");
    client.write_hello(&[1], "listing");

    assert_eq!(
        types(&client.wait_for_close()),
        [frame_type::HELLO, frame_type::SESSION_INFO]
    );
}

#[test]
fn a_connection_stays_open_and_working_through_frames_of_unknown_types() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (terminal, mut launcher) = launch(
        &sandbox,
        "skipping",
        INPUT_RECORDER,
        &[path_arg(reports.path())],
    );
    let mut client = RawClient::connect(&sandbox, "skipping");
    client.write_hello(&[1], "server");
    client.read_frame_of_type(frame_type::SESSION_INFO);

    client.write_frame(999, b"before the join");
    client.write_frame(frame_type::JOIN, b"{}");
    for message_type in UNKNOWN_TYPES {
        for length in [0, 1, 1000, MAX_PAYLOAD] {
            client.write_frame(message_type, &vec![b'x'; length]);
        }
    }
    client.write_frame(frame_type::INPUT, b"typed\n");

    wait_for_line(&reports.path().join("input"), "typed");
    assert!(launcher.try_wait().is_none(), "the session host runs on");
    assert_eq!(terminal.output(), b"READY", "nothing reached the terminal");
}

#[test]
fn a_hello_with_an_extra_field_is_accepted() {
    let sandbox = Sandbox::new();
    let (_terminal, _launcher) = launch(&sandbox, "extra", READY_THEN_SLEEP, &[]);
    let mut client = RawClient::connect(&sandbox, "extra");

    client.write_frame(
        frame_type::HELLO,
        br#"{"versions":[1],"role":"listing","agent":{"name":"later","build":[2,5]}}"#,
    );

    assert_eq!(
        types(&client.wait_for_close()),
        [frame_type::HELLO, frame_type::SESSION_INFO]
    );
}

#[test]
fn a_take_size_with_an_extra_field_sets_the_session_size() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("sizes");
    let (_terminal, _launcher) = launch(&sandbox, "taken", &size_stand_in(&report), &[]);
    let mut client = RawClient::connect(&sandbox, "taken");
    client.write_hello(&[1], "server");
    client.read_frame_of_type(frame_type::SESSION_INFO);

    client.write_frame(frame_type::JOIN, b"{}");
    client.write_frame(
        frame_type::TAKE_SIZE,
        br#"{"cols":100,"rows":30,"pixels":{"width":800,"height":600}}"#,
    );

    wait_for_line(&report, "30 100");
}

#[test]
fn a_release_size_from_anything_but_a_joined_browser_viewer_is_ignored() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("sizes");
    let (_terminal, _launcher) = launch(&sandbox, "ignored", &size_stand_in(&report), &[]);
    let mut browser = client_as(&sandbox, "ignored", "server");
    browser.write_frame(frame_type::JOIN, b"{}");
    browser.write_frame(frame_type::TAKE_SIZE, br#"{"cols":100,"rows":30}"#);
    wait_for_line(&report, "30 100");
    let taken = session_info(&sandbox, "ignored");
    let owner = taken.size_owner.expect("the browser viewer owns the size");
    assert_ne!(owner, 0);
    let mut desktop = client_as(&sandbox, "ignored", "desktop-viewer");
    let mut before_join = client_as(&sandbox, "ignored", "server");

    desktop.write_frame(frame_type::RELEASE_SIZE, b"{}");
    before_join.write_frame(frame_type::RELEASE_SIZE, b"{}");

    thread::sleep(SETTLE);
    let kept = session_info(&sandbox, "ignored");
    assert_eq!((kept.size_owner, kept.size), (Some(owner), taken.size));
    // Both connections still work: the one that had not joined joins, and the desktop viewer
    // takes the size by typing.
    before_join.write_frame(frame_type::JOIN, b"{}");
    desktop.write_frame(frame_type::VIEWER_SIZE, br#"{"cols":120,"rows":40}"#);
    desktop.write_frame(frame_type::INPUT, b"x");
    wait_for_line(&report, "40 120");
    wait_until(
        || {
            session_info(&sandbox, "ignored")
                .viewers
                .iter()
                .filter(|viewer| viewer.kind == ViewerKind::Browser)
                .count()
                == 2
        },
        PATIENCE,
        "the connection that had not joined to join",
    );
}

#[test]
fn a_release_size_with_an_extra_field_gives_the_size_up() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("sizes");
    let (_terminal, _launcher) = launch(&sandbox, "released", &size_stand_in(&report), &[]);
    let mut client = client_as(&sandbox, "released", "server");
    client.write_frame(frame_type::JOIN, b"{}");
    client.write_frame(frame_type::TAKE_SIZE, br#"{"cols":100,"rows":30}"#);
    wait_for_line(&report, "30 100");

    client.write_frame(frame_type::RELEASE_SIZE, br#"{"later":1}"#);

    wait_until(
        || session_info(&sandbox, "released").size_owner.is_none(),
        PATIENCE,
        "the size to be given up",
    );
    let taken = Size {
        cols: 100,
        rows: 30,
    };
    assert_eq!(session_info(&sandbox, "released").size, taken);
}

#[test]
fn a_request_to_confirm_with_an_extra_field_is_answered() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (_terminal, _launcher) = launch(
        &sandbox,
        "confirmed",
        INPUT_RECORDER,
        &[path_arg(reports.path())],
    );
    let mut client = client_as(&sandbox, "confirmed", "server");
    client.write_frame(frame_type::JOIN, b"{}");

    client.write_frame(frame_type::CONFIRM_HANDLED, br#"{"later":1}"#);

    let reply = client.read_frame_of_type(frame_type::HANDLED);
    assert_eq!(reply.payload, b"{}");
}

#[test]
fn a_viewer_size_with_an_extra_field_sets_the_session_size() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("sizes");
    let (_terminal, _launcher) = launch(&sandbox, "viewed", &size_stand_in(&report), &[]);
    let mut client = RawClient::connect(&sandbox, "viewed");
    client.write_hello(&[1], "desktop-viewer");
    client.read_frame_of_type(frame_type::SESSION_INFO);

    client.write_frame(
        frame_type::VIEWER_SIZE,
        br#"{"cols":120,"rows":40,"pixels":{"width":960,"height":800}}"#,
    );
    client.write_frame(frame_type::INPUT, b"x");

    wait_for_line(&report, "40 120");
}

#[test]
fn a_message_with_an_extra_field_is_delivered() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (_terminal, _launcher) = launch(
        &sandbox,
        "messaged",
        INPUT_RECORDER,
        &[path_arg(reports.path())],
    );
    let mut client = RawClient::connect(&sandbox, "messaged");
    client.write_hello(&[1], "server");
    client.read_frame_of_type(frame_type::SESSION_INFO);

    client.write_frame(frame_type::JOIN, b"{}");
    client.write_frame(
        frame_type::MESSAGE,
        br#"{"text":"hello there","sent_at":"2026-01-01T00:00:00Z"}"#,
    );

    wait_for_line(&reports.path().join("input"), "hello there");
}

#[test]
fn attach_and_detach_cannot_reach_a_session_host_without_a_common_version() {
    for (name, offered, shown) in [("older", &[0][..], "[0]"), ("newer", &[2], "[2]")] {
        let sandbox = Sandbox::new();
        let _fake = FakeSessionHost::start(&sandbox, name, offered);
        let terminal = Terminal::new(SIZE);
        let before = terminal.termios();

        let mut attach = sandbox.start(&terminal, ["attach", name]);
        let detach = sandbox
            .command(["detach", name])
            .output()
            .expect("detach runs");

        assert_eq!(attach.wait().code(), Some(1), "attach to {name}");
        let message = format!("agent-board: attach: {}\r\n", cannot_reach(name, shown));
        assert_eq!(terminal.wait_for(message.as_bytes()), message.as_bytes());
        assert_same_settings(&before, &terminal.termios());
        assert_refused(&detach, &format!("detach: {}", cannot_reach(name, shown)));
    }
}

#[test]
fn list_labels_a_session_host_without_a_common_version_and_keeps_it() {
    let sandbox = Sandbox::new();
    let _older = FakeSessionHost::start(&sandbox, "older", &[0]);
    let _newer = FakeSessionHost::start(&sandbox, "newer", &[2, 3]);

    for _ in 0..2 {
        let output = sandbox.command(["list"]).output().expect("list runs");

        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let listing = String::from_utf8(output.stdout).expect("a UTF-8 listing");
        let line = |name: &str| {
            listing
                .lines()
                .find(|line| line.starts_with(name))
                .unwrap_or_else(|| panic!("no line for {name}: {listing}"))
        };
        assert!(
            line("older").ends_with(
                "cannot be reached: started by an agent-board that speaks protocol version 0; \
                 this one speaks 1"
            ),
            "{listing}"
        );
        assert!(
            line("newer").ends_with(
                "cannot be reached: started by an agent-board that speaks protocol versions 2, \
                 3; this one speaks 1"
            ),
            "{listing}"
        );
        assert!(sandbox.socket_path("older").exists());
        assert!(sandbox.socket_path("newer").exists());
    }
}

#[test]
fn attach_ignores_what_it_does_not_know_and_leaves_with_the_exit_status() {
    const SNAPSHOT: &[u8] = b"the snapshot ";
    const OUTPUT: &[u8] = b"the output";
    let sandbox = Sandbox::new();
    let info = SessionInfo {
        name: "scripted".to_owned(),
        kind: SessionKind::Claude,
        location: SessionLocation::Host,
        directory: "/home/user/code/api".to_owned(),
        program_pid: 4242,
        session_host_pids: vec![4240, 1],
        size: SIZE,
        viewers: vec![ViewerInfo {
            id: 0,
            kind: ViewerKind::Desktop,
            launching: true,
        }],
        size_owner: Some(0),
        takes_deliveries: false,
        resumed_start: None,
    };
    let _host = ScriptedSessionHost::start(
        &sandbox,
        "scripted",
        vec![
            Step::Message(Message::SessionInfo(info)),
            Step::Frame(999, b"from a later version"),
            Step::Message(Message::Size(SIZE)),
            Step::Message(Message::Snapshot(SNAPSHOT.to_vec())),
            Step::Frame(3, b"{}"),
            Step::Message(Message::Output(OUTPUT.to_vec())),
            Step::Message(Message::Exit { exit_code: 4 }),
        ],
    );
    let terminal = Terminal::new(SIZE);
    let before = terminal.termios();

    let mut attach = sandbox.attach(&terminal, "scripted");

    assert_eq!(attach.wait().code(), Some(4));
    let shown = terminal.wait_for(OUTPUT);
    assert!(
        contains(&shown, &[SNAPSHOT, OUTPUT].concat()),
        "{}",
        shown.escape_ascii()
    );
    assert_same_settings(&before, &terminal.termios());
}

/// What a [`ScriptedSessionHost`] sends after the handshake.
enum Step {
    Message(Message),
    /// A frame as it is on the wire, of any message type.
    Frame(u16, &'static [u8]),
}

/// A session host that is not one: it holds a session's name and control socket like the real
/// one, speaks version 1, and sends one connection the messages of its script, in order, between
/// the handshake and closing the connection.
struct ScriptedSessionHost {
    socket: PathBuf,
    claim: Option<NameClaim>,
    stop: Option<oneshot::Sender<()>>,
    server: Option<JoinHandle<()>>,
}

impl ScriptedSessionHost {
    fn start(sandbox: &Sandbox, name: &str, script: Vec<Step>) -> Self {
        let directory = sandbox.socket_directory();
        directory.ensure().expect("the socket directory");
        let name: SessionName = name.parse().expect("a valid session name");
        let claim = directory.claim(&name).expect("the name is free");
        let socket = directory.socket_path(&name);
        let listener = StdUnixListener::bind(&socket).expect("the socket binds");
        fs::set_permissions(&socket, Permissions::from_mode(0o600)).expect("the socket is private");
        listener
            .set_nonblocking(true)
            .expect("the listener is non-blocking");

        let (stop, stopped) = oneshot::channel();
        let server = thread::Builder::new()
            .name("scripted-session-host".into())
            .spawn(move || serve(listener, script, stopped))
            .expect("the scripted session host starts");
        Self {
            socket,
            claim: Some(claim),
            stop: Some(stop),
            server: Some(server),
        }
    }
}

impl Drop for ScriptedSessionHost {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
        let _ = fs::remove_file(&self.socket);
        if let Some(claim) = self.claim.take() {
            let _ = claim.release();
        }
    }
}

fn serve(listener: StdUnixListener, script: Vec<Step>, stopped: oneshot::Receiver<()>) {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the scripted session host's runtime");
    runtime.block_on(async move {
        let listener = tokio::net::UnixListener::from_std(listener).expect("the listener");
        let serving = async {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let ours = Hello::new(Role::SessionHost);
            if protocol::accept(&mut stream, &ours).await.is_err() {
                return;
            }
            if play(&mut stream, script).await.is_err() {
                return;
            }
            // Whatever the viewer says on its way out is read, so that closing the connection
            // does not reset what it has not read yet.
            while let Ok(Some(_)) = protocol::read_message(&mut stream).await {}
        };
        tokio::select! {
            () = serving => {}
            _ = stopped => {}
        }
    });
}

async fn play(stream: &mut UnixStream, script: Vec<Step>) -> io::Result<()> {
    for step in script {
        match step {
            Step::Message(message) => protocol::write_message(stream, &message)
                .await
                .map_err(|error| io::Error::other(error.to_string()))?,
            Step::Frame(message_type, payload) => {
                let length =
                    u32::try_from(payload.len() + size_of::<u16>()).expect("a frame that fits");
                let mut frame = length.to_be_bytes().to_vec();
                frame.extend_from_slice(&message_type.to_be_bytes());
                frame.extend_from_slice(payload);
                stream.write_all(&frame).await?;
            }
        }
    }
    stream.flush().await
}
