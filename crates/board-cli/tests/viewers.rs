//! Several viewers of one session at once: desktop viewers that run `attach`, browser viewers that
//! are server connections, who owns the session size, who is sent the program's terminal queries,
//! the notice for a terminal too small for the session, slow viewers, `detach` and the message box.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use board_session_host::Size;
use board_session_host::host::OwnerReason;
use board_session_host::protocol::{Message, Role, SessionInfo, ViewerKind};
use board_session_host::recording::{RecordedKind, Recording};
use rustix::process::Signal;

use pty::{
    ANSWER_PREFIX, LINE_PROGRAM, LINE_PROGRAM_EXIT, PATIENCE, POLL, Peer, RAW_RECORDER, RawClient,
    Running, SCREEN_DRAWN, Sandbox, Terminal, assert_same_settings, chatty_stand_in, contains,
    frame_type, launch_args, path_arg, query_stand_in, report_dir, screen_stand_in, size_stand_in,
    wait_for_line, wait_until,
};

const SIZE: Size = Size { cols: 80, rows: 24 };
const LARGER: Size = Size {
    cols: 100,
    rows: 30,
};
const MIDDLE: Size = Size { cols: 90, rows: 26 };
/// The size a browser viewer takes in the tests of giving it up.
const BROWSER_SIZE: Size = Size { cols: 60, rows: 20 };
/// The session host's `GONE_OWNER_WAIT`, which no setting shortens.
const GONE_OWNER_WAIT: Duration = Duration::from_secs(5);
/// How long a test waits after a change to see that nothing more follows: well past the stand-in
/// program's polling for size signals.
const SETTLE: Duration = Duration::from_millis(500);
const BRACKETED_PASTE_ON: &[u8] = b"\x1b[?2004h";
const DEVICE_ATTRIBUTES_QUERY: &[u8] = b"\x1b[c";

/// Starts `script` as the program of session `name` on a launching terminal of `size`, with
/// `argument` as its argument, and returns once it has printed `READY`.
fn launch(
    sandbox: &Sandbox,
    name: &str,
    size: Size,
    script: &str,
    argument: &Path,
) -> (Terminal, Running) {
    sandbox.stand_in("claude", script);
    let terminal = Terminal::new(size);
    let launcher = sandbox.start(&terminal, launch_args(name, &[path_arg(argument)]));
    terminal.wait_for(b"READY");
    (terminal, launcher)
}

/// A server connection that has joined session `name` as a browser viewer, past its catch-up.
fn join_browser(sandbox: &Sandbox, name: &str) -> Peer {
    let mut browser = Peer::connect(sandbox, name, Role::Server);
    browser.info();
    browser.join();
    next_responder(&mut browser);
    browser
}

/// Whether the next `Responder` message makes `peer` the responder.
fn next_responder(peer: &mut Peer) -> bool {
    match peer.wait_for(
        |message| matches!(message, Message::Responder { .. }),
        PATIENCE,
    ) {
        Message::Responder { responder } => responder,
        other => panic!("not a responder message: {other:?}"),
    }
}

/// Waits for `peer` to be told that the session size is now `size`.
fn wait_for_size(peer: &mut Peer, size: Size) {
    peer.wait_for(|message| *message == Message::Size(size), PATIENCE);
}

fn wait_for_exit(peer: &mut Peer, exit_code: u8) {
    peer.wait_for(|message| *message == Message::Exit { exit_code }, PATIENCE);
}

fn session_info(sandbox: &Sandbox, name: &str) -> SessionInfo {
    Peer::connect(sandbox, name, Role::Listing).info()
}

/// The session information once `accept` holds for it; `what` names the wait in the failure.
fn wait_for_info(
    sandbox: &Sandbox,
    name: &str,
    what: &str,
    mut accept: impl FnMut(&SessionInfo) -> bool,
) -> SessionInfo {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let info = session_info(sandbox, name);
        if accept(&info) {
            return info;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}; the session is {info:?}"
        );
        thread::sleep(POLL);
    }
}

/// Waits until the session size is `size` and owned by viewer `owner`.
fn wait_for_owner(sandbox: &Sandbox, name: &str, owner: Option<u64>, size: Size) -> SessionInfo {
    wait_for_info(
        sandbox,
        name,
        &format!("viewer {owner:?} to own the size at {size:?}"),
        |info| info.size_owner == owner && info.size == size,
    )
}

/// The ids of the viewers of `kind` that are not the launching terminal, in the order they joined.
fn viewer_ids(info: &SessionInfo, kind: ViewerKind) -> Vec<u64> {
    info.viewers
        .iter()
        .filter(|viewer| viewer.kind == kind && !viewer.launching)
        .map(|viewer| viewer.id)
        .collect()
}

/// The one desktop viewer that ran `attach`.
fn attached_id(info: &SessionInfo) -> u64 {
    match viewer_ids(info, ViewerKind::Desktop)[..] {
        [id] => id,
        ref ids => panic!("not one attached desktop viewer: {ids:?}"),
    }
}

/// Waits until the size the program last reported, from the size stand-in's `report`, is `size`.
fn wait_for_program_size(report: &Path, size: Size) {
    let expected = format!("{} {}", size.rows, size.cols);
    let deadline = Instant::now() + PATIENCE;
    loop {
        let sizes = fs::read_to_string(report).unwrap_or_default();
        if sizes.lines().last() == Some(&expected) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the program was not told the size {expected}; it was told {sizes:?}"
        );
        thread::sleep(POLL);
    }
}

/// How many sizes the program has been told, from the size stand-in's `report`.
fn program_told(report: &Path) -> usize {
    fs::read_to_string(report)
        .unwrap_or_default()
        .lines()
        .count()
}

