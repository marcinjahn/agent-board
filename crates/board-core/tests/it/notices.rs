//! The notices of the sessions and the deployments of a board's payload, by the cases the page's tests read too.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::{Path, PathBuf};

use board_core::notices::{Notice, notices, notices_of_deploys};
use serde_json::{Value, json};

/// A notice with what its notification shows, as a case writes it.
fn told(notice: &Notice) -> Value {
    let shown = notice.shown();
    assert_eq!(shown.sid, notice.sid);
    let mut told = serde_json::to_value(notice).expect("serializes");
    told["heading"] = json!(shown.heading);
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
                "of": "workingAgain",
            }],
            "heading": "Paused, but working again",
            "body": "Fix the search",
            "tag": "agent-board s-1 workingAgain 2026-12-29T10:00:00.000Z",
            "view": null,
            "item": null,
        })
    );
}

/// Members of a session, and the heading and body of the one notification they give.
type Row = (Value, &'static str, &'static str);

fn rows_of_stored_items() -> Vec<Row> {
    let item = |id: &str, kind: &str, title: &str| {
        json!({
            "id": id, "kind": kind, "title": title, "status": "open",
        })
    };
    let items = |items: &[Value]| json!({"items": items});
    let decisions = [
        item("fence", "decision", "Paint the fence or stain it"),
        item("path", "decision", "Gravel or bark for the path"),
        item("hedge", "decision", "Keep the hedge"),
    ];
    let actions = [
        item("compost", "action", "Buy compost"),
        item("shears", "action", "Sharpen the shears"),
        item("butt", "action", "Empty the water butt"),
    ];
    let mixed = [
        decisions[0].clone(),
        decisions[1].clone(),
        actions[0].clone(),
    ];
    let reports = [
        item("soil", "report", "What the soil test found"),
        item("frost", "report", "When the last frost was"),
        item("seeds", "report", "Which seeds came up"),
    ];

    vec![
        (
            items(&decisions[..1]),
            "Decision to make",
            "Tidy the garden: Paint the fence or stain it",
        ),
        (
            items(&actions[..1]),
            "Action to take",
            "Tidy the garden: Buy compost",
        ),
        (items(&decisions), "3 decisions to make", "Tidy the garden"),
        (items(&actions), "3 actions to take", "Tidy the garden"),
        (items(&mixed), "3 items need you", "Tidy the garden"),
        (
            items(&[json!({"id": "bare", "kind": "decision", "status": "open"})]),
            "Decision to make",
            "Tidy the garden: Untitled item",
        ),
        (
            items(&reports[..1]),
            "Report to read",
            "Tidy the garden: What the soil test found",
        ),
        (items(&reports), "3 reports to read", "Tidy the garden"),
    ]
}

fn rows_of_the_session_state() -> Vec<Row> {
    let since = "2026-12-29T10:01:30.000Z";
    let your_turn = |reason: &str, error_kind: &str| {
        json!({"derivedState": {
            "state": "your_turn", "reason": reason, "errorKind": error_kind, "since": since,
        }})
    };
    let blocked = |dialogs: &[Value]| {
        json!({
            "derivedState": {"state": "blocked", "since": since},
            "mirroredItems": dialogs,
        })
    };
    let question = |question: &str| {
        blocked(&[json!({
            "id": "asked", "kind": "question",
            "questions": [{"question": question}, {"question": "And which after it?"}],
        })])
    };
    let permission = |description: &str| {
        blocked(&[json!({
            "id": "run", "kind": "permission", "tool": "Bash", "description": description,
        })])
    };

    vec![
        (
            question("Which bed first?"),
            "Question to answer",
            "Tidy the garden: Which bed first?",
        ),
        (question(" \n "), "Question to answer", "Tidy the garden"),
        (
            blocked(&[json!({"id": "plan", "kind": "plan"})]),
            "Plan to approve",
            "Tidy the garden",
        ),
        (
            permission("Water the beds"),
            "Permission to give",
            "Tidy the garden: Bash wants to run: Water the beds",
        ),
        (
            permission(""),
            "Permission to give",
            "Tidy the garden: Bash wants to run",
        ),
        (blocked(&[]), "Blocked in the terminal", "Tidy the garden"),
        (
            your_turn("error", "rate_limit"),
            "Stopped on an error",
            "Tidy the garden: the rate limit was reached",
        ),
        (
            your_turn("error", "unknown"),
            "Stopped on an error",
            "Tidy the garden",
        ),
        (your_turn("finished", ""), "Turn ended", "Tidy the garden"),
        (
            working_again(true),
            "Paused, but working again",
            "Tidy the garden",
        ),
    ]
}

#[test]
fn a_notification_says_what_it_is_for_in_its_heading_and_whose_it_is_in_its_body() {
    let rows = rows_of_stored_items()
        .into_iter()
        .chain(rows_of_the_session_state());
    for (members, heading, body) in rows {
        let mut session = json!({"id": "s-1", "live": true, "displayedTitle": "Tidy the garden"});
        for (key, value) in members.as_object().expect("members") {
            session[key] = value.clone();
        }

        let made = notices(&session);

        let [notice] = made.as_slice() else {
            panic!("one notice of {members}: {made:?}");
        };
        let shown = notice.shown();
        println!("{:<26} | {}", shown.heading, shown.body);
        assert_eq!(
            (shown.heading.as_str(), shown.body.as_str()),
            (heading, body),
            "{members}"
        );
    }
}

#[test]
fn a_boards_payload_gives_the_notices_of_every_case() {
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
            .chain(notices_of_deploys(&case["deploys"]))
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
