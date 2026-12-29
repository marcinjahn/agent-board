//! The tag edge that the session host draws in the desktop viewers of a session with a session tag:
//! the launching terminal and an attached one. What a terminal shows is read off an emulator fed
//! everything the terminal was written.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::num::NonZeroU16;
use std::path::Path;

use board_core::session_tag::SessionTag;
use board_session_host::Size;
use board_session_host::protocol::{Message, Role};
use rustix::process::Signal;
use serde_json::json;

use crate::pty::{
    HookedSession, LINE_PROGRAM, Location, PATIENCE, Peer, RawClient, Running, SCREEN_DRAWN,
    Sandbox, Terminal, contains, frame_type, hooked_world, launch_args, path_arg, report_dir,
    screen_stand_in, size_stand_in, wait_for_line, wait_until,
};

const SIZE: Size = Size { cols: 80, rows: 24 };
/// A terminal 20 columns and 5 rows larger than the session.
const LARGER: Size = Size {
    cols: 100,
    rows: 29,
};
const LINE: &str = "\u{2581}";

fn launch(sandbox: &Sandbox, name: &str, script: &str, reports: &Path) -> (Terminal, Running) {
    sandbox.stand_in("claude", script);
    let terminal = Terminal::new(SIZE);
    let launcher = sandbox.start(&terminal, launch_args(name, &[path_arg(reports)]));
    (terminal, launcher)
}

/// A server's connection that does not join, which is the one that can set the session tag.
fn server(sandbox: &Sandbox, name: &str) -> Peer {
    let mut server = Peer::connect(sandbox, name, Role::Server);
    server.info();
    server
}

fn shown_after(size: Size, bytes: &[u8]) -> vt100::Parser {
    let count = |count| NonZeroU16::new(count).expect("a terminal has rows and columns");
    let mut parser = vt100::Parser::new(count(size.rows), count(size.cols), 0);
    parser.process(bytes);
    parser
}

/// Whether a terminal of `size` that was written `bytes` shows the line of `tag` across its last
/// row and nowhere else.
fn shows_line(size: Size, bytes: &[u8], tag: SessionTag) -> bool {
    let terminal = shown_after(size, bytes);
    let screen = terminal.screen();
    screen.contents().matches(LINE).count() == usize::from(size.cols)
        && (0..size.cols).all(|col| {
            screen.cell(size.rows - 1, col).is_some_and(|cell| {
                cell.contents() == LINE && cell.fgcolor() == vt100::Color::Idx(tag.colour())
            })
        })
}

fn shows_no_line(size: Size, bytes: &[u8]) -> bool {
    !shown_after(size, bytes).screen().contents().contains(LINE)
}

fn wait_for_edge(terminal: &Terminal, size: Size, tag: SessionTag) {
    wait_until(
        || shows_line(size, &terminal.output(), tag),
        PATIENCE,
        "the tag edge",
    );
}

/// Whether a terminal of `size` that was written `bytes` is on its main screen and scrolls all its
/// rows.
fn scrolls_whole(size: Size, bytes: &[u8]) -> bool {
    let mut terminal = shown_after(size, bytes);
    if terminal.screen().alternate_screen() {
        return false;
    }
    terminal.process(format!("\x1b[Htop\x1b[{};1H\x1b[Kbottom\n", size.rows).as_bytes());
    let mut rows = terminal.screen().rows(0, size.cols);
    rows.next().is_some_and(|first| !first.starts_with("top"))
        && rows
            .nth(usize::from(size.rows) - 3)
            .is_some_and(|above_last| above_last == "bottom")
}

