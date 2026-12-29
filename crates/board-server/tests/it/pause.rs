//! The pause of a session: what its events, its end and a restart of the server do to it, and what
//! the board answers of it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::time::Duration;

use crate::common::Harness;
use axum::http::StatusCode;
use board_core::pause;
use board_core::paused_and_silenced::set_silenced;
use board_core::time;
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::time::Instant;

const NAME: &str = "work";
/// The mark of the message that [`tell`] has typed.
const MARK: &str = "[[board:s-4]]";
/// Longer than anything a test waits for takes.
const PATIENCE: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(10);

/// The stamp of an event, `second` seconds into the test's minute.
fn at(second: u32) -> String {
    format!("2025-12-15T07:00:{second:02}.000Z")
}

fn moment(second: u32) -> Timestamp {
    time::parse(&at(second)).expect("a time")
}

/// The event with the fields of `more` added.
fn event_with(name: &str, second: u32, more: &Value) -> Value {
    let mut event = json!({"name": NAME, "event": name, "at": at(second)});
    for (key, value) in more.as_object().expect("an object") {
        event[key] = value.clone();
    }
    event
}

fn event(name: &str, second: u32) -> Value {
    event_with(name, second, &json!({}))
}

/// The prompt with which the session receives the message that [`tell`] has typed.
fn receipt(second: u32) -> Value {
    event_with("UserPromptSubmit", second, &json!({"marks": [MARK]}))
}

/// A board linked to session host `work`.
fn linked() -> Value {
    json!({
        "version": 1,
        "seq": 3,
        "session": {"title": "Work", "archived": false},
        "items": {},
        "deliveries": {},
        "link": {
            "name": NAME,
            "programPid": std::process::id(),
            "location": "cage",
            "cwd": "/work",
        },
    })
}

/// Presses Pause in the second 2, or Force pause when `force`.
fn press(board: &Harness, sid: &str, force: bool) {
    let pressed = board.change_board(sid, |board| pause::press(board, sid, force, moment(2)));
    assert!(pressed.changed);
}

/// Has the message that is due typed in the second 3.
fn tell(board: &Harness, sid: &str) {
    let typed = board.change_board(sid, |board| {
        pause::take_message(board, sid, MARK, false, moment(3))
    });
    assert!(typed.value.is_some());
}

fn is_message_due(board: &Harness, sid: &str) -> bool {
    board.change_board(sid, |board| pause::is_message_due(board))
}

fn stored_pause(board: &Harness, sid: &str) -> Value {
    board.read_board(sid)["session"]["pause"].clone()
}

/// The pause in the answer of the board, null without one.
async fn shown_pause(board: &Harness, sid: &str) -> Value {
    let reply = board.get(&format!("/api/sessions/{sid}")).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    reply.json()["pause"].clone()
}

/// The events of pauses recorded so far.
fn told(board: &Harness) -> Vec<String> {
    board
        .events()
        .iter()
        .filter_map(|event| event["event"].as_str())
        .filter(|name| name.starts_with("pause"))
        .map(str::to_owned)
        .collect()
}

/// Holds the lifeline of the session, as a live one does, until the file is dropped.
pub(crate) fn live(board: &Harness, sid: &str) -> File {
    let lifelines = board.path("lifelines");
    fs::create_dir_all(&lifelines).expect("lifelines directory");
    let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
    lifeline.try_lock().expect("nothing else locks it");
    lifeline
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "never {what}");
        tokio::time::sleep(POLL).await;
    }
}

/// A board server with the linked board of the live session `s`, which works.
struct Desk {
    board: Harness,
    _live: File,
}

impl Desk {
    async fn new() -> Self {
        let board = Harness::new();
        board.write_board("s", &linked());
        let desk = Self {
            _live: live(&board, "s"),
            board,
        };
        desk.take(&event("UserPromptSubmit", 1)).await;
        desk
    }

