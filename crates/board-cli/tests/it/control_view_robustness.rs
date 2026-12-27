//! What the Control view does when things go wrong, end to end: sessions that cannot be controlled
//! or have ended, a page that hangs, a session host that is lost and a server that shuts down.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::common::AT_ONCE;
use crate::pty::{
    ControlView, LAUNCH_SIZE, LINE_PROGRAM, LINE_PROGRAM_EXIT, LinkedSession, LinkedWorld,
    PATIENCE, Peer, Refused, SCREEN_DRAWN, SCREEN_WORDS, ViewFrame, chatty_stand_in, contains,
    path_arg, report_dir, screen_stand_in, wait_until,
};
use board_session_host::protocol::Role;
use rustix::process::Signal;
use serde_json::{Value, json};

const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
const OTHER_SID: &str = "2b9a6d10-5c3e-4f71-a8d2-6e4b0c9f1a35";

const LINE_BYTES: usize = 4096;
/// Far more than the server's queue for a page and the socket buffers of both ends hold together.
const LINES: usize = 4096;
/// A stream that lasts long enough for requests to the board to be made while it flows.
const SHORT_STREAM_LINES: usize = LINES / 4;
/// How long the server takes at most to look for a session host that was lost, and to say so.
const LOST_HOST_LIMIT: Duration = Duration::from_secs(8);
/// How long the whole of the program's output may take to reach a page, which the session host
/// handles slowly in a build without optimisations.
const STREAM_PATIENCE: Duration = Duration::from_secs(60);
/// How long a test waits to see that something did not happen.
const QUIET: Duration = Duration::from_millis(500);

/// Launches the program that writes `lines` lines of [`LINE_BYTES`] bytes when it is typed a line,
/// prints `DONE`, and prints `AFTER` when it is typed another line.
fn launch_chatty(world: &LinkedWorld, name: &str, lines: usize) -> LinkedSession {
    let program = format!("{}printf AFTER\n", chatty_stand_in(LINE_BYTES, lines));
    let session = world.launch(name, &program, &[]);
    session.terminal.wait_for(b"READY");
    session
}

/// Launches the program that answers the lines it is typed and records them in `reports`, and
/// waits until it is ready.
fn launch_line_program(world: &LinkedWorld, name: &str, reports: &Path) -> LinkedSession {
    let session = world.launch(name, LINE_PROGRAM, &[path_arg(reports)]);
    session.terminal.wait_for(b"READY");
    session
}

/// Opens the terminal of `session` and takes the catch-up, up to the frame that tells whether the
/// page is the responder.
fn open(world: &LinkedWorld, session: &LinkedSession) -> ControlView {
    let mut view = ControlView::connect(world.board.port, &session.sid);
    view.wait_for(|frame| frame.is("responder"));
    view
}

/// How long the page takes to be sent everything the program writes once it is told to start.
fn time_to_done(view: &mut ControlView) -> Duration {
    let started = Instant::now();
    view.send_input(b"\n");
    view.wait_for_bytes_within(b"DONE", STREAM_PATIENCE);
    started.elapsed()
}

/// Tells the program of [`launch_chatty`] to end, and checks that it did.
fn end_chatty(view: &mut ControlView, session: &mut LinkedSession) {
    view.send_input(b"\n");
    assert_eq!(session.launcher.wait().code(), Some(0));
}

/// What the server answers to a page that opens the terminal of `sid`, as a page served by it does.
fn refusal(world: &LinkedWorld, sid: &str) -> Refused {
    let host = format!("127.0.0.1:{}", world.board.port);
    ControlView::try_connect(
        world.board.port,
        sid,
        &host,
        Some(&format!("http://{host}")),
    )
    .err()
    .expect("the terminal is refused")
}

fn assert_catch_up(view: &ControlView) {
    let frames = view.frames();
    assert_eq!(frames[0], ViewFrame::Json(json!({"type": "reset"})));
    assert!(
        frames[1].is_size(LAUNCH_SIZE.cols, LAUNCH_SIZE.rows),
        "{}",
        frames[1]
    );
    let [snapshot @ .., fact, responder] = &frames[2..] else {
        panic!("{frames:#?}");
    };
    assert!(
        fact.is_size_fact("none", LAUNCH_SIZE.cols, LAUNCH_SIZE.rows),
        "{fact}"
    );
    assert!(responder.is("responder"), "{responder}");
    assert!(
        !snapshot.is_empty()
            && snapshot
                .iter()
                .all(|frame| matches!(frame, ViewFrame::Bytes(_)))
    );
}

