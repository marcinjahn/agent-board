//! The rule of the waiting summary, by the case file that the page's sessions list is held to as
//! well: a change of the page's count, groups, order or words changes that file. What a pause and a
//! silence make of a session is held to the case file of their own rule.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;
use std::slice;

use board_core::time;
use board_core::waiting_summary::WaitingSummary;
use jiff::Timestamp;
use serde_json::{Value, json};

const NOW: &str = "2026-12-29T12:00:00.000Z";

fn case_file(name: &str) -> Value {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/tests/fixtures")
        .join(name);
    let text = fs::read_to_string(file).expect("readable");
    serde_json::from_str(&text).expect("JSON")
}

fn cases(file: &Value) -> &Vec<Value> {
    let cases = file["cases"].as_array().expect("cases");
    assert_ne!(cases, &Vec::<Value>::new());
    cases
}

fn at(text: &str) -> Timestamp {
    time::parse(text).expect("a time")
}

fn summary(sessions: &[Value], now: &str) -> Value {
    serde_json::to_value(WaitingSummary::of(sessions, at(now))).expect("JSON")
}

/// The session of that id as the summary lists it, with its group and its place there, and null for
/// one that is not listed.
fn listed(summary: &Value, id: &Value) -> Value {
    for group in summary["groups"].as_array().expect("groups") {
        let sessions = group["sessions"].as_array().expect("sessions");
        if let Some(index) = sessions.iter().position(|session| session["id"] == *id) {
            let session = &sessions[index];
            return json!({
                "group": group["key"],
                "place": index + 1,
                "title": session["title"],
                "count": session["count"],
                "state": session["state"],
            });
        }
    }
    Value::Null
}