/// Waits until the program has been told `size` and then, a little longer, for a second report to
/// show up; the program must have been told exactly one size since `told` sizes were reported.
fn assert_told_once_more(report: &Path, told: usize, size: Size) {
    wait_for_program_size(report, size);
    thread::sleep(SETTLE);
    let sizes = fs::read_to_string(report).unwrap_or_default();
    assert_eq!(sizes.lines().count(), told + 1, "{sizes:?}");
}

/// A browser viewer that has joined session `name` and taken the size `BROWSER_SIZE`, which the
/// program of the size stand-in with `report` has been told; and its id.
fn browser_takes_size(sandbox: &Sandbox, name: &str, report: &Path) -> (Peer, u64) {
    let mut browser = join_browser(sandbox, name);
    let id = *viewer_ids(&session_info(sandbox, name), ViewerKind::Browser)
        .last()
        .expect("the browser viewer that joined");
    browser.send(Message::TakeSize(BROWSER_SIZE));
    assert!(next_responder(&mut browser));
    wait_for_owner(sandbox, name, Some(id), BROWSER_SIZE);
    wait_for_program_size(report, BROWSER_SIZE);
    (browser, id)
}

/// Checks a browser owner's connection that ended at `gone_at`, after `told` sizes had been
/// reported to the program: for the first seconds the size stays and nobody owns it, and only
/// after the wait does the launching terminal take it, at its size, with the program told once.
fn assert_launching_terminal_takes_the_size_after_the_wait(
    sandbox: &Sandbox,
    name: &str,
    report: &Path,
    gone_at: Instant,
    told: usize,
) {
    wait_for_owner(sandbox, name, None, BROWSER_SIZE);
    assert_eq!(program_told(report), told);
    thread::sleep((gone_at + Duration::from_secs(2)).saturating_duration_since(Instant::now()));
    let waiting = session_info(sandbox, name);
    assert_eq!((waiting.size_owner, waiting.size), (None, BROWSER_SIZE));

    wait_for_owner(sandbox, name, Some(0), SIZE);

    assert!(gone_at.elapsed() >= GONE_OWNER_WAIT);
    assert_told_once_more(report, told, SIZE);
}

fn input_lines(reports: &Path) -> Vec<String> {
    fs::read_to_string(reports.join("input"))
        .expect("the program's input")
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The notice a desktop viewer of size `viewer` is shown in session `name` of size `session`.
fn notice(name: &str, viewer: Size, session: Size) -> Vec<u8> {
    format!(
        "\x1b[0m\x1b[H\x1b[2Jsession-board: this terminal is {}x{}, smaller than session {name} at \
         {}x{}.\r\nType here to give the session this terminal's size, or make the window larger.",
        viewer.cols, viewer.rows, session.cols, session.rows
    )
    .into_bytes()
}

/// Waits until `terminal` is caught up after it was last shown `notice`: what it shows since then
/// brings back the modes the program set, of which the line program's bracketed paste is one.
fn wait_for_catch_up(terminal: &Terminal, notice: &[u8]) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let shown = terminal.output();
        let since_notice = after_last(&shown, notice);
        if contains(since_notice, BRACKETED_PASTE_ON) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the terminal was not caught up after the notice; it showed \"{}\" since",
            since_notice.escape_ascii()
        );
        thread::sleep(POLL);
    }
}

/// What `haystack` holds after the last `marker`.
fn after_last<'a>(haystack: &'a [u8], marker: &[u8]) -> &'a [u8] {
    let start = haystack
        .windows(marker.len())
        .rposition(|window| window == marker)
        .expect("the marker is there");
    &haystack[start + marker.len()..]
}

fn occurrences(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|window| window == &needle)
        .count()
}

