//! What the viewers on a connection are sent while the session has a session tag, and that nothing
//! changes for them while it has none. A viewer's terminal is an emulator fed what the viewer's
//! queue was given.

use std::num::NonZeroU16;

use super::*;

mod fixture;

const LARGER: Size = Size {
    cols: 100,
    rows: 30,
};
const LINE: &str = "\u{2581}";

/// A viewer whose queue the test reads in place of a writer.
struct Viewer {
    id: ViewerId,
    queue: ViewerQueue,
    log: Vec<Message>,
}

impl Viewer {
    async fn connect(stage: &mut Stage<'_>, role: Served, queue: ViewerQueue) -> Self {
        let (reply, id) = oneshot::channel();
        stage
            .request(Request::Open(Opening {
                role,
                peer_pid: None,
                queue: queue.clone(),
                writer: tokio::spawn(async {}),
                reply,
            }))
            .await;
        Self {
            id: id.await.unwrap(),
            queue,
            log: Vec::new(),
        }
    }

    async fn desktop(stage: &mut Stage<'_>, size: Size) -> Self {
        let viewer = Self::connect(stage, Served::DesktopViewer, ViewerQueue::new()).await;
        viewer.resize(stage, size).await;
        viewer
    }

    async fn browser(stage: &mut Stage<'_>) -> Self {
        let viewer = Self::connect(stage, Served::Server, ViewerQueue::new()).await;
        stage.request(Request::Join { id: viewer.id }).await;
        viewer
    }

    async fn resize(&self, stage: &mut Stage<'_>, size: Size) {
        stage
            .request(Request::ViewerSize { id: self.id, size })
            .await;
    }

    /// Everything queued since the last call, which is added to the log too.
    async fn sent(&mut self) -> Vec<Message> {
        let mut sent = Vec::new();
        loop {
            let message = tokio::select! {
                biased;
                message = self.queue.pop() => message,
                () = future::ready(()) => None,
            };
            let Some(message) = message else {
                break;
            };
            sent.push(message);
        }
        self.log.extend_from_slice(&sent);
        sent
    }

    /// What the viewer's terminal of `size` shows. Its own reset at `Resync` makes it a fresh one.
    async fn terminal(&mut self, size: Size) -> vt100::Parser {
        self.sent().await;
        let mut parser = emulator(size);
        for message in &self.log {
            match message {
                Message::Output(bytes) | Message::Snapshot(bytes) => parser.process(bytes),
                Message::Resync => parser = emulator(size),
                _ => {}
            }
        }
        parser
    }
}

fn emulator(size: Size) -> vt100::Parser {
    vt100::Parser::new(
        NonZeroU16::new(size.rows).unwrap(),
        NonZeroU16::new(size.cols).unwrap(),
        0,
    )
}

async fn tag(stage: &mut Stage<'_>, tag: Option<SessionTag>) {
    stage.request(Request::Tag { tag }).await;
}

fn print(stage: &mut Stage<'_>, output: impl AsRef<[u8]>) {
    stage.session.relay_output(output.as_ref(), None);
}

/// Prints as [`print`] does, for the launching terminal too, which takes output only in room held
/// for it.
async fn print_to_launching(stage: &mut Stage<'_>, output: &str) {
    let room = stage.session.viewers.output_room().unwrap();
    let room = timeout(PATIENCE, room).await.unwrap().unwrap();
    stage.session.relay_output(output.as_bytes(), Some(room));
}

/// Writes every cell of the session's screen, with the colour changing from row to row. The cursor
/// ends inside a row: a line that is due waits while the cursor waits to wrap.
fn fill_screen(stage: &mut Stage<'_>, letter: char) {
    let size = stage.session.size;
    let text = letter.to_string().repeat(usize::from(size.cols) - 3);
    let rows = (1..=size.rows)
        .map(|row| format!("\x1b[{row};1H\x1b[3{}m{row:03}{text}", row % 8))
        .collect::<Vec<_>>()
        .concat();
    print(stage, rows + "\x1b[5;6H");
}

