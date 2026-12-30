#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Instant;

use board_session_host::Size;
use board_session_host::opening_mark::{self, OpeningWord, Removal};
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionLocation, ViewerInfo, ViewerKind,
};
use jiff::Timestamp;
use serde_json::Value;
use tokio::net::UnixStream;

use crate::pty::{
    PATIENCE, POLL, Running, Sandbox, Terminal, assert_refused, assert_same_settings, contains,
    launch_args, path_arg, report_dir, wait_for_line,
};

const LAUNCH_SIZE: Size = Size { cols: 80, rows: 24 };
const ATTACH_SIZE: Size = Size {
    cols: 100,
    rows: 30,
};
const MODES_ON: &[&[u8]] = &[
    b"\x1b[?1049h",
    b"\x1b[?2004h",
    b"\x1b[?1000h",
    b"\x1b[?1006h",
    b"\x1b[>1u",
];
const MODES_OFF: &[&[u8]] = &[
    b"\x1b[?1000l",
    b"\x1b[?1006l",
    b"\x1b[?2004l",
    b"\x1b[<1u",
    b"\x1b[?1049l",
];

/// Switches on five terminal modes, records every size the program is told about and every line
/// typed at it in the directory given as its first argument, and exits 5 when it reads `quit`.
/// The terminal stays cooked, so input arrives in lines.
const RECORDING_PROGRAM: &str = "#!/bin/sh\n\
    trap 'stty size >>\"$1/sizes\"' WINCH\n\
    ( while IFS= read -r line; do\n\
        printf '%s\\n' \"$line\" >>\"$1/input\"\n\
        [ \"$line\" = quit ] && touch \"$1/quit\"\n\
      done ) </dev/tty &\n\
    printf '\\033[?1049h\\033[?2004h\\033[?1000h\\033[?1006h\\033[>1u'\n\
    printf READY\n\
    while [ ! -e \"$1/quit\" ]; do sleep 0.05; done\n\
    exit 5\n";

fn wait_for_file(path: &Path) {
    let deadline = Instant::now() + PATIENCE;
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "{} never appeared",
            path.display()
        );
        thread::sleep(POLL);
    }
}

/// Connects to session `name` in `role`, past the handshake.
async fn connect(sandbox: &Sandbox, name: &str, role: Role) -> UnixStream {
    let mut stream = UnixStream::connect(sandbox.socket_path(name))
        .await
        .expect("the session answers");
    protocol::open(&mut stream, &Hello::new(role))
        .await
        .expect("the handshake");
    stream
}

async fn next_message(stream: &mut UnixStream) -> Message {
    tokio::time::timeout(PATIENCE, protocol::read_message(stream))
        .await
        .expect("a message in time")
        .expect("a readable message")
        .expect("the connection is open")
}

async fn session_info(stream: &mut UnixStream) -> SessionInfo {
    match next_message(stream).await {
        Message::SessionInfo(info) => info,
        other => panic!("the first message is not the session information: {other:?}"),
    }
}

/// Reads output until it contains `needle`.
async fn wait_for_output(stream: &mut UnixStream, needle: &[u8]) {
    let mut output = Vec::new();
    while !contains(&output, needle) {
        if let Message::Output(bytes) = next_message(stream).await {
            output.extend(bytes);
        }
    }
}

/// Where the snapshot's modes end and its screen begins.
const CLEAR_SCREEN: &[u8] = b"\x1b[2J";

fn position(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("the needle is in the haystack")
}

/// Waits until `terminal` has shown every sequence, and returns what it showed.
fn wait_for_all(terminal: &Terminal, sequences: &[&[u8]]) -> Vec<u8> {
    for sequence in sequences {
        terminal.wait_for(sequence);
    }
    terminal.output()
}