#[test]
fn every_desktop_terminal_shows_the_line_in_its_own_last_row_and_the_program_has_the_rows_above() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let sizes = reports.path().join("sizes");
    let (launching, _launcher) = launch(&sandbox, "edged", &size_stand_in(&sizes), reports.path());
    launching.wait_for(b"READY");
    let attached = Terminal::new(LARGER);
    let _attach = sandbox.attach(&attached, "edged");
    let mut server = server(&sandbox, "edged");

    for tag in [SessionTag::Teal, SessionTag::Pink] {
        server.send(Message::SessionTag { tag: Some(tag) });

        wait_for_edge(&launching, SIZE, tag);
        wait_for_edge(&attached, LARGER, tag);
        wait_for_line(&sizes, "23 80");
    }

    let late = Terminal::new(LARGER);
    let _late_attach = sandbox.attach(&late, "edged");
    wait_for_edge(&late, LARGER, SessionTag::Pink);

    let resized = Size { cols: 90, rows: 20 };
    let shown = launching.output().len();
    launching.set_size(resized);
    wait_for_line(&sizes, "19 90");
    wait_until(
        || shows_line(resized, &launching.output()[shown..], SessionTag::Pink),
        PATIENCE,
        "the tag edge in the new last row",
    );

    server.send(Message::SessionTag { tag: None });

    wait_for_line(&sizes, "20 90");
    wait_until(
        || shows_no_line(resized, &launching.output()[shown..]),
        PATIENCE,
        "the launching terminal without the tag edge",
    );
    for terminal in [&attached, &late] {
        wait_until(
            || shows_no_line(LARGER, &terminal.output()),
            PATIENCE,
            "the attached terminal without the tag edge",
        );
    }
}

#[test]
fn only_a_server_that_does_not_view_sets_the_tag_and_an_unknown_word_is_none() {
    let sandbox = Sandbox::new();
    let reports = report_dir();
    let (launching, _launcher) = launch(&sandbox, "worded", LINE_PROGRAM, reports.path());
    launching.wait_for(b"READY");

    for (role, line) in [(Role::Server, "page"), (Role::DesktopViewer, "window")] {
        let mut viewer = Peer::connect(&sandbox, "worded", role);
        viewer.info();
        if role == Role::Server {
            viewer.join();
        }
        viewer.send(Message::SessionTag {
            tag: Some(SessionTag::Sky),
        });
        viewer.send_input(format!("{line}\r").as_bytes());

        let shown = launching.wait_for(format!("heard:{line}").as_bytes());
        assert!(shows_no_line(SIZE, &shown), "set by {role:?}");
    }

    let mut server = RawClient::connect(&sandbox, "worded");
    server.write_hello(&[1], "server");
    server.read_frame_of_type(frame_type::SESSION_INFO);
    server.write_frame(frame_type::SESSION_TAG, br#"{"tag":"teal"}"#);
    wait_for_edge(&launching, SIZE, SessionTag::Teal);
    server.write_frame(frame_type::SESSION_TAG, br#"{"tag":"maroon"}"#);
    wait_until(
        || shows_no_line(SIZE, &launching.output()),
        PATIENCE,
        "the launching terminal without the tag edge",
    );
}

#[test]
fn a_tag_set_on_the_board_brings_the_line_and_it_is_back_when_the_session_is_started_again() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "tagged", Location::Host);
    session.start();
    let sid = session.sid.clone();
    let press = |tag: Option<SessionTag>| {
        let body = json!({"tag": tag.map(SessionTag::word)});
        world
            .board
            .api("POST", &format!("sessions/{sid}/tag"), Some(&body));
    };
    let attached = Terminal::new(LARGER);
    let _attach = world.sandbox.attach(&attached, "tagged");

    press(Some(SessionTag::Teal));
    wait_for_edge(&session.terminal, SIZE, SessionTag::Teal);
    wait_for_edge(&attached, LARGER, SessionTag::Teal);

    press(None);
    for (terminal, size) in [(&session.terminal, SIZE), (&attached, LARGER)] {
        wait_until(
            || shows_no_line(size, &terminal.output()),
            PATIENCE,
            "the terminal without the tag edge",
        );
    }

    press(Some(SessionTag::Pink));
    wait_for_edge(&session.terminal, SIZE, SessionTag::Pink);
    session.quit();
    let again = HookedSession::launch_with(
        &world,
        "tagged",
        Location::Host,
        &["--resume", sid.as_str()],
    );
    again.start();

    wait_for_edge(&again.terminal, SIZE, SessionTag::Pink);
}

