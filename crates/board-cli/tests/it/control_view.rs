//! The page of a Control view, end to end: a real board server, real session hosts linked to
//! sessions of the board and running stand-in programs, and a client of the terminal WebSocket in
//! the place of the page.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::num::NonZeroU16;
use std::path::Path;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

use board_session_host::host::OwnerReason;
use board_session_host::protocol::{Role, ViewerKind};
use board_session_host::recording::{RecordedKind, Recording};

use crate::common::AT_ONCE;
use crate::pty::{
    ControlView, LAUNCH_SIZE, LINE_PROGRAM, LINE_PROGRAM_EXIT, LinkedSession, LinkedWorld,
    PATIENCE, POLL, Peer, RAW_RECORDER, Running, SCREEN_DRAWN, SCREEN_WORDS, Terminal, ViewFrame,
    contains, path_arg, report_dir, screen_stand_in, size_stand_in, wait_for_line, wait_until,
};
use serde_json::{Value, json};

/// The size the page asks for, which differs from the launching terminal's.
const ASKED: (u16, u16) = (100, 30);

/// What the program of [`size_stand_in`] reports once the session has [`ASKED`] for its size.
const ASKED_LINE: &str = "30 100";

/// How long a test waits to see that something did not happen.
const QUIET: Duration = Duration::from_millis(500);

/// How long the board waits for a sign of life from a page before it ends the page's connection.
const SILENCE_LIMIT: Duration = Duration::from_secs(6);

/// The time a loaded machine may add to the limit.
const MARGIN: Duration = Duration::from_secs(3);

/// How long a test watches a page that keeps reading, which is well past the limit; the board sends
/// it a frame about every 2 seconds meanwhile.
const WATCHED: Duration = Duration::from_secs(16);

/// Launches a session whose program draws the screen stand-in's screen and records the input it is
/// sent in `report`, and waits until it has drawn.
fn launch_screen(world: &LinkedWorld, name: &str, report: &Path) -> LinkedSession {
    let session = world.launch(name, &screen_stand_in(report), &[]);
    session.terminal.wait_for(SCREEN_DRAWN.as_bytes());
    session
}

/// Opens the terminal of `session` and takes the catch-up, up to the frame that tells whether the
/// page is the responder.
fn open(world: &LinkedWorld, session: &LinkedSession) -> ControlView {
    let mut view = ControlView::connect(world.board.port, &session.sid);
    view.wait_for(|frame| frame.is("responder"));
    view
}

/// Launches a session whose program reports its terminal's size to `sizes` each time it changes,
/// and waits until it is ready.
fn launch_size_stand_in(world: &LinkedWorld, name: &str, sizes: &Path) -> LinkedSession {
    let session = world.launch(name, &size_stand_in(sizes), &[]);
    session.terminal.wait_for(b"READY");
    session
}

/// What the program of [`size_stand_in`] reports for the launching terminal's size.
fn launch_line() -> String {
    format!("{} {}", LAUNCH_SIZE.rows, LAUNCH_SIZE.cols)
}