/// Starts the recording program on a launching terminal of `LAUNCH_SIZE` and returns once it is
/// running.
fn launch_recording_program(sandbox: &Sandbox, name: &str, reports: &Path) -> (Terminal, Running) {
    sandbox.stand_in("claude", RECORDING_PROGRAM);
    let terminal = Terminal::new(LAUNCH_SIZE);
    let launcher = sandbox.start(&terminal, launch_args(name, &[path_arg(reports)]));
    terminal.wait_for(b"READY");
    (terminal, launcher)
}

/// Ends the recording program through the desktop viewer and waits for both processes.
fn end_session(viewer: &Terminal, mut attach: Running, mut launcher: Running) {
    viewer.write(b"quit\r");
    assert_eq!(attach.wait().code(), Some(5));
    assert_eq!(launcher.wait().code(), Some(5));
}

#[test]
fn a_hang_up_leaves_the_session_running_and_draining() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         printf READY\n\
         while [ ! -e \"$1/go\" ]; do sleep 0.05; done\n\
         head -c 4194304 /dev/zero\n\
         touch \"$1/drained\"\n\
         while [ ! -e \"$1/stop\" ]; do sleep 0.05; done\n",
    );
    let mut terminal = Terminal::new(LAUNCH_SIZE);
    let mut launcher = sandbox.start(
        &terminal,
        launch_args("drained", &[path_arg(reports.path())]),
    );
    terminal.wait_for(b"READY");

    terminal.hang_up();
    fs::write(reports.path().join("go"), "").expect("the go file");
    wait_for_file(&reports.path().join("drained"));

    assert!(launcher.try_wait().is_none(), "the launcher runs on");
    assert!(sandbox.socket_path("drained").exists());
    fs::write(reports.path().join("stop"), "").expect("the stop file");
    assert_eq!(launcher.wait().code(), Some(0));
}

#[test]
fn attach_rejoins_with_the_modes_replayed_and_its_size_applied() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, launcher) = launch_recording_program(&sandbox, "rejoined", reports.path());
    launching.hang_up();
    let attaching = Terminal::new(ATTACH_SIZE);

    let attach = sandbox.attach(&attaching, "rejoined");

    let output = wait_for_all(&attaching, &[CLEAR_SCREEN]);
    let modes = &output[..position(&output, CLEAR_SCREEN)];
    for mode in MODES_ON {
        assert!(contains(modes, mode), "{}", output.escape_ascii());
    }
    wait_for_line(&reports.path().join("sizes"), "30 100");
    attaching.write(b"hello\r");
    wait_for_line(&reports.path().join("input"), "hello");
    end_session(&attaching, attach, launcher);
}

#[test]
fn attach_leaves_with_the_programs_exit_status_and_restores_its_terminal() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, mut launcher) =
        launch_recording_program(&sandbox, "leaving", reports.path());
    launching.hang_up();
    let attaching = Terminal::new(ATTACH_SIZE);
    let before = attaching.termios();
    let mut attach = sandbox.attach(&attaching, "leaving");
    wait_for_all(&attaching, MODES_ON);

    attaching.write(b"quit\r");
    let attach_status = attach.wait();
    let launcher_status = launcher.wait();

    assert_eq!(attach_status.code(), Some(5));
    assert_eq!(launcher_status.code(), Some(5));
    assert_same_settings(&before, &attaching.termios());
    let output = wait_for_all(&attaching, MODES_OFF);
    let resets = &output[output.len() - MODES_OFF.concat().len()..];
    for reset in MODES_OFF {
        assert!(contains(resets, reset), "{}", output.escape_ascii());
    }
}

#[test]
fn attach_at_the_same_size_does_not_change_the_programs_size() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, launcher) = launch_recording_program(&sandbox, "steady", reports.path());
    launching.hang_up();
    let attaching = Terminal::new(LAUNCH_SIZE);

    let attach = sandbox.attach(&attaching, "steady");

    wait_for_all(&attaching, MODES_ON);
    // The viewer's size reaches the session before its input does.
    attaching.write(b"hello\r");
    wait_for_line(&reports.path().join("input"), "hello");
    assert!(
        !reports.path().join("sizes").exists(),
        "the program was told a size"
    );
    end_session(&attaching, attach, launcher);
}

