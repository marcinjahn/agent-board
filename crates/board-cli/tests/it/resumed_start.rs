//! Starting an ended session again, end to end: a real board server and a real session host started
//! through the stand-in desktop, with stand-ins for Claude Code and the cage.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::pty::{
    ASKED_SESSION_ID, ControlView, PATIENCE, QUESTION, Starting, path_arg, terminal_by_name,
    wait_until, words,
};

/// Writes the board and the conversation of a session that ran in `directory` and has ended.
fn write_ended(starting: &Starting, location: &str, directory: &Path) {
    let board = &starting.board;
    let file = board.board_file(ASKED_SESSION_ID);
    fs::create_dir_all(file.parent().expect("the boards directory")).expect("the directory");
    let record = json!({
        "version": 1,
        "seq": 1,
        "session": {"title": "Work", "archived": false},
        "items": {},
        "deliveries": {},
        "link": {
            "name": "earlier",
            "programPid": 1,
            "location": location,
            "cwd": path_arg(directory),
        },
    });
    fs::write(file, record.to_string()).expect("the board file");
    let project = board.home().join(".claude/projects/-elsewhere-harbor-app");
    fs::create_dir_all(&project).expect("a project directory");
    let line = json!({
        "type": "custom-title",
        "customTitle": "Work",
        "sessionId": ASKED_SESSION_ID,
    });
    fs::write(
        project.join(format!("{ASKED_SESSION_ID}.jsonl")),
        format!("{line}\n"),
    )
    .expect("a transcript");
}

/// Starts the session again and returns the launcher's name.
fn resume(starting: &Starting) -> String {
    let path = format!("sessions/{ASKED_SESSION_ID}/resumed-start");
    let reply = starting
        .board
        .post_over_the_owners_channel(&path, &json!({}));
    reply["name"].as_str().expect("a name").to_owned()
}

fn session(starting: &Starting) -> Value {
    starting.board.page_session(ASKED_SESSION_ID)
}

/// A session started again whose program asks its question, the launcher's name and its terminal.
fn resumed_and_asking() -> (Starting, String, ControlView) {
    let starting = Starting::new(&[]);
    starting.ask_before_registering(ASKED_SESSION_ID);
    let directory = starting.directory_outside_work_roots("harbor-app");
    write_ended(&starting, "host", &directory);
    let name = resume(&starting);
    let mut view = ControlView::try_connect_path(starting.board.port, &terminal_by_name(&name))
        .expect("the terminal of the starting session opens");
    view.wait_for_bytes(QUESTION.as_bytes());
    (starting, name, view)
}

#[test]
fn the_program_is_given_the_conversation_in_the_directory_it_ran_in() {
    // The launcher ends a cage's options itself, behind all that it was given.
    for (location, program, own, end) in [
        ("host", "claude", &[][..], &[][..]),
        (
            "cage",
            "claude-cage",
            &["--mode", "auto", "--mount-cwd"],
            &["--"],
        ),
    ] {
        let arguments = [own, &["--resume", ASKED_SESSION_ID]].concat();
        let starting = Starting::new(&[]);
        starting.record(program);
        let directory = starting.directory_outside_work_roots("harbor-app");
        write_ended(&starting, location, &directory);

        let name = resume(&starting);

        let recorded = starting.recorded(program);
        assert_eq!(recorded.directory, path_arg(&directory));
        assert_eq!(recorded.arguments, words(&[&arguments[..], end].concat()));
        // The launcher alone is told which start this is, before the words for the program.
        let mut given = starting.terminal_words();
        let option = given
            .iter()
            .position(|word| word == "--resumed-start")
            .expect("the id of the resumed start");
        let told: Vec<String> = given.drain(option..option + 2).collect();
        assert_eq!(given[option], "--", "{told:?}");
        assert_eq!(
            given,
            starting.launcher_words(&format!("--{location}"), &name, &directory, &arguments)
        );
    }
}

#[test]
fn a_session_that_asks_before_it_registers_is_resuming_until_it_is_answered() {
    let (starting, name, mut view) = resumed_and_asking();

    assert_eq!(
        session(&starting)["resuming"],
        json!({"name": name, "words": "Resuming…"})
    );
    let controls = starting.board.api("GET", "session-controls", None);
    assert_eq!(
        controls["sessions"][ASKED_SESSION_ID]["whyNotResumable"],
        "resuming"
    );

    view.send_input(b"y");
    view.wait_for_bytes(b"REGISTERED");

    wait_until(
        || session(&starting)["live"] == true,
        PATIENCE,
        "the session to be live",
    );
    let session = session(&starting);
    assert_eq!(session.get("resuming"), None);
    assert_eq!(session.get("resumeFailed"), None);
}

#[test]
fn a_paused_session_is_back_on_its_board_and_told_to_carry_on() {
    const OTHER: &str = "8b1f4c07-2a6d-4e35-b9c8-5d70e3a1f264";
    for (other, sid) in [(None, ASKED_SESSION_ID), (Some(OTHER), OTHER)] {
        let starting = Starting::new(&[]);
        starting.register_resumed(other);
        let directory = starting.directory_outside_work_roots("harbor-app");
        write_ended(&starting, "host", &directory);
        let file = starting.board.board_file(ASKED_SESSION_ID);
        let mut board: Value =
            serde_json::from_slice(&fs::read(&file).expect("the board")).expect("JSON");
        board["session"]["pause"] = json!({
            "askedAt": "2025-12-15T07:00:00.000Z",
            "forced": false,
            "everTyped": true,
            "workedAgain": false,
            "pausedAt": "2025-12-15T07:01:00.000Z",
        });
        fs::write(&file, board.to_string()).expect("the board file");

        resume(&starting);

        wait_until(
            || starting.typed().contains("[[board:"),
            PATIENCE,
            "the resume message",
        );
        let typed = starting.typed();
        assert_eq!(typed.matches("Board: ").count(), 1, "{typed}");
        assert!(typed.contains("Board: resume"), "{typed}");
        let shown = starting.board.page_session(sid);
        assert_eq!(shown["live"], true);
        assert_eq!(shown["pause"]["state"], "resuming");
        let board = starting.board.api("GET", "board", None);
        assert_eq!(board["sessions"].as_array().map(Vec::len), Some(1));
    }
}

#[test]
fn a_session_that_ends_instead_of_registering_has_failed_until_the_user_ends_it() {
    let (starting, _, mut view) = resumed_and_asking();

    view.send_input(b"n");

    wait_until(
        || session(&starting).get("resumeFailed").is_some(),
        PATIENCE,
        "the start to have failed",
    );
    assert_eq!(
        session(&starting)["resumeFailed"],
        json!({
            "reason": "it ended before it registered",
            "words": "Could not be resumed: it ended before it registered",
        })
    );

    let path = format!("sessions/{ASKED_SESSION_ID}/ending");
    let reply = starting
        .board
        .post_over_the_owners_channel(&path, &json!({}));

    assert_eq!(reply, json!({"pauseEnded": true}));
    assert_eq!(session(&starting).get("resumeFailed"), None);
}