/// The lines the program of [`size_stand_in`] has reported so far.
fn reported(sizes: &Path) -> Vec<String> {
    fs::read_to_string(sizes)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Makes the page take the size [`ASKED`] and waits until it has it and the program is told.
fn take_the_size(view: &mut ControlView, sizes: &Path) {
    let (cols, rows) = ASKED;
    view.send_fit(cols, rows);
    view.wait_for(|frame| frame.is_responder(true));
    view.wait_for(|frame| frame.is_size(cols, rows));
    wait_for_line(sizes, ASKED_LINE);
}

/// Waits up to `patience` until nobody owns the size of `session`, and then checks that this told
/// the program reporting to `sizes` nothing: the page's size is the only one it was ever told.
fn assert_size_left_to_nobody(
    world: &LinkedWorld,
    session: &LinkedSession,
    sizes: &Path,
    patience: Duration,
) {
    wait_until(
        || {
            Peer::connect(&world.sandbox, &session.name, Role::Listing)
                .info()
                .size_owner
                .is_none()
        },
        patience,
        "nobody to own the size",
    );
    thread::sleep(QUIET);
    assert_eq!(reported(sizes), [ASKED_LINE]);
}

/// Launches a session as [`launch_size_stand_in`] does, recorded in `recording`.
fn launch_recorded(
    world: &LinkedWorld,
    name: &str,
    sizes: &Path,
    recording: &Path,
) -> LinkedSession {
    let session = world.launch_recorded(recording, name, &size_stand_in(sizes), &[]);
    session.terminal.wait_for(b"READY");
    session
}

/// What a recording tells of the session size.
#[derive(Debug, Default, PartialEq, Eq)]
struct RecordedChanges {
    /// The sizes the session changed to, as columns and rows.
    sizes: Vec<(u16, u16)>,
    /// The kinds of viewer that came to own the size, or `None` for nobody, and why.
    owners: Vec<(Option<ViewerKind>, OwnerReason)>,
}

fn recorded_changes(recording: &Path) -> RecordedChanges {
    let mut changes = RecordedChanges::default();
    for event in Recording::open(recording)
        .expect("a readable recording")
        .into_events()
    {
        match event.kind {
            RecordedKind::Size(size) => changes.sizes.push((size.cols, size.rows)),
            RecordedKind::Owner { viewer, reason } => {
                let kind = viewer.map(|(_, kind)| kind);
                changes.owners.push((kind, reason));
            }
            _ => {}
        }
    }
    changes
}

/// Makes the page take the size [`ASKED`] with its request number `seq`, and waits until it has it
/// and the program is told.
fn click(view: &mut ControlView, seq: u64, sizes: &Path) {
    let (cols, rows) = ASKED;
    view.send_want_size("take", seq, cols, rows);
    view.wait_for(|frame| frame.is_responder(true));
    view.wait_for(|frame| frame.is_size(cols, rows));
    wait_for_line_last(sizes, ASKED_LINE);
}

/// How a page asks for the size.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asks {
    /// With numbered requests, each of which is answered.
    WantSize,
    /// With `fit`, which has no answer.
    Fit,
}

/// A page that asks for the size, and what it was last told about it.
struct SizingPage {
    view: ControlView,
    asks: Asks,
    /// The number of its latest numbered request.
    seq: u64,
    fact: Value,
    size: Value,
    responder: Value,
}

impl SizingPage {
    fn open(world: &LinkedWorld, sid: &str, asks: Asks) -> Self {
        Self {
            view: ControlView::connect(world.board.port, sid),
            asks,
            seq: 0,
            fact: Value::Null,
            size: Value::Null,
            responder: Value::Null,
        }
    }

    /// Asks to own the size, at `size`.
    fn take(&mut self, size: (u16, u16)) {
        self.ask("take", size);
    }

    /// Asks for `size` as the size of a page whose room has changed.
    fn resize(&mut self, size: (u16, u16)) {
        self.ask("keep", size);
    }

    fn ask(&mut self, want: &str, (cols, rows): (u16, u16)) {
        match self.asks {
            Asks::WantSize => {
                self.seq += 1;
                self.view.send_want_size(want, self.seq, cols, rows);
            }
            Asks::Fit => self.view.send_fit(cols, rows),
        }
    }

    /// Takes in every frame that has arrived.
    fn catch_up(&mut self) {
        while let Some(frame) = self.view.next(Duration::ZERO) {
            let ViewFrame::Json(value) = &frame else {
                continue;
            };
            match frame.frame_type() {
                Some("sizeFact") => self.fact = value.clone(),
                Some("size") => self.size = value.clone(),
                Some("responder") => self.responder = value["responder"].clone(),
                _ => {}
            }
        }
    }

    /// Whether the page knows what its latest request came to.
    fn is_answered(&self) -> bool {
        self.fact["answered"] == self.seq && (self.seq == 0 || self.fact["outcome"] != "notYet")
    }

    /// What the page was told that is the same for all pages of the session.
    fn shared_fact(&self) -> [&Value; 3] {
        ["generation", "cols", "rows"].map(|field| &self.fact[field])
    }

    /// Whether the size and the responder it was told are those of the fact.
    fn is_told_one_thing(&self) -> bool {
        self.size["cols"] == self.fact["cols"]
            && self.size["rows"] == self.fact["rows"]
            && self.responder == (self.fact["owner"] == "you")
    }

    /// The size it was told, as the program of [`size_stand_in`] reports it.
    fn size_line(&self) -> String {
        format!("{} {}", self.fact["rows"], self.fact["cols"])
    }
}

