//! Paired devices, end to end with the real binary: the owner pairs, lists and revokes them, and a
//! device uses its token and opens terminals with tickets.
//!
//! No assertion message holds a code, a token or a ticket: a failed test must not print one.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{Board, FakeServer, Output, wait_until};
use crate::pty::{
    Asking, ControlView, LinkedWorld, PATIENCE, QUESTION, SCREEN_DRAWN, report_dir,
    screen_stand_in, terminal_by_name,
};

const NOT_RUNNING: &str = "the board server is not running, and this command does not start it";
const NO_OWNERS_CHANNEL: &str = "the board server does not take this command over the owner's \
                                 channel: update the board server or restart it";
const OWNERS_COMMANDS: [&[&str]; 4] = [
    &["pair"],
    &["devices"],
    &["devices", "revoke", "Phone"],
    &["callers"],
];
/// The close code of a server that ends a terminal, "going away".
const AWAY: u16 = 1001;

fn failed(message: &str) -> Output {
    Output {
        code: Some(1),
        stdout: String::new(),
        stderr: format!("agent-board: {message}\n"),
    }
}

/// What `agent-board pair` prints behind the link to the board at `address`, whose code is `code`.
fn link_and_qr_code(address: &str, code: &str) -> String {
    let link = format!("{address}#pair={code}");
    let drawing = QrCode::new(link.as_bytes())
        .expect("a link that fits a QR code")
        .render::<Dense1x2>()
        .build();
    format!("pairing link: {link}\n{drawing}\n")
}

/// The code that `agent-board pair` prints with `args` behind it, on a board without an https
/// address.
fn pairing_code(board: &Board, args: &[&str]) -> String {
    let mut line = vec!["pair"];
    line.extend_from_slice(args);
    let output = board.sb(&line);
    assert_eq!((output.code, output.stderr.as_str()), (Some(0), ""));
    let (code, rest) = output
        .stdout
        .strip_prefix("pairing code: ")
        .and_then(|text| text.split_once('\n'))
        .expect("a line with the code");
    let address = format!("http://127.0.0.1:{}/", board.port);
    let expected = format!(
        "it pairs one device, within 10 minutes\n{}a phone cannot open this link: set \
         AGENT_BOARD_HTTPS_ADDRESS to the board's https address\n",
        link_and_qr_code(&address, code)
    );
    // Compared without `assert_eq!`, which would print the code.
    assert!(
        rest == expected,
        "not the life, the link, its QR code and what is missing"
    );
    code.to_owned()
}

/// Redeems `code` over the port, as a new device does.
fn redeem(board: &Board, code: &str, name: Option<&str>) -> (u16, Value) {
    let mut body = json!({"code": code});
    if let Some(name) = name {
        body["name"] = name.into();
    }
    board
        .http("POST", "/api/pairing-codes/redeem", Some(&body))
        .expect("the board answers")
}

/// The device token of a device paired as `name`.
fn pair(board: &Board, name: &str) -> String {
    let code = pairing_code(board, &["--name", name]);
    let (status, reply) = redeem(board, &code, None);
    assert_eq!(status, 200);
    assert_eq!(reply["name"], name);
    text(&reply, "token")
}

fn text(reply: &Value, field: &str) -> String {
    reply[field].as_str().expect("a text").to_owned()
}

/// A request that carries the device token `token`.
fn as_device(
    board: &Board,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let authorization = format!("Bearer {token}");
    let headers = [
        ("Content-Type", "application/json"),
        ("Authorization", &*authorization),
    ];
    let body = body.map_or_default(Value::to_string);
    board
        .http_raw(method, path, &headers, &body)
        .expect("the board answers")
}

fn ticket(board: &Board, token: &str, terminal: &str) -> String {
    let request = json!({"terminal": terminal});
    let (status, reply) = as_device(
        board,
        token,
        "POST",
        "/api/terminal-tickets",
        Some(&request),
    );
    assert_eq!(status, 200);
    assert_eq!(reply["expiresInSeconds"], 30);
    text(&reply, "ticket")
}