fn assert_same_screen(actual: &vt100::Screen, expected: &vt100::Screen) {
    assert_eq!(actual.size(), expected.size());
    let (rows, cols) = expected.size();
    for row in 0..rows.get() {
        for col in 0..cols.get() {
            assert_eq!(
                actual.cell(row, col),
                expected.cell(row, col),
                "row {row}, column {col} of\n{}\nand\n{}",
                actual.contents(),
                expected.contents()
            );
        }
    }
    assert_eq!(actual.cursor_position(), expected.cursor_position());
    assert_eq!(actual.alternate_screen(), expected.alternate_screen());
}

/// Asserts that the last row of `screen` is the line in the colour of `tag`, and no other row holds
/// any of it.
fn assert_line(screen: &vt100::Screen, tag: SessionTag) {
    let (rows, cols) = screen.size();
    let last = rows.get() - 1;
    for col in 0..cols.get() {
        let cell = screen.cell(last, col).unwrap();
        assert_eq!(cell.contents(), LINE, "{}", screen.contents());
        assert_eq!(cell.fgcolor(), vt100::Color::Idx(tag.colour()));
    }
    assert_eq!(
        screen.contents().matches(LINE).count(),
        usize::from(cols.get()),
        "{}",
        screen.contents()
    );
}

/// Asserts that the top left of `screen` is the session's own screen.
fn assert_shows_session(screen: &vt100::Screen, stage: &Stage<'_>) {
    let size = stage.session.size;
    let mut session = emulator(size);
    session.process(&stage.session.catch_up());
    for row in 0..size.rows {
        for col in 0..size.cols {
            assert_eq!(
                screen.cell(row, col),
                session.screen().cell(row, col),
                "row {row}, column {col} of\n{}",
                screen.contents()
            );
        }
    }
    assert_eq!(
        screen.cursor_position(),
        session.screen().cursor_position(),
        "the cursor"
    );
}

/// Asserts that `viewer`, of `size`, shows what a viewer that joins now is shown.
async fn assert_as_if_just_joined(stage: &mut Stage<'_>, viewer: &mut Viewer, size: Size) {
    let mut joined = Viewer::desktop(stage, size).await;
    assert_same_screen(
        viewer.terminal(size).await.screen(),
        joined.terminal(size).await.screen(),
    );
    stage.request(Request::Closed { id: joined.id }).await;
}

#[tokio::test]
async fn a_desktop_viewer_shows_the_line_and_the_session_above_it() {
    for screen in ["", "\x1b[?1049h"] {
        let launching = Terminal::open();
        let mut stage = stage(&launching, false);
        print(&mut stage, screen);
        tag(&mut stage, Some(SessionTag::Teal)).await;
        let mut equal = Viewer::desktop(&mut stage, SIZE).await;
        let mut larger = Viewer::desktop(&mut stage, LARGER).await;

        fill_screen(&mut stage, 'a');
        print(&mut stage, "\x1b[2J\x1b[r\x1b[23;1Hlast\x1b[3;4H");
        for (viewer, size) in [(&mut equal, SIZE), (&mut larger, LARGER)] {
            let terminal = viewer.terminal(size).await;
            assert_line(terminal.screen(), SessionTag::Teal);
            assert_shows_session(terminal.screen(), &stage);
        }

        // Only a terminal with no rows to spare scrolls where the session does.
        print(&mut stage, "\x1b[99;1Hlast\r\nnext\x1b[3;4H");
        let terminal = equal.terminal(SIZE).await;
        assert_line(terminal.screen(), SessionTag::Teal);
        assert_shows_session(terminal.screen(), &stage);
    }
}

/// How the launching terminal stops being a viewer.
#[derive(Debug, Clone, Copy)]
enum WayOut {
    HangUp,
    LetGo,
    ProgramExit,
    Signal,
}

impl WayOut {
    const ALL: [Self; 4] = [Self::HangUp, Self::LetGo, Self::ProgramExit, Self::Signal];

    /// Takes the way, and returns what the launching terminal is written last on it.
    async fn take(self, stage: &mut Stage<'_>) -> Vec<u8> {
        let reset = stage.session.snapshotter.ledger().reset();
        match self {
            Self::HangUp => stage.session.hang_up().await,
            Self::LetGo => {
                let id = stage.connect_as(Served::Detach).await;
                stage.request(Request::Detach { id }).await;
                // Writes nothing more to the terminal, but waits until the farewell is written.
                stage.session.shut_down(&Ending::Exited(3)).await;
                return farewell(&reset, &"api".parse().unwrap());
            }
            Self::ProgramExit => stage.session.shut_down(&Ending::Exited(3)).await,
            Self::Signal => stage.session.shut_down(&Ending::Signalled(143)).await,
        }
        reset
    }
}