#[test]
fn a_second_desktop_viewer_joins_alongside_the_first() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, mut launcher) =
        launch_recording_program(&sandbox, "shared", reports.path());
    launching.hang_up();
    let first = Terminal::new(ATTACH_SIZE);
    let second = Terminal::new(ATTACH_SIZE);

    let mut first_attach = sandbox.attach(&first, "shared");
    let mut second_attach = sandbox.attach(&second, "shared");
    wait_for_all(&first, MODES_ON);
    wait_for_all(&second, MODES_ON);

    assert!(
        second_attach.try_wait().is_none(),
        "the second viewer stays"
    );
    // The program's terminal echoes what it is typed, so each line shows on both viewers.
    first.write(b"from the first\r");
    wait_for_line(&reports.path().join("input"), "from the first");
    second.write(b"from the second\r");
    wait_for_line(&reports.path().join("input"), "from the second");
    for viewer in [&first, &second] {
        viewer.wait_for(b"from the first");
        viewer.wait_for(b"from the second");
    }
    second.write(b"quit\r");
    assert_eq!(second_attach.wait().code(), Some(5));
    assert_eq!(first_attach.wait().code(), Some(5));
    assert_eq!(launcher.wait().code(), Some(5));
}

#[tokio::test(flavor = "current_thread")]
async fn every_connection_is_told_about_the_session_first_and_a_server_joins_as_a_browser_viewer() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let working_dir = report_dir();
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\necho $$ >\"$1/pid\"\nprintf READY\nexec sleep 30\n",
    );
    let terminal = Terminal::new(LAUNCH_SIZE);
    let mut command = sandbox.session_command(
        &terminal,
        launch_args("described", &[path_arg(reports.path())]),
    );
    command.current_dir(working_dir.path());
    let launcher = Running::spawn(command);
    terminal.wait_for(b"READY");

    let mut desktop = connect(&sandbox, "described", Role::DesktopViewer).await;
    let desktop_info = session_info(&mut desktop).await;
    let mut server = connect(&sandbox, "described", Role::Server).await;
    let server_info = session_info(&mut server).await;

    let launching = ViewerInfo {
        id: 0,
        kind: ViewerKind::Desktop,
        launching: true,
    };
    let attached = ViewerInfo {
        id: 1,
        kind: ViewerKind::Desktop,
        launching: false,
    };
    let launcher_pid = u32::try_from(launcher.pid().as_raw_nonzero().get()).expect("a pid");
    let program_pid = fs::read_to_string(reports.path().join("pid")).expect("the program's pid");
    let directory = fs::canonicalize(working_dir.path()).expect("the working directory");
    assert_eq!(desktop_info.name, "described");
    assert_eq!(desktop_info.location, SessionLocation::Host);
    assert_eq!(
        desktop_info.directory,
        directory.to_str().expect("a UTF-8 path")
    );
    assert_eq!(desktop_info.program_pid.to_string(), program_pid.trim());
    assert_eq!(
        desktop_info.session_host_pids[..2],
        [launcher_pid, std::process::id()]
    );
    assert_eq!(desktop_info.size, LAUNCH_SIZE);
    assert_eq!(desktop_info.viewers, std::slice::from_ref(&launching));
    assert_eq!(desktop_info.size_owner, Some(0));
    assert_eq!(
        server_info,
        SessionInfo {
            viewers: vec![launching, attached],
            ..desktop_info
        }
    );

    protocol::write_message(&mut server, &Message::Join)
        .await
        .expect("the join is sent");
    assert_eq!(next_message(&mut server).await, Message::Size(LAUNCH_SIZE));
    assert!(matches!(
        next_message(&mut server).await,
        Message::Snapshot(_)
    ));
    assert_eq!(
        next_message(&mut server).await,
        Message::Responder { responder: false }
    );
    // The program's terminal echoes what it is typed, which every viewer is shown.
    protocol::write_message(&mut desktop, &Message::Input(b"typed\r".to_vec()))
        .await
        .expect("the input is sent");
    wait_for_output(&mut server, b"typed").await;
    wait_for_output(&mut desktop, b"typed").await;
    terminal.wait_for(b"typed");
}