/// Waits until every request of `pages` is answered, both pages are told the same, and that is
/// what the program reporting to `sizes` was told last.
fn wait_until_agreed(pages: &mut [SizingPage; 2], sizes: &Path) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        for page in pages.iter_mut() {
            page.catch_up();
        }
        let [one, other] = &*pages;
        let told = reported(sizes);
        let owners = [one, other].map(|page| page.fact["owner"].as_str());
        if [one, other]
            .iter()
            .all(|page| page.is_answered() && page.is_told_one_thing())
            && one.shared_fact() == other.shared_fact()
            && matches!(
                owners,
                [Some("you"), Some("page")]
                    | [Some("page"), Some("you")]
                    | [Some("none"), Some("none")]
            )
            && told.last() == Some(&one.size_line())
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the pages, which sent {} and {} requests, were told {} and {}, the program {told:?}",
            one.seq,
            other.seq,
            one.fact,
            other.fact,
        );
        thread::sleep(POLL);
    }
}

/// Has two pages and `terminal` contend for the size of the session `sid`, whose program reports
/// to `sizes`, and checks that all of them agree each time it is over. The second page asks as
/// `second` says.
fn contend_for_the_size(
    world: &LinkedWorld,
    sid: &str,
    terminal: &Terminal,
    sizes: &Path,
    second: Asks,
) {
    let mut pages = [
        SizingPage::open(world, sid, Asks::WantSize),
        SizingPage::open(world, sid, second),
    ];
    for page in &mut pages {
        wait_until(
            || {
                page.catch_up();
                !page.responder.is_null()
            },
            PATIENCE,
            "the page to have joined",
        );
    }

    for round in 0..5 {
        let [one, other] = &mut pages;
        one.take((100 + round, 30));
        other.take((70 + round, 40));
        one.view.send_input(b"k");
        one.take((100 + round, 31));
        other.resize((70 + round, 20));
        terminal.write(b"x");
        one.resize((100 + round, 32));
        other.take((70 + round, 21));
        wait_until_agreed(&mut pages, sizes);
    }

    // What was still on its way from the terminal may have changed the size since.
    thread::sleep(QUIET);
    wait_until_agreed(&mut pages, sizes);
    for size in [(110, 35), (75, 45)] {
        pages[0].take(size);
        wait_until_agreed(&mut pages, sizes);
        assert_eq!(pages[0].fact["outcome"], "applied");
        assert_eq!(pages[0].size_line(), format!("{} {}", size.1, size.0));

        terminal.write(b"x");
        wait_for_line_last(sizes, &launch_line());
        wait_until_agreed(&mut pages, sizes);
        assert_eq!(pages[0].fact["owner"], "none");
    }
}

/// Waits until the program reporting to `sizes` was told `line` last.
fn wait_for_line_last(sizes: &Path, line: &str) {
    wait_until(
        || reported(sizes).last().is_some_and(|last| last == line),
        PATIENCE,
        &format!("the program to be told {line} last"),
    );
}

/// Every frame the page is sent within `duration`.
fn frames_within(view: &mut ControlView, duration: Duration) -> Vec<ViewFrame> {
    let deadline = Instant::now() + duration;
    let mut frames = Vec::new();
    while let Some(frame) = view.next(deadline.saturating_duration_since(Instant::now())) {
        frames.push(frame);
    }
    frames
}

/// Asserts that `frames` change neither who is the responder nor the session size from `cols` by
/// `rows`.
fn assert_size_kept(frames: &[ViewFrame], cols: u16, rows: u16) {
    for frame in frames {
        assert!(
            !frame.is("responder") && (!frame.is("size") || frame.is_size(cols, rows)),
            "{frame} in {frames:#?}"
        );
    }
}

/// Waits until the program's input in `report` ends with `end`, and returns it.
fn wait_for_input_ending(report: &Path, end: &[u8]) -> Vec<u8> {
    let mut input = Vec::new();
    wait_until(
        || {
            input = fs::read(report).unwrap_or_default();
            input.ends_with(end)
        },
        PATIENCE,
        "the program to be sent the input",
    );
    input
}

/// Tells the program of the screen stand-in to end, and checks that it did.
fn end_screen(view: &mut ControlView, session: &mut LinkedSession) {
    view.send_input(b"quit");
    assert_eq!(session.launcher.wait().code(), Some(0));
}

/// Sends `text` as a message to a program that records its input in `report`, and returns what
/// the program was sent for it.
fn message_as_input(
    world: &LinkedWorld,
    session: &mut LinkedSession,
    report: &Path,
    text: &str,
) -> Vec<u8> {
    let mut view = open(world, session);

    view.send_message(text);

    wait_for_input_ending(report, b"\r");
    view.send_input(b"quit");
    assert_eq!(session.launcher.wait().code(), Some(0));
    let input = fs::read(report).expect("the program's input");
    input[..input.len() - b"quit".len()].to_vec()
}