/// Everything the session wrote to its launching terminal.
fn written_to(launching: &Terminal) -> Vec<u8> {
    const END: &[u8] = b"<end>";
    rustix::io::write(&launching.slave, END).unwrap();
    let mut written = Vec::new();
    let mut buffer = [0; 4096];
    while !written.ends_with(END) {
        let read = rustix::io::read(launching.pty.master(), &mut buffer).unwrap();
        written.extend_from_slice(&buffer[..read]);
    }
    written.truncate(written.len() - END.len());
    written
}

/// Asserts that `terminal` is on its main screen, shows no line and scrolls as a whole.
fn assert_given_back(mut terminal: vt100::Parser) {
    let screen = terminal.screen();
    assert!(!screen.alternate_screen());
    assert!(!screen.contents().contains(LINE), "{}", screen.contents());
    let rows = screen.size().0;
    terminal.process(format!("\x1b[Htop\x1b[{rows};1Hbottom\n").as_bytes());
    let above_last = usize::from(rows.get()) - 2;
    let contents = terminal.screen().contents();
    assert!(!contents.contains("top"), "{contents}");
    assert_eq!(contents.lines().nth(above_last), Some("bottom"));
}

#[tokio::test]
async fn the_launching_terminal_gets_its_held_row_back_before_what_it_is_always_written() {
    for screen in ["", "\x1b[?1049h"] {
        for way in WayOut::ALL {
            let launching = Terminal::open();
            let mut stage = stage(&launching, false);
            print_to_launching(&mut stage, screen).await;
            tag(&mut stage, Some(SessionTag::Teal)).await;
            print_to_launching(&mut stage, "\x1b[?2004hone\r\ntwo").await;

            let last = way.take(&mut stage).await;

            let written = written_to(&launching);
            let before = written.strip_suffix(last.as_slice()).unwrap();
            let leaving = before
                .windows(3)
                .rposition(|bytes| bytes == b"\x1b[r")
                .unwrap_or_else(|| panic!("{way:?}: {}", before.escape_ascii()));
            let line = before
                .windows(LINE.len())
                .rposition(|bytes| bytes == LINE.as_bytes())
                .unwrap();
            assert!(line < leaving, "{way:?}: {}", before.escape_ascii());
            let mut terminal = emulator(SIZE);
            terminal.process(before);
            assert_given_back(terminal);
        }
    }
}

#[tokio::test]
async fn the_launching_terminal_of_an_untagged_session_is_written_the_programs_bytes() {
    let output = "one\x1b[2J\x1b[5;24r two\r\n\x1b[r\x1b[J\x1b[?2004h\x1b[?1049h\x1b[?6hthree\x1b[6n\
        \x1b[24;1H\n\n\x1b[2;9r";
    for way in WayOut::ALL {
        let launching = Terminal::open();
        let mut stage = stage(&launching, false);
        print_to_launching(&mut stage, output).await;
        tag(&mut stage, None).await;

        let last = way.take(&mut stage).await;

        assert_eq!(
            written_to(&launching).escape_ascii().to_string(),
            [output.as_bytes(), &last]
                .concat()
                .escape_ascii()
                .to_string(),
            "{way:?}"
        );
    }
}

#[tokio::test]
async fn a_browser_viewer_is_sent_what_an_untagged_session_of_the_size_sends() {
    let mut logs = Vec::new();
    for tagged in [true, false] {
        let launching = Terminal::open();
        let mut stage = stage(&launching, false);
        if tagged {
            tag(&mut stage, Some(SessionTag::Pink)).await;
        } else {
            let size = Size { rows: 23, ..SIZE };
            stage.session.viewers.set_launching_size(size);
            stage
                .session
                .on_viewer_size(LAUNCHING, ViewerKind::Desktop, size)
                .unwrap();
        }
        let mut browser = Viewer::browser(&mut stage).await;

        fill_screen(&mut stage, 'b');
        print(&mut stage, "\x1b[r\x1b[2J\x1b[?1049hother\x1b[6n");
        if tagged {
            tag(&mut stage, Some(SessionTag::Lime)).await;
        }
        let size = Size { cols: 46, rows: 30 };
        let id = browser.id;
        stage.request(Request::TakeSize { id, size }).await;
        assert_eq!(stage.info().size, size, "the page's size counts whole");
        print(&mut stage, "\x1b[r\x1b[2Jafter\x1b[6n");
        logs.push(browser.sent().await);
    }

    assert_eq!(logs[0], logs[1]);
}