#[test]
fn a_session_without_a_link_is_not_controllable() {
    let world = LinkedWorld::new();
    world.board.session(SID, &json!({"title": "not linked"}));

    let refused = refusal(&world, SID);

    assert_eq!(refused.status, 409);
    assert_eq!(
        refused.json(),
        json!({"error": "this session is not controllable"})
    );
}

#[test]
fn a_session_whose_program_has_exited_has_ended() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let mut session = launch_line_program(&world, "finished", reports.path());
    session.terminal.write(b"quit\r");
    assert_eq!(
        session.launcher.wait().code(),
        Some(LINE_PROGRAM_EXIT.into())
    );
    wait_until(
        || world.board.show(&session.sid)["live"] == false,
        PATIENCE,
        "the board to show the session as not live",
    );

    let refused = refusal(&world, &session.sid);

    assert_eq!(refused.status, 409);
    assert_eq!(refused.json(), json!({"error": "this session has ended"}));
}

#[test]
fn a_page_is_told_that_the_session_ended_with_the_programs_exit_code_and_is_closed() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let mut session = launch_line_program(&world, "ending", reports.path());
    let mut view = open(&world, &session);

    view.send_input(b"quit\r");

    let ended = view.wait_for(|frame| frame.is("ended"));
    assert_eq!(
        ended,
        ViewFrame::Json(json!({"type": "ended", "exitCode": LINE_PROGRAM_EXIT}))
    );
    assert_eq!(view.wait_for_close(), Some(1000));
    assert_eq!(
        session.launcher.wait().code(),
        Some(LINE_PROGRAM_EXIT.into())
    );
    view.send_message_if_open("too late");
    thread::sleep(QUIET);
    assert_eq!(world.board.events(Some("message")), Vec::<Value>::new());
}

#[test]
fn two_views_of_one_session_are_each_sent_their_own_catch_up() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let mut session = world.launch(
        "shared",
        &screen_stand_in(&reports.path().join("input")),
        &[],
    );
    session.terminal.wait_for(SCREEN_DRAWN.as_bytes());

    let mut first = open(&world, &session);
    let second = open(&world, &session);

    assert_catch_up(&first);
    assert_catch_up(&second);
    assert_eq!(first.bytes(), second.bytes());
    assert!(contains(second.bytes(), SCREEN_WORDS[0].2.as_bytes()));
    while let Some(frame) = first.next(QUIET) {
        assert!(!frame.is("reset"), "the first view was reset by the second");
    }
    first.send_input(b"quit");
    assert_eq!(session.launcher.wait().code(), Some(0));
}