/// Reads from `stream` until the session host has closed it, and gives every message.
async fn read_to_end(stream: &mut UnixStream) -> Vec<Message> {
    let mut messages = Vec::new();
    loop {
        let read = tokio::time::timeout(PATIENCE, protocol::read_message(stream))
            .await
            .expect("the connection ends in time")
            .expect("a readable message");
        match read {
            Some(message) => messages.push(message),
            None => return messages,
        }
    }
}

/// Joins a server connection to the session as a browser viewer, past its catch-up and its word
/// that it is not the responder.
async fn join_as_browser(sandbox: &Sandbox, name: &str) -> UnixStream {
    let mut server = connect(sandbox, name, Role::Server).await;
    session_info(&mut server).await;
    protocol::write_message(&mut server, &Message::Join)
        .await
        .expect("the join is sent");
    assert!(matches!(next_message(&mut server).await, Message::Size(_)));
    assert!(matches!(
        next_message(&mut server).await,
        Message::Snapshot(_)
    ));
    assert_eq!(
        next_message(&mut server).await,
        Message::Responder { responder: false }
    );
    server
}

#[tokio::test(flavor = "current_thread")]
async fn a_listing_connection_is_told_about_the_session_and_closed() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (_terminal, mut launcher) = launch_recording_program(&sandbox, "listed", reports.path());

    let mut listing = connect(&sandbox, "listed", Role::Listing).await;
    let info = session_info(&mut listing).await;

    assert_eq!(info.name, "listed");
    assert_eq!(
        info.viewers,
        [ViewerInfo {
            id: 0,
            kind: ViewerKind::Desktop,
            launching: true,
        }]
    );
    assert_eq!(read_to_end(&mut listing).await, []);
    let mut viewer = connect(&sandbox, "listed", Role::DesktopViewer).await;
    session_info(&mut viewer).await;
    protocol::write_message(&mut viewer, &Message::Input(b"quit\r".to_vec()))
        .await
        .expect("the input is sent");
    assert_eq!(launcher.wait().code(), Some(5));
}

#[tokio::test(flavor = "current_thread")]
async fn detaching_lets_go_of_every_desktop_viewer_and_the_session_carries_on() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    sandbox.stand_in("claude", RECORDING_PROGRAM);
    let terminal = Terminal::new(LAUNCH_SIZE);
    let cooked = terminal.termios();
    let mut launcher = sandbox.start(
        &terminal,
        launch_args("let-go", &[path_arg(reports.path())]),
    );
    terminal.wait_for(b"READY");
    let raw = terminal.termios();
    let mut desktop = connect(&sandbox, "let-go", Role::DesktopViewer).await;
    session_info(&mut desktop).await;
    let mut browser = join_as_browser(&sandbox, "let-go").await;

    let mut control = connect(&sandbox, "let-go", Role::Detach).await;
    let info = session_info(&mut control).await;
    protocol::write_message(&mut control, &Message::Detach)
        .await
        .expect("the request is sent");

    let desktop_viewers = [
        ViewerInfo {
            id: 0,
            kind: ViewerKind::Desktop,
            launching: true,
        },
        ViewerInfo {
            id: 1,
            kind: ViewerKind::Desktop,
            launching: false,
        },
        ViewerInfo {
            id: 2,
            kind: ViewerKind::Browser,
            launching: false,
        },
    ];
    assert_eq!(info.viewers, desktop_viewers);
    let detached = Message::Detached { desktop_viewers: 2 };
    assert_eq!(next_message(&mut control).await, detached);
    assert_eq!(read_to_end(&mut desktop).await.last(), Some(&detached));
    terminal
        .wait_for(b"agent-board: this terminal has let go of session let-go, which carries on.");
    terminal.wait_for(b"Rejoin it with: agent-board attach let-go. You can close this terminal.");
    assert_same_settings(&raw, &terminal.termios());

    // What the launching terminal is typed no longer reaches the program, and what the program
    // shows no longer reaches the launching terminal.
    let shown = terminal.output().len();
    terminal.write(b"typed in the terminal that let go\r");
    protocol::write_message(
        &mut browser,
        &Message::Message {
            text: "from the browser".to_owned(),
        },
    )
    .await
    .expect("the message is sent");
    wait_for_line(
        &reports.path().join("input"),
        "\x1b[200~from the browser\x1b[201~",
    );
    wait_for_output(&mut browser, b"from the browser").await;
    assert_eq!(terminal.output().len(), shown);

    let mut rejoined = connect(&sandbox, "let-go", Role::DesktopViewer).await;
    let rejoined_info = session_info(&mut rejoined).await;
    assert_eq!(rejoined_info.viewers.len(), 1);
    assert_eq!(rejoined_info.viewers[0].kind, ViewerKind::Browser);
    protocol::write_message(&mut rejoined, &Message::Input(b"quit\r".to_vec()))
        .await
        .expect("the input is sent");
    assert_eq!(launcher.wait().code(), Some(5));
    let input = fs::read_to_string(reports.path().join("input")).expect("the program's input");
    assert!(
        !input.contains("typed in the terminal that let go"),
        "{input:?}"
    );
    assert_same_settings(&cooked, &terminal.termios());
}

