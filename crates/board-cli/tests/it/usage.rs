//! `agent-board usage` run as the user runs it, against a server of its own and against stand-ins
//! that answer the route. No board here can reach a user manager or `cswap`.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::common::{Board, FakeServer, Output, wait_until, write_failing_programs};

const OFF: &str = "reading the usage is off: set AGENT_BOARD_USAGE=1 for the board server to \
                   switch it on\n";
const UTC: [(&str, &str); 1] = [("TZ", "UTC")];

fn failed(message: &str) -> Output {
    Output {
        code: Some(1),
        stdout: String::new(),
        stderr: format!("agent-board: {message}\n"),
    }
}

/// What the command makes of each of the answers, one run for each.
fn outputs_for(answers: &[Value]) -> Vec<Output> {
    let board = Board::without_service();
    let replies = answers.iter().map(|answer| (200, answer.clone())).collect();
    let server = FakeServer::start(board.port, replies);

    let outputs = answers
        .iter()
        .map(|_| board.sb_with(&["usage"], "", &UTC))
        .collect();

    let asked: Vec<String> = server
        .requests()
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    assert_eq!(asked, vec!["/api/usage"; answers.len()]);
    outputs
}

fn kept(state: &str, reason: Option<&str>, accounts: &Value) -> Value {
    let mut answer = json!({
        "enabled": true,
        "state": state,
        "intervalMinutes": 5,
        "readSecondsAgo": 960,
        "accounts": accounts,
        "accountsLeftOut": 0,
    });
    if let Some(reason) = reason {
        answer["reason"] = json!(reason);
    }
    answer
}

#[test]
fn each_form_of_an_account_has_its_line() {
    let without_reading = |label: &str, status: &str, reason: &str| json!({"label": label, "status": status, "reason": reason});
    let answer = json!({
        "enabled": true,
        "state": "ok",
        "intervalMinutes": 5,
        "readSecondsAgo": 42,
        "accounts": [
            {
                "label": "example-one",
                "status": "ok",
                "ageSeconds": 43,
                "fiveHour": {"percent": 11.0, "resetsAt": "2030-01-01T05:00:00Z"},
                "sevenDay": {"percent": 22.5, "resetsAt": "2030-01-07T05:00:00Z"},
            },
            without_reading("Account 2", "sign_in_needed", "sign in again in cswap"),
            {
                "label": "Account 3",
                "status": "stale",
                "ageSeconds": 7200,
                "fiveHour": {"ended": true},
                "sevenDay": {"percent": 130.0},
            },
            {"label": "Account 4", "status": "error"},
            without_reading("Account 5", "no_credentials", "no credentials in cswap"),
            without_reading("Account 6", "api_key", "an API key has no subscription limits"),
            {"label": "Account 7", "status": "unknown"},
            {"label": "Account 8", "status": "paused\u{7}"},
        ],
        "accountsLeftOut": 4,
    });

    assert_eq!(
        outputs_for(&[answer]),
        [Output::of(
            0,
            "the board read the usage 42 seconds ago; it reads every 5 minutes\n\
             example-one  5 hours: 11%, resets 2030-01-01 05:00  \
             week: 22.5%, resets 2030-01-07 05:00  43 seconds old\n\
             Account 2  sign in again in cswap\n\
             Account 3  5 hours: ended, nothing newer known  week: 130%  2 hours old  \
             not current\n\
             Account 4  5 hours: not known  week: not known  no usage given\n\
             Account 5  no credentials in cswap\n\
             Account 6  an API key has no subscription limits\n\
             Account 7  5 hours: not known  week: not known  status not known\n\
             Account 8  5 hours: not known  week: not known  paused \n\
             not shown: 4 more accounts\n"
        )]
    );
}

#[test]
fn a_line_of_a_current_account_ends_with_what_is_known_of_its_use() {
    let account = |label: &str, of_use: Value| {
        let mut account = json!({"label": label, "status": "ok"});
        for (field, value) in of_use.as_object().expect("an object") {
            account[field] = value.clone();
        }
        account
    };
    let mut answer = kept(
        "ok",
        None,
        &json!([
            account("example-one", json!({"active": true, "roseSecondsAgo": 240})),
            account("example-two", json!({"active": true})),
            account("example-three", json!({"active": false})),
            account("example-four", json!({"active": false, "roseSecondsAgo": 7200})),
            account("example-five", json!({})),
            account("example-six", json!({"roseSecondsAgo": 7200})),
            {"label": "example-seven", "status": "stale", "active": true},
            {"label": "example-eight", "status": "api_key", "reason": "an API key has no limits"},
        ]),
    );
    answer["activeWithinMinutes"] = json!(20);

    assert_eq!(
        outputs_for(&[answer]),
        [Output::of(
            0,
            "the board read the usage 16 minutes ago; it reads every 5 minutes\n\
             example-one  5 hours: not known  week: not known  \
             active: use last rose 4 minutes ago\n\
             example-two  5 hours: not known  week: not known  active\n\
             example-three  5 hours: not known  week: not known  \
             no rise in the last 20 minutes\n\
             example-four  5 hours: not known  week: not known  \
             no rise in the last 20 minutes, last rose 2 hours ago\n\
             example-five  5 hours: not known  week: not known  \
             whether it is in use is not known yet\n\
             example-six  5 hours: not known  week: not known  \
             whether it is in use is not known yet\n\
             example-seven  5 hours: not known  week: not known  not current\n\
             example-eight  an API key has no limits\n"
        )]
    );
}

