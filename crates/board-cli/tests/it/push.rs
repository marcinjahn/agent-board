//! `agent-board push` run as the user runs it, against a server with a state and a private
//! directory of its own, and against stand-ins that answer its routes.
//!
//! The server the binary runs has the real sender, so no test here asks it to send while it holds
//! a subscription: what became of a send is answered by a stand-in.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use board_core::private_directory::PrivateDirectory;
use serde_json::{Value, json};

use crate::common::{Board, FakeServer, Output};

const PUSH_ON: (&str, &str) = ("AGENT_BOARD_PUSH_NOTIFICATIONS", "1");

pub const ID: &str = "AAAAAAAAAAAAAAAAAAAAAA";
/// An id may start with a hyphen.
const HYPHEN_ID: &str = "-AAAAAAAAAAAAAAAAAAAAA";
const PUSH_TOKEN: &str = "made-up-push-token";
/// The generator of P-256, a point everybody knows.
const P256DH: &str =
    "BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU";
const AUTH: &str = "BwcHBwcHBwcHBwcHBwcHBw";
const BOARD_NAME: &str = "mypc.tail1234.ts.net";

const VERBS: [&[&str]; 4] = [
    &["push", "list"],
    &["push", "status"],
    &["push", "test"],
    &["push", "remove", ID],
];

fn failed(message: &str) -> Output {
    Output {
        code: Some(1),
        stdout: String::new(),
        stderr: format!("agent-board: {message}\n"),
    }
}

pub fn store_subscription(board: &Board) {
    let stored = json!({
        "version": 1,
        "subscriptions": [{
            "id": ID,
            "endpoint": format!("https://web.push.apple.com/{PUSH_TOKEN}"),
            "p256dh": P256DH,
            "auth": AUTH,
            "needsYou": true,
            "turnEnded": false,
            "origin": format!("https://{BOARD_NAME}"),
            "createdAt": "2026-12-01T10:00:00.000Z",
            "browser": "safari",
        }],
    });
    PrivateDirectory::new(board.home().join("private"))
        .write("push-subscriptions.json", stored.to_string().as_bytes())
        .expect("the subscription is stored");
}

/// The host route's answer with push notifications on and these subscriptions.
fn host(subscriptions: &Value) -> (u16, Value) {
    (
        200,
        json!({
            "on": true,
            "canSend": true,
            "presence": "at the host",
            "signal": "made-up signal",
            "awayAfterSeconds": 90,
            "subscriptions": subscriptions,
        }),
    )
}

fn device(id: &str, last_send: &Value) -> Value {
    json!({
        "id": id,
        "service": "fcm.googleapis.com",
        "browser": "chrome",
        "origin": format!("https://{BOARD_NAME}"),
        "createdAt": "2026-12-01T10:00:00.000Z",
        "needsYou": false,
        "turnEnded": true,
        "reports": false,
        "lastSend": last_send,
    })
}

#[test]
fn with_push_off_status_says_why_and_a_test_is_refused() {
    let board = Board::serving();

    assert_eq!(
        board.sb(&["push", "status"]),
        Output::of(
            0,
            "push notifications: off: the setting is not on\n\
             presence: not watched while push notifications are off\n\
             away after: 120 s without input\n\
             subscriptions: 0 of 8\n"
        )
    );
    assert_eq!(
        board.sb(&["push", "list"]),
        Output::of(0, "no device is subscribed\n")
    );
    assert_eq!(
        board.sb(&["push", "test"]),
        failed("push notifications are off: the setting is not on")
    );
    assert_eq!(
        board.sb(&["push", "remove", ID]),
        failed("no push subscription has this id")
    );
}

#[test]
fn without_an_idle_signal_status_says_the_user_counts_as_away() {
    let board = Board::serving_with(&[PUSH_ON]);

    assert_eq!(
        board.sb(&["push", "status"]),
        Output::of(
            0,
            "push notifications: on\n\
             presence signal: none, so you count as away\n\
             you are: away\n\
             away after: 120 s without input\n\
             subscriptions: 0 of 8\n"
        )
    );
    assert_eq!(
        board.sb(&["push", "remove", HYPHEN_ID]),
        failed("no push subscription has this id")
    );
}

#[test]
fn a_stored_subscription_is_shown_without_its_secrets_and_can_be_removed() {
    let board = Board::serving();
    store_subscription(&board);
    let line = format!(
        "{ID}  web.push.apple.com  safari  needs you: on  turn ended: off  \
         reports: on  last send: none since the server started"
    );

    let list = board.sb(&["push", "list"]);
    let status = board.sb(&["push", "status"]);
    let test_one = board.sb(&["push", "test", ID]);
    let test_all = board.sb(&["push", "test"]);
    let unknown = board.sb(&["push", "remove", HYPHEN_ID]);

    assert_eq!(
        list,
        Output::of(0, &format!("{line}  origin: https://{BOARD_NAME}\n"))
    );
    assert!(
        status
            .stdout
            .ends_with(&format!("subscriptions: 1 of 8\n{line}\n")),
        "{status:?}"
    );
    assert!(!status.stdout.contains(BOARD_NAME), "{status:?}");
    for output in [&list, &status, &test_one, &test_all, &unknown] {
        for secret in [PUSH_TOKEN, P256DH, AUTH] {
            assert!(!output.stdout.contains(secret), "{output:?}");
            assert!(!output.stderr.contains(secret), "{output:?}");
        }
    }

    assert_eq!(
        board.sb(&["push", "remove", ID]),
        Output::of(
            0,
            &format!(
                "removed {ID}\nA device whose switch is still on subscribes again when it next \
                 opens the board.\n"
            )
        )
    );
    assert_eq!(
        board.sb(&["push", "list"]),
        Output::of(0, "no device is subscribed\n")
    );
}