#[tokio::test]
async fn a_tag_set_changed_and_removed_shows_as_to_a_viewer_that_just_joined() {
    for screen in ["", "\x1b[?1049h"] {
        for size in [SIZE, LARGER] {
            let launching = Terminal::open();
            let mut stage = stage(&launching, false);
            let mut viewer = Viewer::desktop(&mut stage, size).await;
            print(&mut stage, screen);
            fill_screen(&mut stage, 'c');

            tag(&mut stage, Some(SessionTag::Sky)).await;
            assert_eq!(stage.info().size, Size { rows: 23, ..SIZE });
            assert_line(viewer.terminal(size).await.screen(), SessionTag::Sky);
            assert_as_if_just_joined(&mut stage, &mut viewer, size).await;

            fill_screen(&mut stage, 'd');
            viewer.sent().await;
            tag(&mut stage, Some(SessionTag::Purple)).await;
            let recoloured = viewer.sent().await;
            assert!(
                matches!(recoloured.as_slice(), [Message::Output(_)]),
                "{recoloured:?}"
            );
            assert_line(viewer.terminal(size).await.screen(), SessionTag::Purple);
            assert_as_if_just_joined(&mut stage, &mut viewer, size).await;

            tag(&mut stage, None).await;
            assert_eq!(stage.info().size, SIZE);
            let terminal = viewer.terminal(size).await;
            assert!(!terminal.screen().contents().contains(LINE));
            assert_as_if_just_joined(&mut stage, &mut viewer, size).await;
        }
    }
}

#[tokio::test]
async fn two_changes_right_after_each_other_end_with_the_later_one() {
    let (sky, pink) = (Some(SessionTag::Sky), Some(SessionTag::Pink));
    for (first, second) in [(sky, pink), (sky, None), (None, pink)] {
        for before in [None, Some(SessionTag::Lime)] {
            let launching = Terminal::open();
            let mut stage = stage(&launching, false);
            tag(&mut stage, before).await;
            let mut viewer = Viewer::desktop(&mut stage, SIZE).await;
            fill_screen(&mut stage, 'e');

            tag(&mut stage, first).await;
            tag(&mut stage, second).await;

            let terminal = viewer.terminal(SIZE).await;
            match second {
                Some(tag) => assert_line(terminal.screen(), tag),
                None => assert!(!terminal.screen().contents().contains(LINE)),
            }
            assert_as_if_just_joined(&mut stage, &mut viewer, SIZE).await;
        }
    }
}

#[tokio::test]
async fn a_new_size_puts_the_line_in_the_new_last_row() {
    let launching = Terminal::open();
    let mut stage = stage(&launching, false);
    tag(&mut stage, Some(SessionTag::Sky)).await;
    let mut viewer = Viewer::desktop(&mut stage, LARGER).await;
    fill_screen(&mut stage, 'f');

    for size in [Size { cols: 90, rows: 40 }, Size { cols: 80, rows: 24 }] {
        viewer.resize(&mut stage, size).await;
        assert_eq!(stage.info().size, Size { rows: 23, ..SIZE });
        assert_line(viewer.terminal(size).await.screen(), SessionTag::Sky);
        assert_as_if_just_joined(&mut stage, &mut viewer, size).await;
    }

    // From here on the viewer owns the size, which it gives without its held row.
    let id = viewer.id;
    let bytes = b"x".to_vec();
    stage.request(Request::Input { id, bytes }).await;
    for size in [LARGER, Size { cols: 70, rows: 20 }] {
        viewer.resize(&mut stage, size).await;
        let counted = Size {
            rows: size.rows - 1,
            ..size
        };
        assert_eq!(stage.info().size, counted);
        let terminal = viewer.terminal(size).await;
        assert_line(terminal.screen(), SessionTag::Sky);
        assert_shows_session(terminal.screen(), &stage);
    }
}