#[test]
fn a_page_that_stops_reading_delays_no_other_and_is_resynchronised_when_it_reads_again() {
    let world = LinkedWorld::new();
    let mut alone = launch_chatty(&world, "alone", LINES);
    let mut only_view = open(&world, &alone);
    let one_view = time_to_done(&mut only_view);
    end_chatty(&mut only_view, &mut alone);

    let mut session = launch_chatty(&world, "crowded", LINES);
    let mut reading = open(&world, &session);
    let mut stalled = open(&world, &session);
    stalled.stop_reading();
    // A page that sends nothing for longer than the server's silence limit is dropped; a browser
    // whose script hangs still answers pings by itself.
    let (stop_heartbeat, heartbeat_stopped) = mpsc::channel::<()>();
    let heartbeat = thread::spawn(move || {
        while let Err(RecvTimeoutError::Timeout) =
            heartbeat_stopped.recv_timeout(Duration::from_secs(1))
        {
            stalled.send_pong();
        }
        stalled
    });

    let two_views = time_to_done(&mut reading);
    drop(stop_heartbeat);
    let mut stalled = heartbeat
        .join()
        .expect("the heartbeat thread does not panic");

    assert!(
        two_views < one_view * 4 + Duration::from_secs(3),
        "{two_views:?} with a view that does not read, {one_view:?} with one view"
    );
    let caught_up = stalled.frames().len();
    stalled.resume_reading();
    stalled.wait_for_bytes_within(b"DONE", STREAM_PATIENCE);
    reading.send_input(b"\n");
    stalled.wait_for_bytes(b"AFTER");
    assert_eq!(session.launcher.wait().code(), Some(0));

    let after = &stalled.frames()[caught_up..];
    let reset = after
        .iter()
        .rposition(|frame| frame.is("reset"))
        .expect("the page that hung was reset");
    let resynchronised = &after[reset..];
    assert!(
        resynchronised[1].is_size(LAUNCH_SIZE.cols, LAUNCH_SIZE.rows),
        "{}",
        resynchronised[1]
    );
    let responder = resynchronised
        .iter()
        .position(|frame| frame.is("responder"))
        .expect("the resynchronised page is told whether it is the responder");
    let [snapshot @ .., fact] = &resynchronised[2..responder] else {
        panic!("nothing between the size and the responder");
    };
    assert!(
        snapshot
            .iter()
            .all(|frame| matches!(frame, ViewFrame::Bytes(_)))
    );
    assert!(
        fact.is_size_fact("none", LAUNCH_SIZE.cols, LAUNCH_SIZE.rows),
        "{fact}"
    );
    let live: Vec<u8> = resynchronised[responder + 1..]
        .iter()
        .filter_map(|frame| match frame {
            ViewFrame::Bytes(bytes) => Some(bytes.as_slice()),
            ViewFrame::Json(_) => None,
        })
        .flatten()
        .copied()
        .collect();
    assert!(contains(&live, b"AFTER"));
}

#[test]
fn a_lost_session_host_ends_the_page_after_the_server_looked_for_it_again() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let session = launch_line_program(&world, "vanishing", reports.path());
    let mut view = open(&world, &session);
    let host_pids = Peer::connect(&world.sandbox, &session.name, Role::Listing)
        .info()
        .session_host_pids;
    assert_eq!(
        host_pids[0],
        u32::try_from(session.launcher.pid().as_raw_nonzero().get()).expect("a pid")
    );

    session.launcher.signal(Signal::KILL);
    let lost = Instant::now();

    let ended = view.wait_for(|frame| frame.is("ended"));
    assert_eq!(ended, ViewFrame::Json(json!({"type": "ended"})));
    assert_eq!(view.wait_for_close(), Some(1000));
    let looked_for = lost.elapsed();
    assert!(
        looked_for >= Duration::from_secs(2) && looked_for < LOST_HOST_LIMIT,
        "the page was told after {looked_for:?}"
    );
}

#[test]
fn a_server_shutdown_closes_an_open_page_as_going_away() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let mut session = launch_line_program(&world, "shutdown", reports.path());
    let mut view = open(&world, &session);

    world.board.api("POST", "shutdown", None);

    assert_eq!(view.wait_for_close(), Some(1001));
    session.terminal.write(b"quit\r");
    assert_eq!(
        session.launcher.wait().code(),
        Some(LINE_PROGRAM_EXIT.into())
    );
}

#[test]
fn the_board_answers_at_once_while_a_view_is_sent_a_stream() {
    let world = LinkedWorld::new();
    world.board.session(OTHER_SID, &json!({}));
    let mut session = launch_chatty(&world, "streaming", SHORT_STREAM_LINES);
    let mut view = open(&world, &session);
    view.send_input(b"\n");
    view.wait_for_bytes(b"xxxxxxxx");

    let started = Instant::now();
    let board = world.board.http("GET", "/api/board", None);
    let board_time = started.elapsed();
    let started = Instant::now();
    let patched = world.board.http(
        "PATCH",
        &format!("/api/sessions/{OTHER_SID}/items/a"),
        Some(&json!({"title": "renamed"})),
    );
    let patch_time = started.elapsed();

    assert_eq!(board.map(|(status, _)| status), Some(200));
    assert_eq!(patched.map(|(status, _)| status), Some(200));
    assert!(board_time < AT_ONCE, "GET /api/board took {board_time:?}");
    assert!(patch_time < AT_ONCE, "PATCH took {patch_time:?}");
    assert_eq!(world.board.board_item(OTHER_SID, "a")["title"], "renamed");
    view.wait_for_bytes_within(b"DONE", STREAM_PATIENCE);
    end_chatty(&mut view, &mut session);
}