#[test]
fn every_session_is_listed_and_counted_as_its_case_says() {
    let file = case_file("waiting-summary.json");
    let cases = cases(&file);
    let member = |case: &Value| {
        case.get("session")
            .or_else(|| case.get("unreadable"))
            .expect("a session")
            .clone()
    };
    let sessions: Vec<Value> = cases.iter().map(member).collect();

    let summary = summary(&sessions, file["now"].as_str().expect("a time"));

    for case in cases {
        let told = listed(&summary, &member(case)["id"]);
        assert_eq!(told, case["expected"], "{}", case["name"]);
    }
    assert_eq!(summary["total"], file["total"]);
    let groups: Vec<(&Value, &Value)> = summary["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .map(|group| (&group["key"], &group["title"]))
        .collect();
    assert_eq!(
        groups,
        [
            (&json!("waiting"), &json!("Waiting for you")),
            (&json!("running"), &json!("Running")),
        ]
    );
}

#[test]
fn an_empty_board_has_no_group_and_no_total() {
    assert_eq!(
        summary(&[], NOW),
        json!({"version": 1, "total": 0, "groups": []})
    );
}

/// The session of a case of the pauses and silences, with items that give it the ordinary group and
/// count of the case. Those of the later cases were heard of later.
fn controlled(index: usize, case: &Value) -> Value {
    let count = case["ordinary"]["count"].as_u64().expect("a count");
    let kind = if case["ordinary"]["group"] == "waiting" {
        "action"
    } else {
        "report"
    };
    let items: Vec<Value> = (0..count)
        .map(|item| json!({"id": format!("i{item}"), "kind": kind, "status": "open"}))
        .collect();
    let mut session = case["session"].clone();
    session["id"] = json!(index.to_string());
    session["displayedTitle"] = case["name"].clone();
    session["updatedAt"] = json!(format!("2026-12-29T11:{index:02}:00.000Z"));
    session["items"] = json!(items);
    session
}

/// The state that the summary is to give the listed session of such a case.
fn controlled_state(group: &str, case: &Value) -> String {
    let expected = &case["expected"];
    let count = expected["count"].as_u64().expect("a count");
    let mut words = Vec::new();
    match (case["ordinary"]["group"].as_str(), count) {
        (_, 0) => {}
        (Some("waiting"), 1) => words.push("1 needs you".to_owned()),
        (Some("waiting"), _) => words.push(format!("{count} need you")),
        _ => words.push(format!("{count} to read")),
    }
    match expected["words"].as_str() {
        Some(control) => words.push(control.to_owned()),
        None if group == "running" => words.push("Idle".to_owned()),
        None => {}
    }
    if let Some(running) = expected["backgroundRunning"].as_u64() {
        words.push(format!("{running} background tasks still run"));
    }
    words.join(" · ")
}

#[test]
fn a_paused_or_silenced_session_is_listed_as_the_cases_of_that_rule_say() {
    let file = case_file("paused-and-silenced.json");
    let cases = cases(&file);
    let sessions: Vec<Value> = cases
        .iter()
        .enumerate()
        .map(|(index, case)| controlled(index, case))
        .collect();

    let mut total = 0;
    let mut groups = vec![
        json!({"key": "waiting", "title": "Waiting for you", "sessions": []}),
        json!({"key": "running", "title": "Running", "sessions": []}),
        json!({"key": "paused", "title": "Paused", "sessions": []}),
    ];
    for (index, case) in cases.iter().enumerate().rev() {
        let expected = &case["expected"];
        let group = expected["group"]
            .as_str()
            .or_else(|| case["ordinary"]["group"].as_str())
            .expect("a group");
        if group == "ended" {
            continue;
        }
        let mut session = json!({
            "id": index.to_string(),
            "title": case["name"],
            "state": controlled_state(group, case),
            "count": expected["count"],
        });
        if expected["inTotal"] == true {
            total += expected["count"].as_u64().expect("a count");
        } else {
            session["silenced"] = json!(true);
        }
        groups
            .iter_mut()
            .find(|listed| listed["key"] == group)
            .and_then(|listed| listed["sessions"].as_array_mut())
            .expect("a group of the summary")
            .push(session);
    }

    assert_eq!(
        summary(&sessions, NOW),
        json!({"version": 1, "total": total, "groups": groups})
    );
}

#[test]
fn a_paused_session_that_waits_by_its_state_alone_says_that_state_first() {
    let session = json!({
        "id": "s",
        "displayedTitle": "Sort the photos",
        "live": true,
        "updatedAt": NOW,
        "derivedState": {"state": "blocked", "since": NOW},
        "pause": {"state": "paused", "forced": false, "askedAt": NOW, "pausedAt": NOW},
        "items": [],
    });

    let summary = summary(&[session], NOW);

    assert_eq!(
        listed(&summary, &json!("s")),
        json!({
            "group": "waiting",
            "place": 1,
            "title": "Sort the photos",
            "count": 0,
            "state": "Blocked in the terminal · Paused",
        })
    );
}

#[test]
fn a_paused_session_names_its_stop_whatever_else_waits_while_it_runs() {
    let mut session = json!({
        "id": "s",
        "displayedTitle": "Sort the photos",
        "live": true,
        "updatedAt": NOW,
        "derivedState": {
            "state": "your_turn", "reason": "error", "errorKind": "rate_limit", "since": NOW,
        },
        "pause": {"state": "paused", "forced": false, "askedAt": NOW, "pausedAt": NOW},
        "items": [
            {"id": "year", "kind": "decision", "status": "open"},
            {"id": "print", "kind": "action", "status": "open"},
        ],
    });
    let running = summary(slice::from_ref(&session), NOW);
    assert_eq!(
        listed(&running, &json!("s")),
        json!({
            "group": "waiting",
            "place": 1,
            "title": "Sort the photos",
            "count": 3,
            "state": "3 need you · Stopped on an error: the rate limit was reached · Paused",
        })
    );

    session["live"] = json!(false);
    let ended = summary(&[session], NOW);
    assert_eq!(
        listed(&ended, &json!("s")),
        json!({
            "group": "paused",
            "place": 1,
            "title": "Sort the photos",
            "count": 0,
            "state": "Paused, its Claude Code is not running",
        })
    );
}

#[test]
fn an_archived_session_with_a_pause_is_not_listed() {
    let session = json!({
        "id": "s",
        "live": false,
        "archived": true,
        "updatedAt": NOW,
        "pause": {"state": "paused", "forced": false, "askedAt": NOW, "pausedAt": NOW},
        "items": [],
    });

    assert_eq!(summary(&[session], NOW)["groups"], json!([]));
}