#[tokio::test]
async fn a_viewer_is_drawn_anew_after_a_new_size_that_changes_nothing() {
    let launching = Terminal::open();
    let mut stage = stage(&launching, false);
    tag(&mut stage, Some(SessionTag::Sky)).await;
    let mut viewer = Viewer::desktop(&mut stage, SIZE).await;
    viewer.sent().await;

    viewer.resize(&mut stage, SIZE).await;

    assert_eq!(viewer.sent().await.first(), Some(&Message::Resync));
}

#[tokio::test]
async fn a_viewer_that_lost_its_place_gets_the_line_back() {
    let launching = Terminal::open();
    let mut stage = stage(&launching, false);
    tag(&mut stage, Some(SessionTag::Lime)).await;
    let queue = ViewerQueue::with_budget(64 * 1024);
    let mut viewer = Viewer::connect(&mut stage, Served::DesktopViewer, queue).await;
    viewer.resize(&mut stage, SIZE).await;
    viewer.sent().await;

    for _ in 0..100 {
        fill_screen(&mut stage, 'g');
    }

    let sent = viewer.sent().await;
    assert!(
        sent.contains(&Message::Resync),
        "the queue never overflowed"
    );
    assert_line(viewer.terminal(SIZE).await.screen(), SessionTag::Lime);
    assert_as_if_just_joined(&mut stage, &mut viewer, SIZE).await;
}

#[tokio::test]
async fn a_viewer_too_small_with_its_held_row_is_shown_the_notice_above_the_line() {
    for size in [Size { rows: 23, ..SIZE }, Size { cols: 60, rows: 20 }] {
        let launching = Terminal::open();
        let mut stage = stage(&launching, false);
        fill_screen(&mut stage, 'h');
        let mut viewer = Viewer::desktop(&mut stage, size).await;

        tag(&mut stage, Some(SessionTag::Pink)).await;

        let terminal = viewer.terminal(size).await;
        assert_line(terminal.screen(), SessionTag::Pink);
        let words = format!("this terminal is {}x{},", size.cols, size.rows);
        let shown = terminal.screen().contents();
        assert!(shown.contains(&words), "{shown}");
        assert_as_if_just_joined(&mut stage, &mut viewer, size).await;

        viewer.sent().await;
        print(&mut stage, "not shown");
        assert_eq!(viewer.sent().await, []);

        viewer.resize(&mut stage, SIZE).await;
        let terminal = viewer.terminal(SIZE).await;
        assert_line(terminal.screen(), SessionTag::Pink);
        assert_shows_session(terminal.screen(), &stage);
    }
}

#[tokio::test]
async fn a_viewer_of_three_rows_shows_no_line_and_counts_whole() {
    let size = Size { cols: 80, rows: 3 };
    let launching = Terminal::open();
    let mut stage = stage(&launching, false);
    tag(&mut stage, Some(SessionTag::Sky)).await;
    let mut viewer = Viewer::desktop(&mut stage, size).await;

    let id = viewer.id;
    let bytes = b"x".to_vec();
    stage.request(Request::Input { id, bytes }).await;
    viewer.sent().await;
    let output = "\x1b[2J\x1b[r\x1b[9;1Hlast";
    print(&mut stage, output);

    assert_eq!(stage.info().size, size);
    assert_eq!(
        viewer.sent().await,
        [Message::Output(output.as_bytes().to_vec())]
    );
    let terminal = viewer.terminal(size).await;
    assert!(!terminal.screen().contents().contains(LINE));
}