#[test]
fn two_servers_and_several_viewers_share_one_session() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch(&sandbox, "shared", SIZE, LINE_PROGRAM, reports.path());
    let first = Terminal::new(SIZE);
    let second = Terminal::new(SIZE);
    let mut first_attach = sandbox.attach(&first, "shared");
    let mut second_attach = sandbox.attach(&second, "shared");
    let mut browsers = [
        join_browser(&sandbox, "shared"),
        join_browser(&sandbox, "shared"),
    ];
    let mut server = Peer::connect(&sandbox, "shared", Role::Server);
    server.info();

    let info = session_info(&sandbox, "shared");
    let viewers: Vec<(ViewerKind, bool)> = info
        .viewers
        .iter()
        .map(|viewer| (viewer.kind, viewer.launching))
        .collect();
    assert_eq!(
        viewers,
        [
            (ViewerKind::Desktop, true),
            (ViewerKind::Desktop, false),
            (ViewerKind::Desktop, false),
            (ViewerKind::Browser, false),
            (ViewerKind::Browser, false),
        ]
    );
    assert_eq!(info.viewers[0].id, 0);
    assert!(info.viewers.is_sorted_by(|left, right| left.id < right.id));

    let input = reports.path().join("input");
    launching.write(b"from-launching\r");
    wait_for_line(&input, "from-launching");
    first.write(b"from-first\r");
    wait_for_line(&input, "from-first");
    second.write(b"from-second\r");
    wait_for_line(&input, "from-second");
    browsers[0].send_input(b"from-browser-one\r");
    wait_for_line(&input, "from-browser-one");
    browsers[1].send_input(b"from-browser-two\r");
    wait_for_line(&input, "from-browser-two");
    for word in [
        "from-launching",
        "from-first",
        "from-second",
        "from-browser-one",
        "from-browser-two",
    ] {
        let heard = format!("heard:{word}");
        for terminal in [&launching, &first, &second] {
            terminal.wait_for(heard.as_bytes());
        }
        for browser in &mut browsers {
            browser.wait_for_output(heard.as_bytes());
        }
    }

    first.write(b"quit\r");
    assert_eq!(launcher.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    assert_eq!(first_attach.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    assert_eq!(second_attach.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    for browser in &mut browsers {
        wait_for_exit(browser, LINE_PROGRAM_EXIT);
    }
    assert_eq!(
        server.wait_for_close(),
        [Message::Exit {
            exit_code: LINE_PROGRAM_EXIT
        }]
    );
}

#[test]
fn a_desktop_viewer_takes_the_size_by_typing_or_gaining_the_focus_and_not_by_joining_losing_it_or_mouse_reports()
 {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (launching, _launcher) = launch(&sandbox, "typed", SIZE, &size_stand_in(&sizes), &sizes);
    let at_start = session_info(&sandbox, "typed");
    assert_eq!((at_start.size_owner, at_start.size), (Some(0), SIZE));
    let mut observer = join_browser(&sandbox, "typed");
    let viewer = Terminal::new(LARGER);
    let _attach = sandbox.attach(&viewer, "typed");

    // The program's terminal echoes each report, which shows that the session host has had it,
    // and the size the viewer reported on joining before it.
    for (report, echoed) in [
        (b"\x1b[<35;17;9M".as_slice(), b"[<35;17;9M".as_slice()),
        (b"\x1b[<65;23;11M", b"[<65;23;11M"),
        (b"\x1b[O", b"[O"),
    ] {
        viewer.write(report);
        launching.wait_for(echoed);
    }
    let untaken = session_info(&sandbox, "typed");
    assert_eq!((untaken.size_owner, untaken.size), (Some(0), SIZE));

    viewer.write(b"\x1b[I");

    let id = attached_id(&untaken);
    wait_for_owner(&sandbox, "typed", Some(id), LARGER);
    wait_for_size(&mut observer, LARGER);
    wait_for_program_size(&sizes, LARGER);

    launching.write(b"y");
    wait_for_owner(&sandbox, "typed", Some(0), SIZE);
    wait_for_program_size(&sizes, SIZE);

    viewer.write(b"x");

    wait_for_owner(&sandbox, "typed", Some(id), LARGER);
    wait_for_program_size(&sizes, LARGER);
}

#[test]
fn a_browser_viewer_takes_the_size_it_asks_for_and_the_launching_terminal_takes_it_back_by_typing()
{
    const ASKED: Size = Size { cols: 60, rows: 20 };
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (launching, _launcher) = launch(&sandbox, "asked", SIZE, &size_stand_in(&sizes), &sizes);
    let mut browser = join_browser(&sandbox, "asked");
    let id = viewer_ids(&session_info(&sandbox, "asked"), ViewerKind::Browser)[0];

    browser.send(Message::TakeSize(ASKED));

    assert!(next_responder(&mut browser));
    wait_for_size(&mut browser, ASKED);
    wait_for_owner(&sandbox, "asked", Some(id), ASKED);
    wait_for_program_size(&sizes, ASKED);

    launching.write(b"x");

    assert!(!next_responder(&mut browser));
    wait_for_size(&mut browser, SIZE);
    wait_for_owner(&sandbox, "asked", Some(0), SIZE);
    wait_for_program_size(&sizes, SIZE);
}

#[test]
fn a_focus_report_at_the_desk_takes_the_size_back_from_a_browser_viewer() {
    const ASKED: Size = Size { cols: 60, rows: 20 };
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (launching, _launcher) = launch(&sandbox, "focused", SIZE, &size_stand_in(&sizes), &sizes);
    let mut browser = join_browser(&sandbox, "focused");
    let id = viewer_ids(&session_info(&sandbox, "focused"), ViewerKind::Browser)[0];
    browser.send(Message::TakeSize(ASKED));
    assert!(next_responder(&mut browser));
    wait_for_owner(&sandbox, "focused", Some(id), ASKED);
    wait_for_program_size(&sizes, ASKED);
    let told = fs::read_to_string(&sizes)
        .unwrap_or_default()
        .lines()
        .count();

    launching.write(b"\x1b[I");

    assert!(!next_responder(&mut browser));
    wait_for_owner(&sandbox, "focused", Some(0), SIZE);
    wait_for_program_size(&sizes, SIZE);
    let sizes_told = fs::read_to_string(&sizes).unwrap_or_default();
    assert_eq!(sizes_told.lines().count(), told + 1, "{sizes_told:?}");
}

#[test]
fn a_browser_owner_giving_the_size_up_hands_it_to_the_launching_terminal_at_its_size() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) =
        launch(&sandbox, "released", SIZE, &size_stand_in(&sizes), &sizes);
    let (mut browser, _) = browser_takes_size(&sandbox, "released", &sizes);
    let told = program_told(&sizes);

    browser.send(Message::ReleaseSize);

    assert!(!next_responder(&mut browser));
    wait_for_size(&mut browser, SIZE);
    wait_for_owner(&sandbox, "released", Some(0), SIZE);
    assert_told_once_more(&sizes, told, SIZE);
}

#[test]
fn a_browser_owner_whose_connection_closes_hands_the_size_over_after_the_wait() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) = launch(&sandbox, "closed", SIZE, &size_stand_in(&sizes), &sizes);
    let (browser, _) = browser_takes_size(&sandbox, "closed", &sizes);
    let told = program_told(&sizes);

    let gone_at = Instant::now();
    browser.close();

    assert_launching_terminal_takes_the_size_after_the_wait(
        &sandbox, "closed", &sizes, gone_at, told,
    );
}