fn assert_words_drawn(bytes: &[u8]) {
    let count = |count| NonZeroU16::new(count).expect("a terminal has rows and columns");
    let mut emulator = vt100::Parser::new(count(LAUNCH_SIZE.rows), count(LAUNCH_SIZE.cols), 0);
    emulator.process(bytes);
    for (row, column, text) in SCREEN_WORDS {
        let width = u16::try_from(text.len()).expect("a short word");
        let at_place = emulator
            .screen()
            .rows(column - 1, width)
            .nth(usize::from(row - 1))
            .expect("the row is on the screen");
        assert_eq!(at_place, text, "{}", emulator.screen().contents());
    }
}

/// The event with its time left out, which is what differs from run to run.
fn without_time(event: &Value) -> Value {
    let mut event = event.clone();
    event
        .as_object_mut()
        .expect("an event is an object")
        .remove("at");
    event
}

/// The event with its time and its page connection left out, which is what differs from run to
/// run, and the page connection's number, which must be a positive integer.
fn without_connection(event: &Value) -> (u64, Value) {
    let mut event = without_time(event);
    let connection = event
        .as_object_mut()
        .expect("an event is an object")
        .remove("connection")
        .and_then(|connection| connection.as_u64())
        .filter(|connection| *connection > 0)
        .expect("the page connection is a positive integer");
    (connection, event)
}

#[test]
fn a_joining_page_is_sent_a_reset_the_size_the_snapshot_who_owns_the_size_and_that_it_is_not_the_responder()
 {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let mut session = launch_screen(&world, "joined", &reports.path().join("input"));

    let mut view = ControlView::connect(world.board.port, &session.sid);
    view.wait_for(|frame| frame.is("responder"));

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
        snapshot
            .iter()
            .all(|frame| matches!(frame, ViewFrame::Bytes(_)))
    );
    assert!(
        fact.is_size_fact("none", LAUNCH_SIZE.cols, LAUNCH_SIZE.rows),
        "{fact}"
    );
    assert!(responder.is_responder(false), "{responder}");
    assert_words_drawn(view.bytes());
    end_screen(&mut view, &mut session);
}

#[test]
fn a_joined_page_is_sent_the_programs_output_as_it_is_written() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let mut session = world.launch("lively", LINE_PROGRAM, &[path_arg(reports.path())]);
    session.terminal.wait_for(b"READY");
    let mut view = open(&world, &session);
    let joined = view.frames().len();

    session.terminal.write(b"typed here\r");

    view.wait_for_bytes(b"heard:typed here");
    let live: Vec<u8> = view.frames()[joined..]
        .iter()
        .filter_map(|frame| match frame {
            ViewFrame::Bytes(bytes) => Some(bytes.as_slice()),
            ViewFrame::Json(_) => None,
        })
        .flatten()
        .copied()
        .collect();
    assert!(contains(&live, b"heard:typed here\r\n"));
    view.send_input(b"quit\r");
    assert_eq!(
        session.launcher.wait().code(),
        Some(LINE_PROGRAM_EXIT.into())
    );
}

#[test]
fn a_message_reaches_a_program_in_bracketed_paste_as_one_paste_and_enter() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "pasted", &report);

    let input = message_as_input(
        &world,
        &mut session,
        &report,
        "first line\n\tsecond ✓ line\n",
    );

    assert_eq!(
        input,
        "\x1b[200~first line\n\tsecond ✓ line\n\x1b[201~\r".as_bytes()
    );
}

#[test]
fn a_message_reaches_a_program_without_bracketed_paste_as_its_text_and_enter() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = world.launch("typed-out", RAW_RECORDER, &[path_arg(&report)]);
    session.terminal.wait_for(b"READY");

    let input = message_as_input(
        &world,
        &mut session,
        &report,
        "first line\n\tsecond ✓ line\n",
    );

    assert_eq!(input, "first line\n\tsecond ✓ line\n\r".as_bytes());
}