#[tokio::test(flavor = "current_thread")]
async fn a_browser_viewers_message_reaches_the_program_as_one_paste_and_enter() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (_terminal, mut launcher) = launch_recording_program(&sandbox, "boxed", reports.path());
    let mut desktop = connect(&sandbox, "boxed", Role::DesktopViewer).await;
    session_info(&mut desktop).await;
    let mut browser = join_as_browser(&sandbox, "boxed").await;

    for text in ["ignored: a desktop viewer's", "hel\x1b[201~lo"] {
        let message = Message::Message {
            text: text.to_owned(),
        };
        let sender = if text.starts_with("ignored") {
            &mut desktop
        } else {
            &mut browser
        };
        protocol::write_message(sender, &message)
            .await
            .expect("the message is sent");
    }
    wait_for_line(&reports.path().join("input"), "\x1b[200~hello\x1b[201~");

    protocol::write_message(&mut desktop, &Message::Input(b"quit\r".to_vec()))
        .await
        .expect("the input is sent");
    assert_eq!(launcher.wait().code(), Some(5));
    let input = fs::read_to_string(reports.path().join("input")).expect("the program's input");
    assert_eq!(input, "\x1b[200~hello\x1b[201~\nquit\n");
}

#[test]
fn attach_refuses_an_unknown_session_and_inside_a_cage() {
    let sandbox = Sandbox::new();
    let terminal = Terminal::new(ATTACH_SIZE);

    let unknown = sandbox.start(&terminal, ["attach", "nowhere"]).wait();
    let caged = sandbox
        .command(["attach", "nowhere"])
        .env("AGENT_CAGE", "1")
        .output()
        .expect("attach runs");

    assert_eq!(unknown.code(), Some(1));
    terminal.wait_for(b"agent-board: attach: there is no session named nowhere\r\n");
    assert_refused(
        &caged,
        "attach: this runs on the host, not inside a cage: a cage cannot reach the sessions' \
         control sockets; run it in a terminal on the host",
    );
}