#[test]
fn a_browser_owner_whose_connection_is_dropped_hands_the_size_over_after_the_wait() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) = launch(&sandbox, "dropped", SIZE, &size_stand_in(&sizes), &sizes);
    // This client reads only the first frames, so that what the session host sends after them is
    // left unread when it drops the connection, which makes the connection reset.
    let mut client = RawClient::connect(&sandbox, "dropped");
    client.write_hello(&[1], "server");
    client.read_frame_of_type(frame_type::SESSION_INFO);
    client.write_frame(frame_type::JOIN, b"{}");
    client.write_frame(
        frame_type::TAKE_SIZE,
        format!(
            r#"{{"cols":{},"rows":{}}}"#,
            BROWSER_SIZE.cols, BROWSER_SIZE.rows
        )
        .as_bytes(),
    );
    wait_for_info(&sandbox, "dropped", "the dropped client to own", |info| {
        info.size == BROWSER_SIZE && info.size_owner.is_some_and(|owner| owner != 0)
    });
    wait_for_program_size(&sizes, BROWSER_SIZE);
    let told = program_told(&sizes);

    let gone_at = Instant::now();
    drop(client);

    assert_launching_terminal_takes_the_size_after_the_wait(
        &sandbox, "dropped", &sizes, gone_at, told,
    );
}

#[test]
fn a_recorded_session_records_every_change_of_the_size_owner_with_its_reason() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let recording = reports.path().join("rec");
    sandbox.stand_in("claude", &size_stand_in(&sizes));
    let launching = Terminal::new(SIZE);
    let _launcher = sandbox.start(
        &launching,
        [
            "launch",
            "--name",
            "traced",
            "--record",
            path_arg(&recording),
            "--host",
            "--",
        ],
    );
    launching.wait_for(b"READY");

    let (mut browser, id) = browser_takes_size(&sandbox, "traced", &sizes);
    launching.write(b"x");
    wait_for_owner(&sandbox, "traced", Some(0), SIZE);
    browser.send(Message::TakeSize(BROWSER_SIZE));
    wait_for_owner(&sandbox, "traced", Some(id), BROWSER_SIZE);
    browser.close();
    wait_for_owner(&sandbox, "traced", None, BROWSER_SIZE);
    wait_for_owner(&sandbox, "traced", Some(0), SIZE);

    let owners: Vec<(Option<(u64, ViewerKind)>, OwnerReason)> = Recording::open(&recording)
        .expect("a readable recording")
        .into_events()
        .into_iter()
        .filter_map(|event| match event.kind {
            RecordedKind::Owner { viewer, reason } => Some((viewer, reason)),
            _ => None,
        })
        .collect();
    let browser_owner = Some((id, ViewerKind::Browser));
    let launching_owner = Some((0, ViewerKind::Desktop));
    assert_eq!(
        owners,
        [
            (browser_owner, OwnerReason::PageAsked),
            (launching_owner, OwnerReason::Typed),
            (browser_owner, OwnerReason::PageAsked),
            (None, OwnerReason::OwnerLeft),
            (launching_owner, OwnerReason::HandedOver),
        ]
    );
}

#[test]
fn a_browser_viewer_joining_again_within_the_wait_keeps_the_size_and_the_program_is_told_nothing() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) =
        launch(&sandbox, "rejoined", SIZE, &size_stand_in(&sizes), &sizes);
    let (browser, _) = browser_takes_size(&sandbox, "rejoined", &sizes);
    let told = program_told(&sizes);
    let gone_at = Instant::now();
    browser.close();
    wait_for_owner(&sandbox, "rejoined", None, BROWSER_SIZE);

    let (_again, id) = browser_takes_size(&sandbox, "rejoined", &sizes);

    thread::sleep(
        (gone_at + GONE_OWNER_WAIT + Duration::from_secs(2))
            .saturating_duration_since(Instant::now()),
    );
    let after = session_info(&sandbox, "rejoined");
    assert_eq!((after.size_owner, after.size), (Some(id), BROWSER_SIZE));
    assert_eq!(program_told(&sizes), told);
}

#[test]
fn the_desktop_viewer_that_owned_the_size_last_gets_it_back_before_the_launching_terminal() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) = launch(&sandbox, "last", SIZE, &size_stand_in(&sizes), &sizes);
    let viewer = Terminal::new(LARGER);
    let _attach = sandbox.attach(&viewer, "last");
    let attached = wait_for_info(&sandbox, "last", "the attached viewer", |info| {
        viewer_ids(info, ViewerKind::Desktop).len() == 1
    });
    let id = attached_id(&attached);
    viewer.write(b"x");
    wait_for_owner(&sandbox, "last", Some(id), LARGER);
    let (mut browser, _) = browser_takes_size(&sandbox, "last", &sizes);
    let told = program_told(&sizes);

    browser.send(Message::ReleaseSize);

    assert!(!next_responder(&mut browser));
    wait_for_owner(&sandbox, "last", Some(id), LARGER);
    assert_told_once_more(&sizes, told, LARGER);
}

#[test]
fn the_launching_terminal_gets_the_size_back_before_another_desktop_viewer() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) = launch(&sandbox, "before", SIZE, &size_stand_in(&sizes), &sizes);
    let first = Terminal::new(LARGER);
    let mut first_attach = sandbox.attach(&first, "before");
    let attached = wait_for_info(&sandbox, "before", "the first attached viewer", |info| {
        viewer_ids(info, ViewerKind::Desktop).len() == 1
    });
    let first_id = attached_id(&attached);
    let second = Terminal::new(MIDDLE);
    let _second_attach = sandbox.attach(&second, "before");
    wait_for_info(&sandbox, "before", "the second attached viewer", |info| {
        viewer_ids(info, ViewerKind::Desktop).len() == 2
    });
    first.write(b"x");
    wait_for_owner(&sandbox, "before", Some(first_id), LARGER);
    let (mut browser, _) = browser_takes_size(&sandbox, "before", &sizes);
    first_attach.signal(Signal::TERM);
    first_attach.wait();
    wait_for_info(
        &sandbox,
        "before",
        "the first attached viewer to go",
        |info| viewer_ids(info, ViewerKind::Desktop).len() == 1,
    );
    let told = program_told(&sizes);

    browser.send(Message::ReleaseSize);

    assert!(!next_responder(&mut browser));
    wait_for_owner(&sandbox, "before", Some(0), SIZE);
    assert_told_once_more(&sizes, told, SIZE);
}