fn session_terminal(sid: &str) -> String {
    format!("/api/sessions/{sid}/terminal")
}

fn open_with(board: &Board, terminal: &str, ticket: &str) -> ControlView {
    ControlView::try_connect_path(board.port, &format!("{terminal}?ticket={ticket}"))
        .expect("the terminal opens with its ticket")
        .joined()
}

/// The status with which the board refuses `ticket` for `terminal`.
fn refused_with(board: &Board, terminal: &str, ticket: &str) -> u16 {
    ControlView::try_connect_path(board.port, &format!("{terminal}?ticket={ticket}"))
        .err()
        .expect("the ticket is refused")
        .status
}

/// Checks that what `view` types reaches the program, which appends its input to `report`.
fn assert_types(view: &mut ControlView, key: u8, report: &Path) {
    view.send_input(&[key]);
    assert!(
        wait_until(PATIENCE, || fs::read(report)
            .is_ok_and(|typed| typed.contains(&key))),
        "the terminal takes no input"
    );
}

/// The files below `directory`, at any depth, that hold one of `secrets`.
fn files_with(directory: &Path, secrets: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).expect("a directory") {
        let entry = entry.expect("an entry");
        let kind = entry.file_type().expect("its type");
        if kind.is_dir() {
            found.extend(files_with(&entry.path(), secrets));
        } else if kind.is_file() {
            let bytes = match fs::read(entry.path()) {
                // The server replaces its files while it runs.
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                bytes => bytes.expect("a file"),
            };
            let holds = |secret: &&str| {
                bytes
                    .windows(secret.len())
                    .any(|part| part == secret.as_bytes())
            };
            if secrets.iter().any(holds) {
                found.push(entry.path().display().to_string());
            }
        }
    }
    found
}

#[test]
fn a_paired_device_is_paired_used_listed_and_revoked() {
    let board = Board::serving();
    assert_eq!(
        board.sb(&["devices"]),
        Output::of(0, "no device is paired\n")
    );

    let token = pair(&board, "Phone");
    let unused = board.sb(&["devices"]);
    assert_eq!(unused.code, Some(0), "{unused:?}");
    assert!(unused.stdout.starts_with("Phone  paired: 2"), "{unused:?}");
    assert!(unused.stdout.ends_with("  last use: never\n"), "{unused:?}");

    assert_eq!(as_device(&board, &token, "GET", "/api/board", None).0, 200);
    let used = board.sb(&["devices"]);
    assert!(used.stdout.starts_with("Phone  paired: 2"), "{used:?}");
    assert!(!used.stdout.contains("never"), "{used:?}");

    board.stop_serving();
    board.start_serving();
    assert_eq!(as_device(&board, &token, "GET", "/api/board", None).0, 200);

    assert_eq!(
        board.sb(&["devices", "revoke", "Phone"]),
        Output::of(0, "revoked: Phone\n")
    );
    assert_eq!(as_device(&board, &token, "GET", "/api/board", None).0, 401);
    assert_eq!(
        board.sb(&["devices"]),
        Output::of(0, "no device is paired\n")
    );
    assert_eq!(
        board.sb(&["devices", "revoke", "Phone"]),
        failed("no paired device has this name")
    );
}

#[test]
fn a_pairing_link_names_the_https_address_and_nothing_is_missing() {
    let address = "https://desk.example-tailnet.ts.net/";
    let board = Board::serving_with(&[("AGENT_BOARD_HTTPS_ADDRESS", address)]);

    let output = board.sb(&["pair"]);

    assert_eq!((output.code, output.stderr.as_str()), (Some(0), ""));
    let (code, rest) = output
        .stdout
        .strip_prefix("pairing code: ")
        .and_then(|text| text.split_once('\n'))
        .expect("a line with the code");
    let expected = format!(
        "it pairs one device, within 10 minutes\n{}",
        link_and_qr_code(address, code)
    );
    assert!(
        rest == expected,
        "not the life, the link and its QR code alone"
    );
}