#[test]
fn a_stale_answer_says_that_the_use_is_not_known() {
    let mut answer = kept(
        "stale",
        Some("no_answer"),
        &json!([{"label": "example-one", "status": "ok", "ageSeconds": 960}]),
    );
    answer["activeWithinMinutes"] = json!(20);

    assert_eq!(
        outputs_for(&[answer]),
        [Output::of(
            0,
            "the board read the usage 16 minutes ago; it reads every 5 minutes; \
             stale: cswap gave no answer\n\
             example-one  5 hours: not known  week: not known  16 minutes old  \
             whether it is in use is not known yet\n"
        )]
    );
}

#[test]
fn an_answer_without_a_span_of_activity_says_nothing_of_use() {
    let answer = kept(
        "ok",
        None,
        &json!([{"label": "example-one", "status": "ok"}]),
    );

    assert_eq!(
        outputs_for(&[answer]),
        [Output::of(
            0,
            "the board read the usage 16 minutes ago; it reads every 5 minutes\n\
             example-one  5 hours: not known  week: not known\n"
        )]
    );
}

#[test]
fn each_state_has_its_words() {
    let without_reading = |state: &str, reason: Option<&str>| {
        let mut answer = json!({"enabled": true, "state": state, "intervalMinutes": 5});
        if let Some(reason) = reason {
            answer["reason"] = json!(reason);
        }
        answer
    };
    let cases = [
        (json!({"enabled": false}), OFF.to_owned()),
        (
            without_reading("no_reading_yet", None),
            "the board has not read the usage yet\n".to_owned(),
        ),
        (
            without_reading("not_available", Some("tool_not_found")),
            "the usage is not available: cswap was not found\n".to_owned(),
        ),
        (
            without_reading("not_available", Some("something_new")),
            "the usage is not available: something_new\n".to_owned(),
        ),
        (
            kept("no_accounts", None, &json!([])),
            "there is no account to show the usage of\n".to_owned(),
        ),
        (
            kept("stale", Some("no_answer"), &json!([])),
            "the board read the usage 16 minutes ago; it reads every 5 minutes; \
             stale: cswap gave no answer\n"
                .to_owned(),
        ),
        (
            kept("stale", Some("run_under_way"), &json!([])),
            "the board read the usage 16 minutes ago; it reads every 5 minutes; \
             stale: a run of cswap is still under way\n"
                .to_owned(),
        ),
        (
            kept("stale", Some("no_recent_run"), &json!([])),
            "the board read the usage 16 minutes ago; it reads every 5 minutes; \
             stale: no run of cswap since then; the computer may have slept\n"
                .to_owned(),
        ),
        (
            kept("paused", None, &json!([])),
            "the board read the usage 16 minutes ago; it reads every 5 minutes; paused\n"
                .to_owned(),
        ),
        (
            without_reading("paused", Some("something_new")),
            "paused: something_new\n".to_owned(),
        ),
    ];
    let (answers, texts): (Vec<Value>, Vec<String>) = cases.into_iter().unzip();

    let outputs = outputs_for(&answers);

    let expected: Vec<Output> = texts.iter().map(|text| Output::of(0, text)).collect();
    assert_eq!(outputs, expected);
}

#[test]
fn an_older_server_and_an_unreadable_answer_are_failures() {
    let board = Board::without_service();
    let _server = FakeServer::start(
        board.port,
        vec![
            (404, json!({"error": "nothing at /api/usage"})),
            (200, json!({"nothing": true})),
            (200, json!({"enabled": true, "state": "ok"})),
        ],
    );
    let unreadable = failed("the board server gave an answer this command cannot read");

    assert_eq!(
        board.sb(&["usage"]),
        failed("the board server is older than this command: update the board")
    );
    assert_eq!(board.sb(&["usage"]), unreadable);
    assert_eq!(board.sb(&["usage"]), unreadable);
}

#[test]
fn without_a_running_server_the_command_fails_and_starts_none() {
    let board = Board::new();

    assert_eq!(
        board.sb(&["usage"]),
        failed("the board server is not running, and this command does not start it")
    );

    assert!(!board.answers());
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}

#[test]
fn a_server_that_does_not_read_the_usage_says_that_it_is_off() {
    let board = Board::serving();

    assert_eq!(board.sb(&["usage"]), Output::of(0, OFF));
}

fn write_script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}")).expect("a stand-in");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("an executable stand-in");
}

#[test]
fn the_command_prints_what_the_server_holds_and_starts_no_run() {
    let stand_ins = tempfile::tempdir().expect("a temporary directory");
    write_failing_programs(stand_ins.path());
    let runs = stand_ins.path().join("runs");
    let answer = json!({
        "schemaVersion": 1,
        "accounts": [{"number": 1, "alias": "example-one", "usageStatus": "api_key"}],
    });
    // It answers in place of the run, so the tool is never run.
    write_script(
        &stand_ins.path().join("systemd-run"),
        &format!("echo run >>'{}'\nprintf '%s' '{answer}'\n", runs.display()),
    );
    let tool = stand_ins.path().join("cswap");
    write_script(&tool, "exit 1\n");
    let search_path = format!(
        "{}:{}",
        stand_ins.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let board = Board::serving_with(&[
        ("AGENT_BOARD_USAGE", "1"),
        (
            "AGENT_BOARD_USAGE_COMMAND",
            tool.to_str().expect("a UTF-8 path"),
        ),
        ("PATH", &search_path),
    ]);
    let read = wait_until(Duration::from_secs(10), || {
        board.sb(&["usage"]).stdout.starts_with("the board read")
    });
    assert!(read, "{:?}", board.sb(&["usage"]));

    for _ in 0..5 {
        let output = board.sb(&["usage"]);
        assert_eq!(output.code, Some(0), "{output:?}");
        assert!(
            output
                .stdout
                .ends_with("\nexample-one  an API key has no subscription limits\n"),
            "{output:?}"
        );
    }

    let started = fs::read_to_string(runs).expect("the runs");
    assert_eq!(started.lines().count(), 1);
}