#[test]
fn another_desktop_viewer_gets_the_size_back_when_the_launching_terminal_is_gone() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (mut launching, _launcher) = launch(&sandbox, "gone", SIZE, &size_stand_in(&sizes), &sizes);
    let viewer = Terminal::new(LARGER);
    let _attach = sandbox.attach(&viewer, "gone");
    let attached = wait_for_info(&sandbox, "gone", "the attached viewer", |info| {
        viewer_ids(info, ViewerKind::Desktop).len() == 1
    });
    let id = attached_id(&attached);
    launching.hang_up();
    wait_for_info(&sandbox, "gone", "the launching terminal to go", |info| {
        info.viewers.iter().all(|viewer| !viewer.launching)
    });
    let (mut browser, _) = browser_takes_size(&sandbox, "gone", &sizes);
    let told = program_told(&sizes);

    browser.send(Message::ReleaseSize);

    assert!(!next_responder(&mut browser));
    wait_for_owner(&sandbox, "gone", Some(id), LARGER);
    assert_told_once_more(&sizes, told, LARGER);
}

#[test]
fn with_no_desktop_viewer_a_browser_owner_giving_up_leaves_the_size_and_nobody_owning_it() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (mut launching, _launcher) =
        launch(&sandbox, "alone", SIZE, &size_stand_in(&sizes), &sizes);
    launching.hang_up();
    wait_for_info(&sandbox, "alone", "the launching terminal to go", |info| {
        info.viewers.iter().all(|viewer| !viewer.launching)
    });
    let (mut browser, _) = browser_takes_size(&sandbox, "alone", &sizes);
    let told = program_told(&sizes);

    browser.send(Message::ReleaseSize);

    assert!(!next_responder(&mut browser));
    wait_for_owner(&sandbox, "alone", None, BROWSER_SIZE);
    thread::sleep(SETTLE);
    let left = session_info(&sandbox, "alone");
    assert_eq!((left.size_owner, left.size), (None, BROWSER_SIZE));
    assert_eq!(program_told(&sizes), told);
}

#[test]
fn a_browser_viewer_that_does_not_own_the_size_giving_it_up_changes_nothing() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) = launch(&sandbox, "kept", SIZE, &size_stand_in(&sizes), &sizes);
    let (_owner, id) = browser_takes_size(&sandbox, "kept", &sizes);
    let mut other = join_browser(&sandbox, "kept");
    let told = program_told(&sizes);

    other.send(Message::ReleaseSize);

    thread::sleep(SETTLE);
    let kept = session_info(&sandbox, "kept");
    assert_eq!((kept.size_owner, kept.size), (Some(id), BROWSER_SIZE));
    assert_eq!(program_told(&sizes), told);
}

#[test]
fn typing_at_an_attached_viewer_takes_the_size_from_a_browser_viewer() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) = launch(&sandbox, "typing", SIZE, &size_stand_in(&sizes), &sizes);
    let viewer = Terminal::new(LARGER);
    let _attach = sandbox.attach(&viewer, "typing");
    let attached = wait_for_info(&sandbox, "typing", "the attached viewer", |info| {
        viewer_ids(info, ViewerKind::Desktop).len() == 1
    });
    let id = attached_id(&attached);
    let (mut browser, _) = browser_takes_size(&sandbox, "typing", &sizes);

    viewer.write(b"x");

    assert!(!next_responder(&mut browser));
    wait_for_size(&mut browser, LARGER);
    wait_for_owner(&sandbox, "typing", Some(id), LARGER);
    wait_for_program_size(&sizes, LARGER);
}

#[test]
fn without_a_desktop_viewer_a_browser_viewers_input_or_message_makes_it_the_owner_at_the_same_size()
{
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (mut launching, _launcher) =
        launch(&sandbox, "browsed", SIZE, &size_stand_in(&sizes), &sizes);
    let viewer = Terminal::new(SIZE);
    let mut attach = sandbox.attach(&viewer, "browsed");
    let mut typing = join_browser(&sandbox, "browsed");
    let mut writing = join_browser(&sandbox, "browsed");
    let ids = viewer_ids(&session_info(&sandbox, "browsed"), ViewerKind::Browser);

    // The program's terminal echoes what it is typed, which shows that the session host has had it.
    typing.send_input(b"while-attached\r");
    typing.wait_for_output(b"while-attached");
    let attached = session_info(&sandbox, "browsed");
    assert_eq!(attached.size_owner, Some(0));

    launching.hang_up();
    attach.signal(Signal::TERM);
    attach.wait();
    wait_for_info(&sandbox, "browsed", "the desktop viewers to go", |info| {
        info.size_owner.is_none() && info.viewers.iter().all(|v| v.kind == ViewerKind::Browser)
    });

    typing.send_input(b"alone\r");
    assert!(next_responder(&mut typing));
    wait_for_owner(&sandbox, "browsed", Some(ids[0]), SIZE);

    writing.send(Message::Message {
        text: "written".to_owned(),
    });
    assert!(next_responder(&mut writing));
    assert!(!next_responder(&mut typing));
    wait_for_owner(&sandbox, "browsed", Some(ids[1]), SIZE);
}