    /// A desk whose session has the message of a pause, or of a forced one, and works on.
    async fn told(force: bool) -> Self {
        let desk = Self::new().await;
        press(&desk.board, "s", force);
        tell(&desk.board, "s");
        desk.take(&receipt(4)).await;
        assert_eq!(desk.shown().await["state"], "pausing");
        desk
    }

    async fn take(&self, event: &Value) {
        let reply = self.board.post("/api/sessions/s/events", event).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        assert_eq!(reply.json(), json!({"result": "taken"}));
    }

    async fn shown(&self) -> Value {
        shown_pause(&self.board, "s").await
    }

    /// Another server over the same boards, for as long as this desk is there. Their files are
    /// still to be read through this desk: the other's own directory stays empty.
    fn restarted(&self) -> Harness {
        let state_dir = self.board.dir.path().to_owned();
        Harness::with_config(|config| config.state_dir = state_dir)
    }
}

#[tokio::test]
async fn a_session_is_paused_once_it_has_the_message_and_its_turn_ended() {
    let desk = Desk::told(false).await;

    desk.take(&event("Stop", 5)).await;

    assert_eq!(
        desk.shown().await,
        json!({
            "state": "paused",
            "forced": false,
            "askedAt": at(2),
            "pausedAt": at(5),
            "words": "Paused",
        })
    );
    assert_eq!(told(&desk.board), ["pause_confirmed", "paused"]);
}

#[tokio::test]
async fn a_gentle_pause_waits_for_the_background_tasks() {
    let desk = Desk::told(false).await;
    let tasks_run = json!({"backgroundRunning": true, "backgroundCount": 2});

    desk.take(&event_with("Stop", 5, &tasks_run)).await;
    assert_eq!(desk.shown().await["state"], "pausing");

    desk.take(&event_with("UserPromptSubmit", 6, &json!({"report": true})))
        .await;
    desk.take(&event("Stop", 7)).await;
    let shown = desk.shown().await;
    assert_eq!(shown["state"], "paused");
    assert_eq!(shown["pausedAt"], at(7));
    assert!(shown.get("backgroundRunning").is_none(), "{shown}");
}

#[tokio::test]
async fn a_forced_pause_tells_how_many_background_tasks_run_on_also_after_a_restart() {
    let desk = Desk::told(true).await;
    let tasks_run = json!({"backgroundRunning": true, "backgroundCount": 2});

    desk.take(&event_with("Stop", 5, &tasks_run)).await;

    let paused = json!({
        "state": "paused",
        "forced": true,
        "askedAt": at(2),
        "pausedAt": at(5),
        "backgroundRunning": 2,
        "words": "Paused",
    });
    assert_eq!(desk.shown().await, paused);
    assert_eq!(shown_pause(&desk.restarted(), "s").await, paused);
}

#[tokio::test]
async fn a_forced_pause_after_a_turn_that_did_not_end_by_itself_tells_no_number() {
    for end in ["Interrupt", "StopFailure"] {
        let desk = Desk::told(true).await;

        desk.take(&event(end, 5)).await;

        let shown = desk.shown().await;
        assert_eq!(shown["state"], "paused", "{end}");
        assert!(shown.get("backgroundRunning").is_none(), "{end}: {shown}");
    }
}

#[tokio::test]
async fn the_end_of_the_program_and_a_new_start_pause_and_leave_nothing_to_type() {
    for told_of_it in [
        event("SessionEnd", 5),
        event_with("SessionStart", 5, &json!({"source": "startup"})),
        event_with("SessionStart", 5, &json!({"source": "resume"})),
    ] {
        for is_typed in [false, true] {
            let desk = Desk::new().await;
            press(&desk.board, "s", false);
            if is_typed {
                tell(&desk.board, "s");
            }

            desk.take(&told_of_it).await;

            let shown = desk.shown().await;
            assert_eq!(shown["state"], "paused", "{told_of_it}");
            assert_eq!(shown["pausedAt"], at(5), "{told_of_it}");
            assert!(!is_message_due(&desk.board, "s"), "{told_of_it}");
            assert_eq!(told(&desk.board), ["paused"], "{told_of_it}");
        }
    }
}