/// What ends the time of both desktop terminals in the session.
#[derive(Debug, Clone, Copy)]
enum End {
    Program,
    SignalToTheSessionHost,
    Detach,
}

#[test]
fn a_desktop_terminal_that_leaves_is_given_its_last_row_back() {
    let reports = report_dir();
    let screen = screen_stand_in(&reports.path().join("typed"));
    for (script, ready) in [(LINE_PROGRAM, "READY"), (screen.as_str(), SCREEN_DRAWN)] {
        for end in [End::Program, End::SignalToTheSessionHost, End::Detach] {
            let sandbox = Sandbox::new();
            let (launching, mut launcher) = launch(&sandbox, "left", script, reports.path());
            launching.wait_for(ready.as_bytes());
            let attached = Terminal::new(LARGER);
            let mut attach = sandbox.attach(&attached, "left");
            let mut server = server(&sandbox, "left");
            server.send(Message::SessionTag {
                tag: Some(SessionTag::Lime),
            });
            wait_for_edge(&launching, SIZE, SessionTag::Lime);
            wait_for_edge(&attached, LARGER, SessionTag::Lime);

            match end {
                End::Program => launching.write(b"quit\r"),
                End::SignalToTheSessionHost => launcher.signal(Signal::TERM),
                End::Detach => {
                    let mut control = Peer::connect(&sandbox, "left", Role::Detach);
                    control.info();
                    control.send(Message::Detach);
                    control.wait_for(
                        |message| matches!(message, Message::Detached { .. }),
                        PATIENCE,
                    );
                }
            }

            attach.wait();
            if !matches!(end, End::Detach) {
                launcher.wait();
            }
            for (terminal, size) in [(&launching, SIZE), (&attached, LARGER)] {
                wait_until(
                    || {
                        let shown = terminal.output();
                        shows_no_line(size, &shown) && scrolls_whole(size, &shown)
                    },
                    PATIENCE,
                    &format!("the whole terminal back after {end:?}, {ready}"),
                );
            }
        }
    }
}

#[test]
fn an_attached_terminal_ended_by_a_signal_has_its_scroll_region_reset() {
    let reports = report_dir();
    let screen = screen_stand_in(&reports.path().join("typed"));
    for (script, ready) in [(LINE_PROGRAM, "READY"), (screen.as_str(), SCREEN_DRAWN)] {
        let sandbox = Sandbox::new();
        let (launching, _launcher) = launch(&sandbox, "ended", script, reports.path());
        launching.wait_for(ready.as_bytes());
        let attached = Terminal::new(LARGER);
        let mut attach = sandbox.attach(&attached, "ended");
        let mut server = server(&sandbox, "ended");
        server.send(Message::SessionTag {
            tag: Some(SessionTag::Purple),
        });
        wait_for_edge(&attached, LARGER, SessionTag::Purple);
        assert!(
            !scrolls_whole(LARGER, &attached.output()),
            "the row is held"
        );

        let shown = attached.output().len();
        attach.signal(Signal::TERM);

        assert_eq!(attach.wait().code(), Some(143));
        wait_until(
            || contains(&attached.output()[shown..], b"\x1b[r"),
            PATIENCE,
            &format!("the scroll region to be reset, {ready}"),
        );
        // The emulator has a scroll region for each screen, and only the one of the screen the
        // terminal leaves is reset.
        if ready != SCREEN_DRAWN {
            assert!(scrolls_whole(LARGER, &attached.output()));
        }
        wait_for_edge(&launching, SIZE, SessionTag::Purple);
    }
}