#[tokio::test]
async fn an_attached_terminal_gets_its_held_row_back_before_it_is_let_go() {
    for screen in ["", "\x1b[?1049h"] {
        for (last, ending) in [
            (Some(Message::Detached { desktop_viewers: 2 }), None),
            (
                Some(Message::Exit { exit_code: 3 }),
                Some(Ending::Exited(3)),
            ),
            (None, Some(Ending::Signalled(143))),
        ] {
            // With no room left in the queue, the leaving bytes replace what is queued.
            for budget in [4 * 1024 * 1024, 32 * 1024] {
                let launching = Terminal::open();
                let mut stage = stage(&launching, false);
                print(&mut stage, screen);
                tag(&mut stage, Some(SessionTag::Teal)).await;
                let queue = ViewerQueue::with_budget(budget);
                let mut viewer = Viewer::connect(&mut stage, Served::DesktopViewer, queue).await;
                viewer.resize(&mut stage, SIZE).await;
                fill_screen(&mut stage, 'i');
                viewer.sent().await;

                if let Some(ending) = &ending {
                    stage.session.shut_down(ending).await;
                } else {
                    let id = stage.connect_as(Served::Detach).await;
                    stage.request(Request::Detach { id }).await;
                }

                let sent = viewer.sent().await;
                let leaving = match (sent.as_slice(), &last) {
                    ([Message::Output(leaving), message], Some(last)) if message == last => leaving,
                    ([Message::Output(leaving)], None) => leaving,
                    _ => panic!("{last:?} after {sent:?}"),
                };
                assert!(
                    leaving.windows(3).any(|bytes| bytes == b"\x1b[r"),
                    "{}",
                    leaving.escape_ascii()
                );
                assert_given_back(viewer.terminal(SIZE).await);
            }
        }
    }
}

#[tokio::test]
async fn the_leaving_bytes_replace_a_backlog_that_leaves_no_room_for_them() {
    let launching = Terminal::open();
    let mut stage = stage(&launching, false);
    tag(&mut stage, Some(SessionTag::Teal)).await;
    let queue = ViewerQueue::with_budget(16 * 1024);
    let mut viewer = Viewer::connect(&mut stage, Served::DesktopViewer, queue.clone()).await;
    viewer.resize(&mut stage, SIZE).await;
    viewer.sent().await;
    let filler = vec![b'x'; 16 * 1024 - 1];
    queue.push(Message::Output(filler));

    stage.session.shut_down(&Ending::Signalled(143)).await;

    let sent = viewer.sent().await;
    let [Message::Output(leaving)] = sent.as_slice() else {
        panic!("{} messages", sent.len());
    };
    assert!(leaving.windows(3).any(|bytes| bytes == b"\x1b[r"));
}

#[tokio::test]
async fn an_untagged_session_sends_every_viewer_the_bytes_it_always_did() {
    // `tagged_before` leaves the session as one that never had a tag.
    for tagged_before in [false, true] {
        let launching = Terminal::open();
        let mut stage = stage(&launching, false);
        if tagged_before {
            tag(&mut stage, Some(SessionTag::Sky)).await;
        }
        tag(&mut stage, None).await;
        let start = stage.session.catch_up();
        let mut desktop = Viewer::connect(
            &mut stage,
            Served::DesktopViewer,
            ViewerQueue::with_budget(1024 * 1024),
        )
        .await;
        let mut browser = Viewer::browser(&mut stage).await;
        desktop.resize(&mut stage, LARGER).await;

        print(&mut stage, "one\x1b[2J\x1b[5;24r two\r\n\x1b[r\x1b[J\x1b[3");
        print(
            &mut stage,
            "1m\x1b[?1049h\x1b[?6hthree\x1b[6n\x1b[24;1H\n\n",
        );
        tag(&mut stage, None).await;
        let small = Size { cols: 60, rows: 20 };
        desktop.resize(&mut stage, small).await;
        print(&mut stage, "four\x1bc");
        desktop.resize(&mut stage, LARGER).await;
        let screen = stage.session.catch_up();
        let id = stage.connect_as(Served::Detach).await;
        stage.request(Request::Detach { id }).await;

        let output = |text: &str| Message::Output(text.as_bytes().to_vec());
        let shown = [
            Message::Size(SIZE),
            Message::Snapshot(start),
            Message::Responder { responder: false },
            output("one\x1b[2J\x1b[5;24r two\r\n\x1b[r\x1b[J"),
            output("\x1b[31m\x1b[?1049h\x1b[?6hthree\x1b[24;1H\n\n"),
        ];
        let notice = sizing::notice(small, SIZE, &"api".parse().unwrap());
        let desktop_only = [
            Message::Output(notice),
            Message::Resync,
            Message::Snapshot(screen),
            Message::Detached { desktop_viewers: 2 },
        ];
        assert_eq!(
            desktop.sent().await[1..],
            [&shown[..], &desktop_only].concat()
        );
        assert_eq!(
            browser.sent().await[1..],
            [&shown[..], &[output("four\x1bc")]].concat()
        );
    }
}