#[test]
fn a_pairing_code_is_good_once_and_not_after_a_restart() {
    let board = Board::serving();
    let code = pairing_code(&board, &[]);
    let (status, reply) = redeem(&board, &code, Some("Tablet"));
    assert_eq!((status, &reply["name"]), (200, &json!("Tablet")));
    assert_eq!(redeem(&board, &code, None).0, 403);

    let dropped = pairing_code(&board, &[]);
    board.stop_serving();
    board.start_serving();

    assert_eq!(redeem(&board, &dropped, None).0, 403);
    let listed = board.sb(&["devices"]);
    assert_eq!(listed.stdout.lines().count(), 1, "{listed:?}");
}

#[test]
fn no_command_for_paired_devices_starts_a_server() {
    let board = Board::new();

    for args in OWNERS_COMMANDS {
        assert_eq!(board.sb(args), failed(NOT_RUNNING), "{args:?}");
    }

    assert!(!board.answers());
}

#[test]
fn a_server_without_the_owners_channel_pairs_no_device_and_is_to_be_updated_or_restarted() {
    let parent = TempDir::new().expect("a temporary directory");
    let missing = parent.path().join("missing");
    let missing = missing.to_str().expect("a UTF-8 path");
    let board = Board::serving_with(&[("AGENT_BOARD_RUNTIME_DIR", missing)]);

    for args in OWNERS_COMMANDS {
        assert_eq!(board.sb(args), failed(NO_OWNERS_CHANNEL), "{args:?}");
    }
}

#[test]
fn a_server_that_knows_no_paired_devices_is_to_be_updated_or_restarted() {
    let board = Board::without_service();
    let unknown = (404, json!({"error": "nothing at this path"}));
    let _server = FakeServer::start(board.port, vec![unknown; OWNERS_COMMANDS.len()]);

    for args in OWNERS_COMMANDS {
        assert_eq!(board.sb(args), failed(NO_OWNERS_CHANNEL), "{args:?}");
    }
}

#[test]
fn no_control_character_of_a_paired_device_reaches_the_terminal() {
    let board = Board::without_service();
    let device = json!({
        "name": "a\u{1b}[2Jb\nc",
        "pairedOn": "2026-07-14",
        "lastUse": null,
    });
    let _server = FakeServer::start(
        board.port,
        vec![
            (200, json!({"devices": [device]})),
            (200, json!({"name": "a\u{1b}[2Jb"})),
            (404, json!({"error": "no\u{1b}[2J device"})),
        ],
    );

    assert_eq!(
        board.sb(&["devices"]),
        Output::of(0, "a [2Jb c  paired: 2026-07-14  last use: never\n")
    );
    assert_eq!(
        board.sb(&["devices", "revoke", "x"]),
        Output::of(0, "revoked: a [2Jb\n")
    );
    assert_eq!(
        board.sb(&["devices", "revoke", "x"]),
        failed("no [2J device")
    );
}

#[test]
fn a_terminal_ticket_opens_the_terminal_of_a_session_once() {
    let world = LinkedWorld::new();
    let reports = report_dir();
    let report = reports.path().join("input");
    let session = world.launch("harbor", &screen_stand_in(&report), &[]);
    session.terminal.wait_for(SCREEN_DRAWN.as_bytes());
    let token = pair(&world.board, "Phone");
    let terminal = session_terminal(&session.sid);
    let once = ticket(&world.board, &token, &terminal);

    let mut view = open_with(&world.board, &terminal, &once);

    assert_types(&mut view, b'x', &report);
    assert_eq!(refused_with(&world.board, &terminal, &once), 403);
    let elsewhere = ticket(&world.board, &token, &session_terminal("other"));
    assert_eq!(refused_with(&world.board, &terminal, &elsewhere), 403);
    assert_types(&mut view, b'y', &report);
}

