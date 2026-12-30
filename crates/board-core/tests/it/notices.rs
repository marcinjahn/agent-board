//! The notices of the sessions of a board's payload, by the cases the page's tests read too.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::{Path, PathBuf};

use board_core::notices::{Notice, notices};
use serde_json::{Value, json};

/// A notice with what its notification shows, as a case writes it.
fn told(notice: &Notice) -> Value {
    let shown = notice.shown();
    assert_eq!((&shown.sid, &shown.title), (&notice.sid, &notice.title));
    let mut told = serde_json::to_value(notice).expect("serializes");
    told["body"] = json!(shown.body);
    told["tag"] = json!(shown.tag);
    told["view"] = json!(shown.view);
    told["item"] = json!(shown.item);
    told
}

/// A live session with an open item and an unread report, and `members` beside them.
fn session(derived: &Value, members: &Value) -> Value {
    let mut session = json!({
        "id": "s-1",
        "live": true,
        "displayedTitle": "Fix the search",
        "derivedState": derived,
        "items": [
            {"id": "choose", "kind": "decision", "title": "Choose one", "status": "open"},
            {"id": "found", "kind": "report", "title": "What was found", "status": "open"},
        ],
    });
    for (key, value) in members.as_object().expect("members") {
        session[key] = value.clone();
    }
    session
}

fn kinds(session: &Value) -> Vec<Value> {
    notices(session)
        .iter()
        .map(|notice| serde_json::to_value(notice.kind).expect("serializes"))
        .collect()
}

fn working_again(notice_due: bool) -> Value {
    json!({"pause": {
        "state": "paused",
        "forced": false,
        "words": "Paused, working again",
        "askedAt": "2026-12-29T10:00:00.000Z",
        "pausedAt": "2026-12-29T10:01:30.000Z",
        "workingAgain": {"since": "2026-12-29T10:30:00.000Z", "noticeDue": notice_due},
    }})
}

#[test]
fn a_pause_keeps_back_the_notice_of_an_ended_turn_alone() {
    let ended =
        json!({"state": "your_turn", "reason": "finished", "since": "2026-12-29T10:01:30.000Z"});
    let blocked =
        json!({"state": "blocked", "reason": "question", "since": "2026-12-29T10:01:30.000Z"});
    let pause = json!({"pause": {
        "state": "paused", "forced": false, "words": "Paused",
        "askedAt": "2026-12-29T10:00:00.000Z", "pausedAt": "2026-12-29T10:01:30.000Z",
    }});

    let running = session(&ended, &json!({}));
    assert_eq!(kinds(&running), ["items", "reports", "turn"]);
    assert_eq!(kinds(&session(&ended, &pause)), ["items", "reports"]);
    assert_eq!(
        kinds(&session(&blocked, &pause)),
        ["items", "reports", "blocked"]
    );
}

/// The derived state of a session that stopped on its rate limit at `since`.
fn stopped(since: &str) -> Value {
    json!({
        "state": "your_turn", "reason": "error", "errorKind": "rate_limit", "since": since,
    })
}

#[test]
fn a_stop_on_an_error_gives_its_own_notice_and_none_of_an_ended_turn() {
    let stop = stopped("2026-12-29T10:01:30.000Z");
    assert_eq!(
        kinds(&session(&stop, &json!({}))),
        ["items", "reports", "error"]
    );

    let pause = json!({"pause": {
        "state": "paused", "forced": false, "words": "Paused",
        "askedAt": "2026-12-29T10:00:00.000Z", "pausedAt": "2026-12-29T10:01:30.000Z",
    }});
    assert_eq!(kinds(&session(&stop, &pause)), ["items", "reports"]);
}

#[test]
fn a_stop_is_one_notice_and_the_next_stop_another() {
    for since in ["2026-12-29T10:01:30.000Z", "2026-12-29T10:05:00.000Z"] {
        let made = notices(&session(&stopped(since), &json!({"items": []})));

        let keys: Vec<&[String]> = made.iter().map(|notice| notice.keys.as_slice()).collect();
        assert_eq!(keys, [[format!("s-1/error/{since}")]]);
    }
}

#[test]
fn a_silenced_session_gives_no_notice_of_any_kind() {
    let blocked =
        json!({"state": "blocked", "reason": "question", "since": "2026-12-29T10:01:30.000Z"});
    let mut members = working_again(true);
    members["silenced"] = json!({"since": "2026-12-29T09:00:00.000Z"});
    assert_eq!(notices(&session(&blocked, &members)), []);
}

#[test]
fn work_under_a_pause_gives_one_notice_known_by_the_time_of_the_pause() {
    let working =
        json!({"state": "working", "reason": "report", "since": "2026-12-29T10:30:00.000Z"});
    let early = session(&working, &working_again(false));
    assert_eq!(kinds(&early), ["items", "reports"]);

    let due = notices(&session(&working, &working_again(true)));
    assert_eq!(
        told(due.last().expect("a notice")),
        json!({
            "sid": "s-1",
            "title": "Fix the search",
            "kind": "workingAgain",
            "keys": ["s-1/workingAgain/2026-12-29T10:00:00.000Z"],
            "entries": [{
                "key": "s-1/workingAgain/2026-12-29T10:00:00.000Z",
                "id": "2026-12-29T10:00:00.000Z",
                "text": "Paused, but working again",
            }],
            "body": "Paused, but working again",
            "tag": "agent-board s-1 workingAgain 2026-12-29T10:00:00.000Z",
            "view": null,
            "item": null,
        })
    );
}

#[test]
fn the_sessions_of_a_boards_payload_give_the_notices_of_every_case() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/tests/fixtures/notices");
    let files: Vec<_> = fs::read_dir(cases)
        .expect("the directory of the cases")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    assert_ne!(files, Vec::<PathBuf>::new());

    for file in files {
        let case: Value =
            serde_json::from_str(&fs::read_to_string(&file).expect("readable")).expect("JSON");
        let made: Vec<Value> = case["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .flat_map(notices)
            .map(|notice| told(&notice))
            .collect();
        assert_eq!(
            Value::Array(made),
            case["notices"],
            "{}: {}",
            file.display(),
            case["name"]
        );
    }
}
