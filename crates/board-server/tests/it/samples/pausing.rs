//! The board with a paused, a silenced and a resuming session, and what the pages may offer for
//! such sessions.

use std::time::Duration;

use super::{check, live, relocate, replace, until};
use crate::common::Harness;
use crate::resumed_start::{Bench, SID};
use serde_json::{Value, json};

const BOARD: &str = "/api/board";
const CONTROLS: &str = "/api/session-controls";
const NOW: &str = "2026-03-02T10:00:00.000Z";

/// Writes the board of a session that runs in a session host of its own name.
fn write_launched(board: &Harness, sid: &str, takes_deliveries: bool) {
    let content = json!({
        "version": 1,
        "seq": 1,
        "session": {
            "derivedState": {"state": "your_turn", "reason": "finished", "since": NOW},
            "updatedAt": NOW,
        },
        "items": {},
        "deliveries": {},
        "link": {
            "name": sid,
            "programPid": 4242,
            "location": "host",
            "cwd": format!("/work/{sid}"),
            "takesDeliveries": takes_deliveries,
        },
    });
    board.write_board(sid, &content);
}

fn give_member(board: &Harness, sid: &str, name: &str, value: Value) {
    let mut content = board.read_board(sid);
    content["session"][name] = value;
    board.write_board(sid, &content);
}

/// A pause that has taken effect, while two background tasks run on.
fn stored_pause() -> Value {
    json!({
        "askedAt": NOW,
        "forced": true,
        "everTyped": true,
        "workedAgain": false,
        "message": {"state": "confirmed", "sentAt": NOW, "mark": "[[board:s-1]]"},
        "pausedAt": NOW,
        "backgroundCount": 2,
    })
}

fn place_of(sample: &Value, sid: &str) -> usize {
    let sessions = sample["sessions"].as_array().expect("a list");
    let place = sessions.iter().position(|session| session["id"] == sid);
    place.expect("the session is on the board")
}

#[tokio::test]
async fn board_with_pauses() {
    let bench = Bench::with_ended("host");
    let board = &bench.desk.board;
    write_launched(board, "paused", true);
    write_launched(board, "silenced", true);
    let _lifelines = ["paused", "silenced"].map(|sid| live(board, sid));
    give_member(board, "paused", "pause", stored_pause());
    give_member(board, SID, "pause", stored_pause());
    give_member(board, "silenced", "silenced", json!({"since": NOW}));

    // No session host answers for the start, so it stays under way while the board is read.
    let path = format!("/api/sessions/{SID}/resumed-start");
    let body = json!({});
    let mut sample = tokio::select! {
        reply = board.post_over_owners_channel(&path, &body) => {
            panic!("the start is over: {}", reply.text())
        }
        sample = until(board, BOARD, |reply| {
            reply["sessions"][place_of(reply, SID)]["resuming"]["name"].is_string()
        }) => sample,
    };

    let resuming = format!("/sessions/{}", place_of(&sample, SID));
    replace(&mut sample, &format!("{resuming}/resuming/name"), "shop");
    relocate(
        &mut sample,
        &format!("{resuming}/cwd"),
        &bench.desk.directory(),
    );
    check("board-pauses.ts", "BoardReply", &sample);
}

#[tokio::test]
async fn session_controls() {
    let mut bench = Bench::with_ended("host");
    bench.desk.board = bench
        .desk
        .board
        .reading_titles_every(Duration::from_millis(20));
    let board = &bench.desk.board;
    write_launched(board, "pausable", true);
    write_launched(board, "not-pausable", false);
    let _lifelines = ["pausable", "not-pausable"].map(|sid| live(board, sid));
    let background = board.app.spawn_background();

    let mut sample = until(board, CONTROLS, |reply| {
        reply["sessions"][SID]["resumable"] == true
    })
    .await;
    if let Some(background) = background {
        background.abort();
    }

    let directory = format!("/sessions/{SID}/directory");
    relocate(&mut sample, &directory, &bench.desk.directory());
    check("session-controls.ts", "SessionControlsReply", &sample);
}