#[test]
fn a_terminal_ticket_opens_the_terminal_of_a_starting_session_once() {
    let asking = Asking::start();
    let board = asking.board();
    let token = pair(board, "Phone");
    let terminal = terminal_by_name(&asking.name);
    let once = ticket(board, &token, &terminal);

    let mut view = open_with(board, &terminal, &once);

    view.wait_for_bytes(QUESTION.as_bytes());
    assert_eq!(refused_with(board, &terminal, &once), 403);

    let revoked = board.sb(&["devices", "revoke", "Phone"]);
    assert_eq!(revoked.code, Some(0), "{revoked:?}");
    assert_eq!(view.wait_for_close(), Some(AWAY));
    let _unticketed = asking.open_by_name();
}

#[test]
fn revoking_a_paired_device_closes_the_terminals_it_opened_and_no_other() {
    let world = LinkedWorld::new();
    let board = &world.board;
    let reports = report_dir();
    let report = reports.path().join("input");
    let session = world.launch("harbor", &screen_stand_in(&report), &[]);
    session.terminal.wait_for(SCREEN_DRAWN.as_bytes());
    let terminal = session_terminal(&session.sid);
    let phone = pair(board, "Phone");
    let tablet = pair(board, "Tablet");
    let mut of_the_phone = open_with(board, &terminal, &ticket(board, &phone, &terminal));
    let mut of_the_tablet = open_with(board, &terminal, &ticket(board, &tablet, &terminal));
    let mut unticketed = ControlView::connect(board.port, &session.sid).joined();
    let unused = ticket(board, &phone, &terminal);

    let revoked = board.sb(&["devices", "revoke", "Phone"]);

    assert_eq!(revoked, Output::of(0, "revoked: Phone\n"));
    assert_eq!(of_the_phone.wait_for_close(), Some(AWAY));
    assert_eq!(refused_with(board, &terminal, &unused), 403);
    assert_types(&mut of_the_tablet, b'x', &report);
    assert_types(&mut unticketed, b'y', &report);
}

#[test]
fn no_secret_of_a_paired_device_is_in_the_state_directory_or_a_log() {
    let world = LinkedWorld::new();
    let board = &world.board;
    let reports = report_dir();
    let session = world.launch(
        "harbor",
        &screen_stand_in(&reports.path().join("input")),
        &[],
    );
    session.terminal.wait_for(SCREEN_DRAWN.as_bytes());
    let terminal = session_terminal(&session.sid);
    let code = pairing_code(board, &["--name", "Phone"]);
    let (status, reply) = redeem(board, &code, None);
    assert_eq!(status, 200);
    let token = text(&reply, "token");
    assert_eq!(redeem(board, &code, None).0, 403);
    let spent = ticket(board, &token, &terminal);
    let mut view = open_with(board, &terminal, &spent);
    assert_eq!(refused_with(board, &terminal, &spent), 403);
    let unused = ticket(board, &token, &terminal);
    let waiting = pairing_code(board, &[]);
    let bare_code = code.replace('-', "");
    let bare_waiting = waiting.replace('-', "");
    let secrets = [
        &*code,
        &*bare_code,
        &*waiting,
        &*bare_waiting,
        &*token,
        &*spent,
        &*unused,
    ];
    let assert_kept = || {
        assert_eq!(files_with(board.state(), &secrets), [""; 0]);
        assert_eq!(files_with(&board.home().join("private"), &secrets), [""; 0]);
        let log = board.server_log();
        assert!(!secrets.iter().any(|secret| log.contains(secret)));
    };

    assert_kept();
    board.sb_ok(&["devices", "revoke", "Phone"]);
    assert_eq!(view.wait_for_close(), Some(AWAY));
    assert_eq!(as_device(board, &token, "GET", "/api/board", None).0, 401);
    assert_kept();
    board.stop_serving();
    assert_kept();

    for kind in ["device_paired", "device_revoked"] {
        let events = board.events(Some(kind));
        assert_eq!(events.len(), 1, "{kind}");
        let fields: Vec<&String> = events[0].as_object().expect("an event").keys().collect();
        assert_eq!(fields.len(), 3, "{kind} has {fields:?}");
        assert_eq!(events[0]["device"], "Phone");
    }
}