#[test]
fn input_bytes_reach_the_program_unchanged() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "keys", &report);
    let mut view = open(&world, &session);
    let keys = "\x1b[1;5C\x1b[A żółw \u{1}\u{7f}".as_bytes();

    view.send_input(keys);

    wait_for_input_ending(&report, keys);
    end_screen(&mut view, &mut session);
    assert_eq!(
        fs::read(&report).expect("the program's input"),
        [keys, b"quit"].concat()
    );
}

#[test]
fn a_page_takes_the_size_it_asks_for_and_leaves_it_as_it_is_with_release() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "released", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    view.send_release();

    view.wait_for(|frame| frame.is_responder(false));
    assert_size_left_to_nobody(&world, &session, &sizes, PATIENCE);
}

#[test]
fn typing_at_the_launching_terminal_still_takes_the_size_from_the_page() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "typed-over", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    session.terminal.write(b"x");

    view.wait_for(|frame| frame.is_responder(false));
    view.wait_for(|frame| frame.is_size(LAUNCH_SIZE.cols, LAUNCH_SIZE.rows));
    wait_for_line(&sizes, &launch_line());
}

#[test]
fn two_pages_and_the_launching_terminal_contending_for_the_size_end_up_agreed() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "contended", &sizes);

    contend_for_the_size(
        &world,
        &session.sid,
        &session.terminal,
        &sizes,
        Asks::WantSize,
    );
}

#[test]
fn a_page_that_asks_with_fit_agrees_on_the_size_with_one_whose_requests_are_answered() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "mixed", &sizes);

    contend_for_the_size(&world, &session.sid, &session.terminal, &sizes, Asks::Fit);
}

/// The board links no session to a shell, so the link of an ordinary session is made to name one.
#[test]
fn two_pages_and_a_terminal_contending_for_the_size_of_a_shell_end_up_agreed() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "ordinary", &reports.path().join("unused"));
    let sandbox = &world.sandbox;
    sandbox.stand_in("stand-in-shell", &size_stand_in(&sizes));
    let mut launch_shell = sandbox.command(["launch-shell", "--name", "shell", "--cwd"]);
    launch_shell
        .arg(reports.path())
        .args(["--", "stand-in-shell"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _shell = Running::spawn(launch_shell);
    wait_until(
        || world.is_listed("shell"),
        PATIENCE,
        "the shell to be listed",
    );
    let terminal = Terminal::new(LAUNCH_SIZE);
    let _attached = Running::spawn(sandbox.session_command(&terminal, ["attach", "shell"]));
    terminal.wait_for(b"READY");
    let board_file = world.board.board_file(&session.sid);
    let mut board: Value =
        serde_json::from_str(&fs::read_to_string(&board_file).expect("the board file"))
            .expect("the board file is JSON");
    board["link"]["name"] = json!("shell");
    fs::write(&board_file, board.to_string()).expect("the board file is written");

    contend_for_the_size(&world, &session.sid, &terminal, &sizes, Asks::WantSize);
}

#[test]
fn a_page_closing_its_connection_leaves_the_size_as_it_is_and_nobody_owning_it() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "closed", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    view.close();

    assert_size_left_to_nobody(&world, &session, &sizes, PATIENCE);
}

#[test]
fn a_page_owning_the_size_that_goes_silent_loses_its_connection_and_the_size_stays_as_it_is() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "frozen", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    view.stop_reading();
    assert_size_left_to_nobody(&world, &session, &sizes, SILENCE_LIMIT + MARGIN);

    view.resume_reading();
    view.wait_for_close();
}

#[test]
fn a_page_owning_the_size_that_keeps_reading_keeps_its_connection_and_the_size() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "reading", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);
    let (cols, rows) = ASKED;

    let frames = frames_within(&mut view, WATCHED);

    assert_size_kept(&frames, cols, rows);
    let alive = frames.iter().filter(|frame| frame.is("alive")).count();
    assert!(alive >= 6, "{alive} alive frames in {frames:#?}");
    assert_eq!(reported(&sizes), [ASKED_LINE]);
}

#[test]
fn a_release_sent_just_before_closing_leaves_the_size_as_it_is_and_nobody_owning_it() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "released-and-closed", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    view.send_release();
    view.close();

    assert_size_left_to_nobody(&world, &session, &sizes, PATIENCE);
}