#[test]
fn subscriptions_that_cannot_be_read_are_not_shown_as_none() {
    let private = tempfile::tempdir().expect("a temporary directory");
    PrivateDirectory::new(private.path().join("private"))
        .write("push-subscriptions.json", PUSH_TOKEN.as_bytes())
        .expect("the file is written");
    let directory = private.path().join("private");
    let directory = directory.to_str().expect("a UTF-8 path");
    let board = Board::serving_with(&[PUSH_ON, ("AGENT_BOARD_PRIVATE_DIR", directory)]);

    let status = board.sb(&["push", "status"]);
    let list = board.sb(&["push", "list"]);

    let why = "is not a list of push subscriptions this board can read";
    assert_eq!(status.code, Some(0), "{status:?}");
    assert!(status.stdout.contains(why), "{status:?}");
    assert!(
        status.stdout.ends_with("subscriptions: cannot be read\n"),
        "{status:?}"
    );
    assert_eq!(list.code, Some(1), "{list:?}");
    assert_eq!(list.stdout, "");
    assert!(
        list.stderr
            .starts_with("agent-board: the subscriptions cannot be read: "),
        "{list:?}"
    );
    assert!(list.stderr.contains(why), "{list:?}");
    for output in [&status, &list] {
        assert!(!output.stdout.contains(PUSH_TOKEN), "{output:?}");
        assert!(!output.stderr.contains(PUSH_TOKEN), "{output:?}");
    }
}

#[test]
fn status_and_list_show_the_presence_and_the_last_send_of_each_device_also_in_a_cage() {
    let board = Board::without_service();
    let devices = json!([device(
        ID,
        &json!({"at": "2026-12-02T08:30:00.000Z", "result": "accepted"})
    )]);
    let _server = FakeServer::start(board.port, vec![host(&devices), host(&devices)]);
    let line = format!(
        "{ID}  fcm.googleapis.com  chrome  needs you: off  turn ended: on  \
         reports: off  last send: 2026-12-02T08:30:00.000Z accepted"
    );

    assert_eq!(
        board.sb_with(&["push", "status"], "", &[("AGENT_CAGE", "1")]),
        Output::of(
            0,
            &format!(
                "push notifications: on\n\
                 presence signal: made-up signal\n\
                 you are: at the host\n\
                 away after: 90 s without input\n\
                 subscriptions: 1 of 8\n\
                 {line}\n"
            )
        )
    );
    assert_eq!(
        board.sb(&["push", "list"]),
        Output::of(0, &format!("{line}  origin: https://{BOARD_NAME}\n"))
    );
}

#[test]
fn a_test_says_what_became_of_each_send_and_fails_when_none_was_accepted() {
    let board = Board::without_service();
    let accepted = json!({"id": ID, "accepted": true, "result": "accepted"});
    let refused = json!({
        "id": HYPHEN_ID,
        "accepted": false,
        "result": "no connection to the push service",
    });
    let server = FakeServer::start(
        board.port,
        vec![
            (200, json!({"results": [accepted, refused.clone()]})),
            (200, json!({"results": [refused]})),
            (200, json!({"results": []})),
        ],
    );
    let refused_line = format!("{HYPHEN_ID}: no connection to the push service\n");

    assert_eq!(
        board.sb(&["push", "test"]),
        Output::of(0, &format!("{ID}: accepted\n{refused_line}"))
    );
    assert_eq!(
        board.sb(&["push", "test", HYPHEN_ID]),
        Output::of(1, &refused_line)
    );
    assert_eq!(
        board.sb(&["push", "test"]),
        failed("no device is subscribed")
    );

    let route = || "/api/push/test".to_owned();
    assert_eq!(
        server.requests(),
        [
            (route(), json!({})),
            (route(), json!({"id": HYPHEN_ID})),
            (route(), json!({})),
        ]
    );
}

#[test]
fn a_server_older_than_the_command_is_to_be_updated() {
    let board = Board::without_service();
    let unknown = (404, json!({"error": "nothing at /api/push"}));
    let _server = FakeServer::start(board.port, vec![unknown; VERBS.len()]);

    for args in VERBS {
        assert_eq!(
            board.sb(args),
            failed("the board server is older than this command: update the board"),
            "{args:?}"
        );
    }
}

#[test]
fn no_verb_starts_a_server_that_is_not_running() {
    let board = Board::new();

    for args in VERBS {
        assert_eq!(
            board.sb(args),
            failed("the board server is not running, and this command does not start it"),
            "{args:?}"
        );
    }
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
    assert!(!board.answers());
}