#[tokio::test]
async fn a_started_server_keeps_a_pause_and_settles_that_of_a_session_that_is_gone() {
    let desk = Desk::told(false).await;
    desk.take(&event("Stop", 5)).await;
    let paused = stored_pause(&desk.board, "s");
    desk.board.write_board("gone", &linked());
    press(&desk.board, "gone", false);

    let restarted = desk.restarted();
    drop(restarted.app.spawn_background());
    until("settled the pause", || {
        stored_pause(&desk.board, "gone")["pausedAt"].is_string()
    })
    .await;

    assert!(!is_message_due(&desk.board, "gone"));
    let shown = shown_pause(&restarted, "gone").await;
    assert_eq!(shown["state"], "paused");
    assert_eq!(shown["words"], "Paused, its Claude Code is not running");
    assert_eq!(stored_pause(&desk.board, "s"), paused);
    assert_eq!(shown_pause(&restarted, "s").await["words"], "Paused");
}

#[tokio::test]
async fn a_pause_is_settled_when_the_session_goes_without_a_word() {
    let board = Harness::new().sweeping_every(Duration::from_millis(20));
    for sid in ["going", "staying"] {
        board.write_board(sid, &linked());
        press(&board, sid, false);
    }
    let pausing = stored_pause(&board, "staying");
    let going = live(&board, "going");
    let _staying = live(&board, "staying");
    drop(board.app.spawn_background());

    drop(going);
    until("settled the pause", || {
        stored_pause(&board, "going")["pausedAt"].is_string()
    })
    .await;

    assert_eq!(shown_pause(&board, "going").await["state"], "paused");
    assert_eq!(stored_pause(&board, "staying"), pausing);
}

#[tokio::test]
async fn only_a_prompt_of_the_users_own_ends_a_pause() {
    let desk = Desk::told(false).await;
    desk.take(&event("Stop", 5)).await;

    for (second, more) in [
        (6, json!({"report": true})),
        (8, json!({"marks": ["[[board:s-9]]"]})),
    ] {
        desk.take(&event_with("UserPromptSubmit", second, &more))
            .await;
        let shown = desk.shown().await;
        assert_eq!(shown["state"], "paused", "{more}");
        assert_eq!(shown["workingAgain"]["since"], at(second), "{more}");
        assert_eq!(shown["words"], "Paused, working again", "{more}");
        desk.take(&event("Stop", second + 1)).await;
        assert_eq!(desk.shown().await["words"], "Paused", "{more}");
    }

    desk.take(&event("UserPromptSubmit", 10)).await;

    let session = desk.board.get("/api/sessions/s").await.json();
    assert!(session.get("pause").is_none(), "{session}");
    assert_eq!(stored_pause(&desk.board, "s"), json!(null));
    assert_eq!(
        told(&desk.board),
        ["pause_confirmed", "paused", "pause_ended"]
    );
}

#[tokio::test]
async fn a_change_of_the_board_that_is_of_neither_keeps_the_pause_and_the_silence() {
    let desk = Desk::told(true).await;
    let silenced = desk
        .board
        .change_board("s", |board| set_silenced(board, "s", true, moment(5)));
    assert!(silenced.changed);
    let before = desk.board.read_board("s");

    let item = json!({"kind": "decision", "title": "Which?"});
    let reply = desk.board.patch("/api/sessions/s/items/pick", &item).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());

    let after = desk.board.read_board("s");
    assert_eq!(after["items"]["pick"]["title"], "Which?");
    for member in ["pause", "silenced"] {
        assert!(before["session"][member].is_object(), "{before}");
        assert_eq!(after["session"][member], before["session"][member]);
    }
}
