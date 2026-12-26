//! An image on its way into a session, end to end: a real board server takes it, real session hosts
//! run stand-in programs, and a client of the terminal WebSocket pastes its path as the page does.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::thread;

use crate::common;
use crate::pty::{
    ControlView, LINE_PROGRAM, LINE_PROGRAM_EXIT, LinkedSession, LinkedWorld, PATIENCE,
    SCREEN_DRAWN, path_arg, report_dir, screen_stand_in, wait_until,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tempfile::TempDir;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// An image of the session `name`'s own, which holds every byte value.
fn picture(name: &str) -> Vec<u8> {
    let mut image = PNG_SIGNATURE.to_vec();
    image.extend_from_slice(name.as_bytes());
    image.extend(0..=u8::MAX);
    image
}

fn images_path(sid: &str) -> String {
    format!("/api/sessions/{sid}/images")
}

fn body_with(image: &[u8]) -> Value {
    json!({"data": STANDARD.encode(image)})
}

fn upload(world: &LinkedWorld, session: &LinkedSession, image: &[u8]) -> (u16, Value) {
    world
        .board
        .http("POST", &images_path(&session.sid), Some(&body_with(image)))
        .expect("the board answers an upload")
}

/// The path the board answers for an image it takes.
fn taken(world: &LinkedWorld, session: &LinkedSession, image: &[u8]) -> PathBuf {
    let (status, reply) = upload(world, session, image);
    assert_eq!(status, 200, "{reply}");
    path_of(&reply)
}

fn path_of(reply: &Value) -> PathBuf {
    reply["path"].as_str().expect("the image's path").into()
}

/// The directory of the images taken for `session`.
fn images_of(world: &LinkedWorld, session: &LinkedSession) -> PathBuf {
    world.board.state_file("images").join(&session.name)
}

fn assert_stored(world: &LinkedWorld, session: &LinkedSession, path: &Path, image: &[u8]) {
    assert_eq!(
        path.parent(),
        Some(images_of(world, session).as_path()),
        "{}",
        path.display()
    );
    assert_eq!(fs::read(path).expect("the stored image"), image);
}

/// A session on the host whose program waits for lines, and the directory it records them in.
fn launch_waiting(world: &LinkedWorld, name: &str) -> (LinkedSession, TempDir) {
    let reports = report_dir();
    let session = world.launch(name, LINE_PROGRAM, &[path_arg(reports.path())]);
    session.terminal.wait_for(b"READY");
    (session, reports)
}

fn end(session: &mut LinkedSession) {
    session.terminal.write(b"quit\r");
    assert_eq!(
        session.launcher.wait().code(),
        Some(LINE_PROGRAM_EXIT.into())
    );
}

#[test]
fn an_uploaded_image_is_stored_in_the_state_directory_as_it_was_sent() {
    let world = LinkedWorld::new();
    let (session, _reports) = launch_waiting(&world, "uploaded");
    let image = picture("uploaded");

    let (status, reply) = upload(&world, &session, &image);

    assert_eq!(status, 200, "{reply}");
    let path = path_of(&reply);
    assert_eq!(
        reply,
        json!({"path": path, "type": "image/png", "bytes": image.len()})
    );
    assert_stored(&world, &session, &path, &image);
}

#[test]
fn a_pasted_path_reaches_the_program_as_those_bytes_and_a_message_follows_it() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let mut session = world.launch("pasted", &screen_stand_in(&report), &[]);
    session.terminal.wait_for(SCREEN_DRAWN.as_bytes());
    let path = taken(&world, &session, &picture("pasted"));
    let paste = format!("\x1b[200~{}\x1b[201~", path.display());
    let mut view = ControlView::connect(world.board.port, &session.sid);
    view.wait_for(|frame| frame.is("responder"));

    view.send_input(paste.as_bytes());
    view.send_message("what is in it?");

    let expected = format!("{paste}\x1b[200~what is in it?\x1b[201~\r");
    wait_until(
        || fs::read(&report).is_ok_and(|input| input.ends_with(b"\r")),
        PATIENCE,
        "the program to be sent the message",
    );
    view.send_input(b"quit");
    assert_eq!(session.launcher.wait().code(), Some(0));
    assert_eq!(
        fs::read(&report).expect("the program's input"),
        [expected.as_bytes(), b"quit"].concat()
    );
}