#[test]
fn a_page_that_takes_the_size_and_leaves_makes_one_change_of_the_size_beside_a_terminal() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let recording = reports.path().join("rec");
    let session = launch_recorded(&world, "visited", &sizes, &recording);
    let mut view = open(&world, &session);
    let (cols, rows) = ASKED;
    click(&mut view, 1, &sizes);

    view.send_want_size("release", 2, cols, rows);
    view.wait_for(|frame| match frame {
        ViewFrame::Json(fact) => fact["answered"] == 2 && fact["outcome"] == "refused",
        ViewFrame::Bytes(_) => false,
    });
    view.close();

    assert_size_left_to_nobody(&world, &session, &sizes, PATIENCE);
    assert_eq!(
        recorded_changes(&recording),
        RecordedChanges {
            sizes: vec![ASKED],
            owners: vec![
                (Some(ViewerKind::Browser), OwnerReason::PageAsked),
                (None, OwnerReason::OwnerLeft),
            ],
        }
    );
}

#[test]
fn a_page_a_key_at_the_terminal_and_the_page_again_each_change_the_size_once() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let recording = reports.path().join("rec");
    let session = launch_recorded(&world, "alternated", &sizes, &recording);
    let mut view = open(&world, &session);

    click(&mut view, 1, &sizes);
    session.terminal.write(b"x");
    view.wait_for(|frame| frame.is_responder(false));
    wait_for_line_last(&sizes, &launch_line());
    click(&mut view, 2, &sizes);

    thread::sleep(QUIET);
    assert_eq!(
        recorded_changes(&recording),
        RecordedChanges {
            sizes: vec![ASKED, (LAUNCH_SIZE.cols, LAUNCH_SIZE.rows), ASKED],
            owners: vec![
                (Some(ViewerKind::Browser), OwnerReason::PageAsked),
                (Some(ViewerKind::Desktop), OwnerReason::Typed),
                (Some(ViewerKind::Browser), OwnerReason::PageAsked),
            ],
        }
    );
}

#[test]
fn a_page_that_connects_again_takes_the_size_back_and_the_program_is_told_nothing() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "reconnected", &sizes);
    let mut view = open(&world, &session);
    take_the_size(&mut view, &sizes);

    drop(view);
    let mut view = open(&world, &session);
    let (cols, rows) = ASKED;
    view.send_fit(cols, rows);

    view.wait_for(|frame| frame.is_responder(true));
    let frames = frames_within(&mut view, QUIET);
    assert_size_kept(&frames, cols, rows);
    assert_eq!(reported(&sizes), [ASKED_LINE]);
}

#[test]
fn the_page_used_last_owns_the_size_and_the_other_is_told_it_is_not_the_responder() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let session = launch_size_stand_in(&world, "shared", &sizes);
    let mut first = open(&world, &session);
    let mut second = open(&world, &session);
    take_the_size(&mut first, &sizes);
    let (cols, rows) = (90, 28);

    second.send_fit(cols, rows);

    second.wait_for(|frame| frame.is_responder(true));
    second.wait_for(|frame| frame.is_size(cols, rows));
    first.wait_for(|frame| frame.is_responder(false));
    first.wait_for(|frame| frame.is_size(cols, rows));
    let second_frames = frames_within(&mut second, AT_ONCE);
    let first_frames = frames_within(&mut first, QUIET);
    assert_size_kept(&second_frames, cols, rows);
    assert_size_kept(&first_frames, cols, rows);
    assert_eq!(reported(&sizes), [ASKED_LINE, "28 90"]);
}

#[test]
fn a_configured_host_name_opens_the_terminal() {
    let world = LinkedWorld::with_env(&[("AGENT_BOARD_HOST_NAMES", "board.test")]);
    let reports = report_dir();
    let mut session = launch_screen(&world, "named", &reports.path().join("input"));
    let host = format!("board.test:{}", world.board.port);

    let mut view = ControlView::connect_as(
        world.board.port,
        &session.sid,
        &host,
        Some(&format!("http://{host}")),
    );

    view.wait_for(|frame| frame.is("responder"));
    assert_words_drawn(view.bytes());
    end_screen(&mut view, &mut session);
}