#[test]
fn when_the_owner_leaves_nobody_owns_the_size_until_a_desktop_viewer_joins() {
    const JOINING: Size = Size { cols: 90, rows: 26 };
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (_launching, _launcher) = launch(&sandbox, "left", SIZE, &size_stand_in(&sizes), &sizes);
    let leaving = Terminal::new(LARGER);
    let mut leaving_attach = sandbox.attach(&leaving, "left");
    leaving.write(b"x");
    let owned = wait_for_info(&sandbox, "left", "the attached viewer to own", |info| {
        info.size == LARGER
    });
    assert_eq!(owned.size_owner, Some(attached_id(&owned)));

    leaving_attach.signal(Signal::TERM);
    leaving_attach.wait();

    wait_for_owner(&sandbox, "left", None, LARGER);
    let joining = Terminal::new(JOINING);
    let _joining_attach = sandbox.attach(&joining, "left");
    let joined = wait_for_info(&sandbox, "left", "the joining viewer to own", |info| {
        info.size == JOINING
    });
    assert_eq!(joined.size_owner, Some(attached_id(&joined)));
    wait_for_program_size(&sizes, JOINING);
}

#[test]
fn the_session_follows_the_owners_terminal_size_and_not_another_viewers() {
    const RESIZED: Size = Size { cols: 90, rows: 30 };
    const SHRUNK: Size = Size { cols: 85, rows: 28 };
    const ATTACHED: Size = Size {
        cols: 120,
        rows: 40,
    };
    const ATTACHED_RESIZED: Size = Size {
        cols: 110,
        rows: 35,
    };
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (launching, _launcher) = launch(&sandbox, "followed", SIZE, &size_stand_in(&sizes), &sizes);
    let mut observer = join_browser(&sandbox, "followed");
    let viewer = Terminal::new(ATTACHED);
    let _attach = sandbox.attach(&viewer, "followed");

    launching.set_size(RESIZED);

    wait_for_size(&mut observer, RESIZED);
    wait_for_owner(&sandbox, "followed", Some(0), RESIZED);
    wait_for_program_size(&sizes, RESIZED);

    // The notice shows that the session host has had the viewer's new size.
    viewer.set_size(SHRUNK);
    viewer.wait_for(&notice("followed", SHRUNK, RESIZED));
    wait_for_owner(&sandbox, "followed", Some(0), RESIZED);

    viewer.set_size(ATTACHED);
    viewer.write(b"x");
    let owned = wait_for_info(&sandbox, "followed", "the attached viewer to own", |info| {
        info.size == ATTACHED
    });
    let id = attached_id(&owned);
    assert_eq!(owned.size_owner, Some(id));
    viewer.set_size(ATTACHED_RESIZED);

    wait_for_size(&mut observer, ATTACHED_RESIZED);
    wait_for_owner(&sandbox, "followed", Some(id), ATTACHED_RESIZED);
    wait_for_program_size(&sizes, ATTACHED_RESIZED);

    // The launching terminal is now too small for the session, so it is shown the notice again.
    launching.set_size(LARGER);
    launching.wait_for(&notice("followed", LARGER, ATTACHED_RESIZED));
    wait_for_owner(&sandbox, "followed", Some(id), ATTACHED_RESIZED);
}

#[test]
fn only_the_responder_is_sent_the_programs_queries_and_answers_each_once() {
    const LAUNCHING_ANSWER: &[u8] = b"\x1b[?62;c";
    const BROWSER_ANSWER: &[u8] = b"\x1b[?1;2c";
    const ATTACHED_ANSWER: &[u8] = b"\x1b[?64;c";
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("answers");
    let (launching, mut launcher) = launch(
        &sandbox,
        "queried",
        SIZE,
        &query_stand_in(&report),
        reports.path(),
    );
    launching.wait_for(DEVICE_ATTRIBUTES_QUERY);
    launching.write(LAUNCHING_ANSWER);
    wait_for_line(&report, &answer_line(LAUNCHING_ANSWER));

    let mut browser = Peer::connect(&sandbox, "queried", Role::Server);
    browser.info();
    browser.join();
    assert!(!next_responder(&mut browser));
    let mut other = join_browser(&sandbox, "queried");
    browser.send(Message::TakeSize(SIZE));
    assert!(next_responder(&mut browser));
    browser.send_input(b"again\r");
    browser.wait_for_output(DEVICE_ATTRIBUTES_QUERY);
    browser.send_input(BROWSER_ANSWER);
    wait_for_line(&report, &answer_line(BROWSER_ANSWER));

    let viewer = Terminal::new(SIZE);
    let mut attach = sandbox.attach(&viewer, "queried");
    viewer.write(b"again\r");
    assert!(!next_responder(&mut browser));
    let shown = viewer.wait_for(DEVICE_ATTRIBUTES_QUERY);
    viewer.write(ATTACHED_ANSWER);
    wait_for_line(&report, &answer_line(ATTACHED_ANSWER));
    viewer.write(b"quit\r");
    assert_eq!(launcher.wait().code(), Some(0));
    assert_eq!(attach.wait().code(), Some(0));
    wait_for_exit(&mut browser, 0);
    wait_for_exit(&mut other, 0);

    assert_eq!(
        fs::read_to_string(&report).expect("the answers"),
        [LAUNCHING_ANSWER, BROWSER_ANSWER, ATTACHED_ANSWER]
            .map(|answer| format!("{}\n", answer_line(answer)))
            .concat()
    );
    assert_eq!(occurrences(&launching.output(), DEVICE_ATTRIBUTES_QUERY), 1);
    assert_eq!(occurrences(&browser.output(), DEVICE_ATTRIBUTES_QUERY), 1);
    assert_eq!(occurrences(&shown, DEVICE_ATTRIBUTES_QUERY), 1);
    assert_eq!(occurrences(&viewer.output(), DEVICE_ATTRIBUTES_QUERY), 1);
    assert_eq!(occurrences(&other.output(), DEVICE_ATTRIBUTES_QUERY), 0);
}

/// The line the query stand-in reports for `answer`.
fn answer_line(answer: &[u8]) -> String {
    answer
        .iter()
        .fold(ANSWER_PREFIX.to_owned(), |mut line, byte| {
            write!(line, "{byte:02x}").expect("a string takes text");
            line
        })
}