#[test]
fn a_cage_session_is_refused_an_image_when_the_cage_cannot_read_the_state_directory() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let session = world.launch_in_cage("shut-out", LINE_PROGRAM, &[path_arg(reports.path())]);

    let (status, reply) = upload(&world, &session, &picture("shut-out"));

    assert_eq!(
        (status, reply),
        (
            409,
            json!({"error": "this cage cannot read the board's images directory"})
        )
    );
    assert!(!images_of(&world, &session).exists());
    assert_eq!(world.board.events(Some("image_taken")), Vec::<Value>::new());
}

#[test]
fn a_cage_session_takes_an_image_when_the_state_directory_is_under_a_work_root() {
    // Every board of the tests keeps its state below this directory.
    let world =
        LinkedWorld::with_env(&[("AGENT_BOARD_CAGE_WORK_ROOTS", env!("CARGO_TARGET_TMPDIR"))]);
    let reports = report_dir();
    let session = world.launch_in_cage("let-in", LINE_PROGRAM, &[path_arg(reports.path())]);
    let image = picture("let-in");

    let path = taken(&world, &session, &image);

    assert_stored(&world, &session, &path, &image);
}

#[test]
fn an_ended_session_takes_no_image_and_its_images_go_with_the_next_image_of_another() {
    let world = LinkedWorld::new();
    let (mut ended, _ended_reports) = launch_waiting(&world, "ended");
    let (other, _other_reports) = launch_waiting(&world, "other");
    taken(&world, &ended, &picture("ended"));
    end(&mut ended);

    let (status, reply) = upload(&world, &ended, &picture("too-late"));

    assert_eq!(
        (status, reply),
        (409, json!({"error": "this session has ended"}))
    );
    assert!(images_of(&world, &ended).exists());
    taken(&world, &other, &picture("other"));
    assert!(!images_of(&world, &ended).exists());
}

#[test]
fn the_images_of_an_ended_session_go_at_the_next_start_of_the_server() {
    let world = LinkedWorld::new();
    let (mut ended, _ended_reports) = launch_waiting(&world, "gone");
    let (running, _running_reports) = launch_waiting(&world, "running");
    let kept = taken(&world, &running, &picture("running"));
    taken(&world, &ended, &picture("gone"));
    end(&mut ended);
    world.board.stop_serving();
    assert!(images_of(&world, &ended).exists());

    world.board.start_serving();

    wait_until(
        || !images_of(&world, &ended).exists(),
        PATIENCE,
        "the ended session's images to be removed",
    );
    assert_stored(&world, &running, &kept, &picture("running"));
}

#[test]
fn a_taken_image_is_logged_by_its_file_name_and_without_its_data() {
    let world = LinkedWorld::new();
    let (session, _reports) = launch_waiting(&world, "logged");
    let image = picture("logged");

    let path = taken(&world, &session, &image);

    let [mut event] = world
        .board
        .wait_for_events("image_taken", 1, PATIENCE)
        .try_into()
        .expect("one image_taken event");
    let at = event
        .as_object_mut()
        .expect("an event is an object")
        .remove("at");
    assert!(at.is_some_and(|at| at.is_string()));
    assert_eq!(
        event,
        json!({
            "event": "image_taken",
            "session": session.sid,
            "name": session.name,
            "file": path.file_name().and_then(|name| name.to_str()),
            "type": "image/png",
            "bytes": image.len(),
            "remote": "127.0.0.1",
        })
    );
    let log = fs::read_to_string(world.board.state_file("events.jsonl")).expect("the event log");
    assert!(!log.contains(&STANDARD.encode(&image)), "{log}");
}

#[test]
fn two_images_uploaded_at_once_to_one_session_are_two_files() {
    let world = LinkedWorld::new();
    let (session, _reports) = launch_waiting(&world, "twice");
    let images = [picture("first"), picture("second")];
    let url = format!(
        "http://127.0.0.1:{}{}",
        world.board.port,
        images_path(&session.sid)
    );
    let start = Barrier::new(images.len());

    let paths = thread::scope(|scope| {
        images
            .each_ref()
            .map(|image| {
                let (url, start) = (&url, &start);
                scope.spawn(move || {
                    let agent = common::agent();
                    let body = body_with(image).to_string();
                    start.wait();
                    let mut response = agent
                        .post(url)
                        .header("Content-Type", "application/json")
                        .send(body)
                        .expect("the board answers an upload");
                    let text = response.body_mut().read_to_string().expect("the reply");
                    assert_eq!(response.status().as_u16(), 200, "{text}");
                    path_of(&serde_json::from_str(&text).expect("a JSON reply"))
                })
            })
            .map(|upload| upload.join().expect("an upload succeeds"))
    });

    assert_ne!(paths[0], paths[1]);
    for (path, image) in paths.iter().zip(&images) {
        assert_stored(&world, &session, path, image);
    }
}