#[test]
fn messages_and_the_first_input_are_logged_and_the_input_bytes_are_not() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "logged", &report);
    let mut view = open(&world, &session);
    let text = "run the tests\nand report";

    for typed in [b"zebra".as_slice(), b"-quartz", b"-marmalade"] {
        view.send_input(typed);
    }
    view.send_message(text);
    wait_for_input_ending(&report, b"\r");
    end_screen(&mut view, &mut session);

    let [message] = world
        .board
        .wait_for_events("message", 1, PATIENCE)
        .try_into()
        .expect("one message event");
    let (message_connection, message) = without_connection(&message);
    assert_eq!(
        message,
        json!({
            "event": "message",
            "session": session.sid,
            "name": session.name,
            "remote": "127.0.0.1",
            "text": text,
        })
    );
    let [key_input] = world
        .board
        .wait_for_events("key_input", 1, PATIENCE)
        .try_into()
        .expect("one key_input event");
    let (key_input_connection, key_input) = without_connection(&key_input);
    assert_eq!(
        key_input,
        json!({
            "event": "key_input",
            "session": session.sid,
            "name": session.name,
            "remote": "127.0.0.1",
        })
    );
    assert_eq!(message_connection, key_input_connection);
    let log = fs::read_to_string(world.board.state_file("events.jsonl")).expect("the event log");
    for typed in ["zebra", "quartz", "marmalade", "7a6562", "quit"] {
        assert!(!log.contains(typed), "{typed} is in {log}");
    }
}

#[test]
fn focus_and_mouse_reports_alone_are_not_logged_as_typing_and_do_not_use_up_the_allowance() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "reports", &report);
    let mut view = open(&world, &session);
    let focus = b"\x1b[I\x1b[O";
    let mouse = b"\x1b[<0;10;5M\x1b[<0;10;5m";

    view.send_input(focus);
    view.send_input(mouse);

    wait_for_input_ending(&report, mouse);
    thread::sleep(QUIET);
    assert_eq!(world.board.events(Some("key_input")), Vec::<Value>::new());
    assert_eq!(
        fs::read(&report).expect("the program's input"),
        [focus.as_slice(), mouse].concat()
    );
    // The reports did not use up the once-a-minute allowance.
    view.send_input(b"k");
    wait_for_input_ending(&report, b"k");
    world.board.wait_for_events("key_input", 1, PATIENCE);
    end_screen(&mut view, &mut session);
    assert_eq!(world.board.events(Some("key_input")).len(), 1);
}

#[test]
fn a_key_is_logged_as_typing_with_the_number_of_its_page_connection() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "typed", &report);
    let mut view = open(&world, &session);

    view.send_input(b"k");

    wait_for_input_ending(&report, b"k");
    end_screen(&mut view, &mut session);
    let [key_input] = world
        .board
        .wait_for_events("key_input", 1, PATIENCE)
        .try_into()
        .expect("one key_input event");
    let (_, key_input) = without_connection(&key_input);
    assert_eq!(
        key_input,
        json!({
            "event": "key_input",
            "session": session.sid,
            "name": session.name,
            "remote": "127.0.0.1",
        })
    );
}

#[test]
fn reports_sent_in_one_frame_with_a_key_are_logged_as_typing() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "mixed", &report);
    let mut view = open(&world, &session);
    let mixed = b"\x1b[I\x1b[<0;10;5Mk\x1b[<0;10;5m\x1b[O";

    view.send_input(mixed);

    wait_for_input_ending(&report, mixed);
    world.board.wait_for_events("key_input", 1, PATIENCE);
    thread::sleep(QUIET);
    assert_eq!(world.board.events(Some("key_input")).len(), 1);
    end_screen(&mut view, &mut session);
}

#[test]
fn each_page_connection_of_the_same_address_has_a_number_of_its_own() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "two", &report);
    let mut first = open(&world, &session);
    let mut second = open(&world, &session);

    first.send_input(b"a");
    wait_for_input_ending(&report, b"a");
    second.send_input(b"b");
    wait_for_input_ending(&report, b"ab");

    let events = world.board.wait_for_events("key_input", 2, PATIENCE);
    let numbers: Vec<u64> = events
        .iter()
        .map(|event| without_connection(event).0)
        .collect();
    assert_eq!(numbers.len(), 2, "{events:#?}");
    assert_ne!(numbers[0], numbers[1]);
    end_screen(&mut second, &mut session);
    drop(first);
}

#[test]
fn a_message_is_logged_with_the_number_of_its_page_connection() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = launch_screen(&world, "said", &report);
    let mut view = open(&world, &session);

    view.send_message("hello");

    wait_for_input_ending(&report, b"\r");
    end_screen(&mut view, &mut session);
    let [message] = world
        .board
        .wait_for_events("message", 1, PATIENCE)
        .try_into()
        .expect("one message event");
    let (_, message) = without_connection(&message);
    assert_eq!(message["text"], "hello");
}