#[tokio::test(flavor = "current_thread")]
async fn attach_for_an_opening_takes_its_mark_and_without_one_attaches_to_nothing() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (mut launching, launcher) = launch_recording_program(&sandbox, "marked", reports.path());
    launching.hang_up();
    let sockets = sandbox.socket_directory();
    let word = OpeningWord::from(0x0bad_c0de);
    let given = word.to_string();
    let for_the_opening = ["attach", "--opening", &given, "marked"];

    let without_a_mark = sandbox
        .command(for_the_opening)
        .output()
        .expect("attach runs");

    assert_eq!(without_a_mark.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&without_a_mark.stdout),
        "the board gave up opening this window, so no session is attached in it\n"
    );
    assert_eq!(String::from_utf8_lossy(&without_a_mark.stderr), "");

    opening_mark::leave(&sockets, &word).expect("a mark");
    let attaching = Terminal::new(ATTACH_SIZE);
    let attach = sandbox.start(&attaching, for_the_opening);
    wait_for_all(&attaching, MODES_ON);
    assert_eq!(
        opening_mark::remove(&sockets, &word).expect("a readable directory"),
        Removal::NotThere
    );
    let mut listing = connect(&sandbox, "marked", Role::Listing).await;
    let ids: Vec<_> = session_info(&mut listing)
        .await
        .viewers
        .iter()
        .map(|viewer| viewer.id)
        .collect();
    assert_eq!(ids, [1], "only the second attach was a viewer");
    end_session(&attaching, attach, launcher);
}

#[test]
fn attach_refuses_a_word_that_is_not_one_of_an_opening() {
    let sandbox = Sandbox::new();

    for word in ["0badc0de", "../../0000000000000000000badc0de"] {
        let refused = sandbox
            .command(["attach", "--opening", word, "nowhere"])
            .output()
            .expect("attach runs");

        assert_refused(
            &refused,
            "attach: the word of an opening is 32 lowercase hex digits",
        );
    }
}

#[test]
fn a_recording_holds_the_exact_output_with_sizes_and_times() {
    const FIRST: &[u8] = b"first \x1b[1mbold\x1b[0m\n";
    const SECOND: &[u8] = b"second \x1b[7mpart\x1b[0m\n";
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let recording = reports.path().join("rec");
    sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         stty raw -echo\n\
         trap 'touch \"$1/resized\"' WINCH\n\
         printf 'first \\033[1mbold\\033[0m\\n'\n\
         while [ ! -e \"$1/go\" ]; do sleep 0.05; done\n\
         printf 'second \\033[7mpart\\033[0m\\n'\n\
         exit 3\n",
    );
    let terminal = Terminal::new(LAUNCH_SIZE);
    let mut launcher = sandbox.start(
        &terminal,
        [
            "launch",
            "--name",
            "recorded",
            "--record",
            path_arg(&recording),
            "--host",
            "--",
            path_arg(reports.path()),
        ],
    );
    terminal.wait_for(FIRST);

    terminal.set_size(Size { cols: 79, rows: 24 });
    wait_for_file(&reports.path().join("resized"));
    fs::write(reports.path().join("go"), "").expect("the go file");
    let status = launcher.wait();

    assert_eq!(status.code(), Some(3));
    let output = fs::read(recording.join("output.bin")).expect("the recorded output");
    assert_eq!(output, [FIRST, SECOND].concat());
    let events = fs::read_to_string(recording.join("events.jsonl")).expect("the events");
    let events: Vec<Value> = events
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect();
    let first_length = FIRST.len() as u64;
    let total_length = (FIRST.len() + SECOND.len()) as u64;
    let [start, .., end] = events.as_slice() else {
        panic!("a recording holds a start and an end: {events:?}");
    };
    assert_eq!(start["event"], "start");
    assert_eq!(
        (start["cols"].as_u64(), start["rows"].as_u64()),
        (Some(80), Some(24))
    );
    assert_eq!(start["offset"], 0);
    assert_eq!(end["event"], "end");
    assert_eq!(end["exit_code"], 3);
    assert_eq!(end["offset"], total_length);
    let size = events
        .iter()
        .find(|event| event["event"] == "size")
        .expect("a size event");
    assert_eq!(
        (size["cols"].as_u64(), size["rows"].as_u64()),
        (Some(79), Some(24))
    );
    assert_eq!(size["offset"], first_length);
    let times: Vec<Timestamp> = events
        .iter()
        .map(|event| {
            event["time"]
                .as_str()
                .expect("a time")
                .parse()
                .expect("a timestamp")
        })
        .collect();
    assert!(times.is_sorted(), "{times:?}");
}