#[test]
fn an_attached_viewer_too_small_for_the_session_is_shown_the_notice_until_it_fits() {
    const SMALL: Size = Size { cols: 80, rows: 24 };
    const GROWN: Size = Size { cols: 90, rows: 26 };
    const WIDER: Size = Size {
        cols: 120,
        rows: 40,
    };
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch(&sandbox, "small", LARGER, LINE_PROGRAM, reports.path());
    let mut observer = join_browser(&sandbox, "small");
    let viewer = Terminal::new(SMALL);
    let mut attach = sandbox.attach(&viewer, "small");
    viewer.wait_for(&notice("small", SMALL, LARGER));

    launching.write(b"one\r");
    observer.wait_for_output(b"heard:one");
    // Output for the viewer would have been queued before the notice that follows.
    viewer.set_size(GROWN);
    let noticed = viewer.wait_for(&notice("small", GROWN, LARGER));
    assert!(
        !contains(&noticed, b"heard:one"),
        "{}",
        noticed.escape_ascii()
    );

    viewer.set_size(LARGER);
    wait_for_catch_up(&viewer, &notice("small", GROWN, LARGER));
    launching.write(b"two\r");
    viewer.wait_for(b"heard:two");

    launching.set_size(WIDER);
    viewer.wait_for(&notice("small", LARGER, WIDER));
    viewer.write(b"k");
    let owned = wait_for_info(&sandbox, "small", "the noticed viewer to own", |info| {
        info.size == LARGER
    });
    assert_eq!(owned.size_owner, Some(attached_id(&owned)));
    wait_for_catch_up(&viewer, &notice("small", LARGER, WIDER));
    observer.send_input(b"three\r");
    viewer.wait_for(b"heard:three");

    observer.send_input(b"quit\r");
    assert_eq!(launcher.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    assert_eq!(attach.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    assert_eq!(input_lines(reports.path()), ["one", "two", "three", "quit"]);
}

#[test]
fn the_launching_terminal_too_small_for_the_session_is_shown_the_notice_until_it_fits() {
    const GROWN: Size = Size { cols: 90, rows: 26 };
    const WIDER: Size = Size {
        cols: 110,
        rows: 34,
    };
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) =
        launch(&sandbox, "outgrown", SIZE, LINE_PROGRAM, reports.path());
    let mut observer = join_browser(&sandbox, "outgrown");
    let viewer = Terminal::new(LARGER);
    let mut attach = sandbox.attach(&viewer, "outgrown");

    viewer.write(b"hidden\r");
    launching.wait_for(&notice("outgrown", SIZE, LARGER));
    observer.wait_for_output(b"heard:hidden");
    // Output for the launching terminal would have been written before the notice that follows.
    launching.set_size(GROWN);
    let noticed = launching.wait_for(&notice("outgrown", GROWN, LARGER));
    assert!(
        !contains(&noticed, b"heard:hidden"),
        "{}",
        noticed.escape_ascii()
    );

    launching.set_size(LARGER);
    wait_for_catch_up(&launching, &notice("outgrown", GROWN, LARGER));
    observer.send_input(b"shown\r");
    launching.wait_for(b"heard:shown");

    viewer.set_size(WIDER);
    launching.wait_for(&notice("outgrown", LARGER, WIDER));
    launching.write(b"k");
    wait_for_owner(&sandbox, "outgrown", Some(0), LARGER);
    wait_for_catch_up(&launching, &notice("outgrown", LARGER, WIDER));
    observer.send_input(b"after\r");
    launching.wait_for(b"heard:after");

    observer.send_input(b"quit\r");
    assert_eq!(launcher.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    assert_eq!(attach.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    assert_eq!(
        input_lines(reports.path()),
        ["hidden", "shown", "after", "quit"]
    );
}

/// What a peer took of the program's output until it ended with `end`.
struct Taken {
    bytes: usize,
    /// The longest time between two messages.
    longest_pause: Duration,
}

/// Takes `peer`'s messages until the program's output it was sent ends with `end`, counting the
/// bytes of that output and the pauses between the messages. Looking only at the end keeps this
/// quick for megabytes of output.
fn take_output_until(peer: &mut Peer, end: &[u8]) -> Taken {
    let mut taken = Taken {
        bytes: 0,
        longest_pause: Duration::ZERO,
    };
    let mut tail = Vec::new();
    let mut last = Instant::now();
    while !tail.ends_with(end) {
        let message = peer
            .next(PATIENCE)
            .unwrap_or_else(|| panic!("the output stopped after {} bytes", taken.bytes));
        taken.longest_pause = taken.longest_pause.max(last.elapsed());
        last = Instant::now();
        if let Message::Output(bytes) | Message::Snapshot(bytes) = message {
            taken.bytes += bytes.len();
            tail.extend_from_slice(&bytes);
            tail.drain(..tail.len().saturating_sub(end.len()));
        }
    }
    taken
}

/// Waits for a resynchronisation: `Resync`, the session size, the screen as `Snapshot` messages and
/// whether the viewer is the responder, in that order. A `Resync` that the writer had already taken
/// when the queue overflowed once more lost the rest, so another resynchronisation may follow it,
/// and a `Resync` starts the wait over.
fn wait_for_resynchronisation(peer: &mut Peer) {
    peer.wait_for(|message| *message == Message::Resync, PATIENCE);
    let mut sized = false;
    let mut snapshots = 0;
    loop {
        match peer.next(PATIENCE) {
            Some(Message::Resync) => (sized, snapshots) = (false, 0),
            Some(Message::Size(_)) if !sized && snapshots == 0 => sized = true,
            Some(Message::Snapshot(_)) if sized => snapshots += 1,
            Some(Message::Responder { .. }) if sized && snapshots > 0 => return,
            other => panic!(
                "not the resynchronisation's next message after {snapshots} snapshots: {other:?}"
            ),
        }
    }
}

/// Waits until everything `terminal` has shown ends with `end`.
fn wait_for_end(terminal: &Terminal, end: &[u8], what: &str) {
    wait_until(|| terminal.output().ends_with(end), PATIENCE, what);
}

#[test]
fn a_viewer_that_stops_reading_is_resynchronised_without_holding_up_the_others() {
    const LINE: usize = 1024;
    // Twice as much as a viewer's queue holds, so that the stalled viewer's queue overflows.
    const LINES: usize = 8 * 1024;
    const PAUSE_BOUND: Duration = Duration::from_secs(3);
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch(
        &sandbox,
        "stalled",
        SIZE,
        &chatty_stand_in(LINE, LINES),
        reports.path(),
    );
    let viewer = Terminal::new(SIZE);
    let mut attach = sandbox.attach(&viewer, "stalled");
    let mut slow = join_browser(&sandbox, "stalled");
    let mut fast = join_browser(&sandbox, "stalled");

    slow.stop_reading();
    launching.write(b"go\n");

    let taken = take_output_until(&mut fast, b"DONE");
    assert!(taken.bytes >= LINE * LINES, "{} bytes", taken.bytes);
    assert!(
        taken.longest_pause < PAUSE_BOUND,
        "the output paused for {:?}",
        taken.longest_pause
    );
    wait_for_end(&launching, b"DONE", "the launching terminal to show it all");
    wait_for_end(&viewer, b"DONE", "the attached viewer to show it all");

    slow.resume_reading();
    wait_for_resynchronisation(&mut slow);
    launching.write(b"\n");
    assert_eq!(launcher.wait().code(), Some(0));
    assert_eq!(attach.wait().code(), Some(0));
    wait_for_exit(&mut slow, 0);
    wait_for_exit(&mut fast, 0);
}

#[test]
fn detach_lets_go_of_every_desktop_viewer_and_the_session_carries_on() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, mut launcher) = launch(&sandbox, "let-go", SIZE, LINE_PROGRAM, reports.path());
    let viewers = [Terminal::new(SIZE), Terminal::new(SIZE)];
    let before: Vec<_> = viewers.iter().map(Terminal::termios).collect();
    let mut attaches: Vec<Running> = viewers
        .iter()
        .map(|viewer| sandbox.attach(viewer, "let-go"))
        .collect();
    let mut browser = join_browser(&sandbox, "let-go");
    let mut control = Peer::connect(&sandbox, "let-go", Role::Detach);
    control.info();

    control.send(Message::Detach);

    assert_eq!(
        control.wait_for(
            |message| matches!(message, Message::Detached { .. }),
            PATIENCE
        ),
        Message::Detached { desktop_viewers: 3 }
    );
    for ((viewer, attach), before) in viewers.iter().zip(&mut attaches).zip(&before) {
        assert_eq!(attach.wait().code(), Some(0));
        viewer.wait_for(
            b"session-board: attach: this terminal has let go of session let-go, which carries on",
        );
        assert_same_settings(before, &viewer.termios());
    }
    launching.wait_for(
        b"session-board: this terminal has let go of session let-go, which carries on. Rejoin it \
          with: session-board attach let-go. You can close this terminal.\r\n",
    );
    let shown = launching.output().len();

    launching.write(b"from-let-go\r");
    browser.send_input(b"from-browser\r");
    browser.wait_for_output(b"heard:from-browser");
    let rejoining = Terminal::new(SIZE);
    let mut rejoined = sandbox.attach(&rejoining, "let-go");
    let info = session_info(&sandbox, "let-go");
    let kinds: Vec<ViewerKind> = info.viewers.iter().map(|viewer| viewer.kind).collect();
    assert_eq!(kinds, [ViewerKind::Browser, ViewerKind::Desktop]);
    rejoining.write(b"quit\r");

    assert_eq!(launcher.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    assert_eq!(rejoined.wait().code(), Some(LINE_PROGRAM_EXIT.into()));
    assert_eq!(launching.output().len(), shown);
    assert_eq!(input_lines(reports.path()), ["from-browser", "quit"]);
}

/// Sends a browser viewer's message holding an embedded end of a paste to a program that records
/// its raw input in `report`, ends the program, and gives what it recorded.
fn deliver_message(
    sandbox: &Sandbox,
    name: &str,
    script: &str,
    ready: &[u8],
    report: &Path,
) -> Vec<u8> {
    sandbox.stand_in("claude", script);
    let launching = Terminal::new(SIZE);
    let mut launcher = sandbox.start(&launching, launch_args(name, &[path_arg(report)]));
    launching.wait_for(ready);
    let mut browser = join_browser(sandbox, name);

    browser.send(Message::Message {
        text: "two\nli\x1b[201~nes".to_owned(),
    });
    wait_until(
        || fs::read(report).is_ok_and(|input| input.ends_with(b"\r")),
        PATIENCE,
        "the message to reach the program",
    );
    browser.send_input(b"quit");

    assert_eq!(launcher.wait().code(), Some(0));
    let input = fs::read(report).expect("the program's input");
    input[..input.len() - b"quit".len()].to_vec()
}

#[test]
fn a_message_reaches_a_program_in_bracketed_paste_as_one_paste_and_enter() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("input");

    let input = deliver_message(
        &sandbox,
        "pasted",
        &screen_stand_in(&report),
        SCREEN_DRAWN.as_bytes(),
        &report,
    );

    assert_eq!(input, b"\x1b[200~two\nlines\x1b[201~\r");
}

#[test]
fn a_message_reaches_a_program_without_bracketed_paste_as_its_text_and_enter() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let report = reports.path().join("input");

    let input = deliver_message(&sandbox, "typed-out", RAW_RECORDER, b"READY", &report);

    assert_eq!(input, b"two\nlines\r");
}
