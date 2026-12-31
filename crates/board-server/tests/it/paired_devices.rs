//! Paired devices through the routes: pairing codes, device tokens and terminal tickets, and whom
//! each route answers.
//!
//! No assertion message holds a code, a token or a ticket: a failed test must not print one.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST, ORIGIN};
use axum::http::{Method, StatusCode};
use board_core::listen::{HttpsAddress, ListenAddresses};
use board_server::test_support::PairingClockByHand;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use futures_util::SinkExt;
use qrcode::QrCode;
use qrcode::render::svg;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::{TcpStream, UnixListener, UnixStream};
use tokio::time::timeout;
use tokio_tungstenite::client_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::{Error as WebSocketError, Message as PageMessage};

use crate::common::lifeline;
use crate::common::{Harness, Reply, Served, capture_logs, logged, page_build_names};

const CODES: &str = "/api/pairing-codes";
const REDEEM: &str = "/api/pairing-codes/redeem";
const DEVICES: &str = "/api/devices";
const REVOKE: &str = "/api/devices/revoke";
const TICKETS: &str = "/api/terminal-tickets";
const TERMINAL: &str = "/api/sessions/s/terminal";
const OTHER_TERMINAL: &str = "/api/sessions/other/terminal";
const TERMINAL_BY_NAME: &str = "/api/start/work/terminal";

const OWN_HOST: &str = "127.0.0.1:47433";
const OWN_ORIGIN: &str = "http://127.0.0.1:47433";

const SESSION_KEY: &str = "abs_example";
const WRONG_TOKEN: &str = "abd_example";
const NO_CREDENTIAL: &str = "this needs the device token of a paired device";
const NOT_FOR_A_SESSION: &str = "this is not for a session";
const FOR_A_DEVICE_ONLY: &str = "this is for a paired device only";
const NOT_PAIRED: &str = "this device is not paired with this board; pair it again";
const INVALID_CODE: &str = "this pairing code is wrong, used or expired; check it, or make a new \
                            one with `agent-board pair`";
const TOO_MANY_WRONG_TRIES: &str = "a wrong pairing code was entered too often, so every code has \
                                    ended; make a new one with `agent-board pair`";
const INVALID_TICKET: &str = "this terminal ticket is wrong, used or expired, or is for another \
                              terminal";
const NO_PRIVATE_DIRECTORY: &str = "this board has no private directory, which it needs for \
                                    paired devices; set AGENT_BOARD_PRIVATE_DIR and restart the \
                                    board server";
const NO_SUCH_DEVICE: &str = "no paired device has this name";

/// Who sends a request.
#[derive(Debug, Clone, Copy)]
enum Sender<'a> {
    /// Over the port, with this token if any.
    Port(Option<&'a str>),
    /// Over the owner's channel, with this token if any.
    OwnersChannel(Option<&'a str>),
}

const NOBODY: Sender = Sender::Port(None);
const OWNER: Sender = Sender::OwnersChannel(None);

const fn device(token: &str) -> Sender<'_> {
    Sender::Port(Some(token))
}

async fn ask(
    board: &Harness,
    sender: Sender<'_>,
    method: Method,
    path: &str,
    body: Option<&Value>,
) -> Reply {
    let (Sender::Port(token) | Sender::OwnersChannel(token)) = sender;
    let mut request = board.request(method, path);
    if let Some(token) = token {
        request = request.header(AUTHORIZATION, format!("Bearer {token}"));
    }
    let request = match body {
        Some(body) => request
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .expect("a request");
    match sender {
        Sender::Port(_) => board.send(request).await,
        Sender::OwnersChannel(_) => board.send_over_owners_channel(request).await,
    }
}

async fn post(board: &Harness, sender: Sender<'_>, path: &str, body: &Value) -> Reply {
    ask(board, sender, Method::POST, path, Some(body)).await
}

async fn get(board: &Harness, sender: Sender<'_>, path: &str) -> Reply {
    ask(board, sender, Method::GET, path, None).await
}

/// The text `field` of a reply that must be a success.
fn told(reply: &Reply, field: &str) -> String {
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()[field].as_str().expect("a text").to_owned()
}

async fn make_code(board: &Harness, sender: Sender<'_>, name: Option<&str>) -> String {
    let request = name.map_or_else(|| json!({}), |name| json!({"name": name}));
    let reply = post(board, sender, CODES, &request).await;
    let code = told(&reply, "code");
    assert_eq!(reply.json()["expiresInSeconds"], 600);
    code
}

#[tokio::test]
async fn without_an_https_address_a_pairing_link_names_loopback_and_has_no_qr_code() {
    let outer = TempDir::new().expect("a directory");
    let board = board_with_private(&outer.path().join("private"));

    let reply = post(&board, OWNER, CODES, &json!({})).await;

    let code = told(&reply, "code");
    let link = told(&reply, "link");
    // Compared without `assert_eq!`, which would print the code.
    assert!(
        link == format!("http://{OWN_HOST}/#pair={code}"),
        "not the link to the board's loopback address"
    );
    assert!(reply.json().get("qrCode").is_none());
}

#[tokio::test]
async fn with_an_https_address_a_pairing_link_and_its_qr_code_name_it() {
    let outer = TempDir::new().expect("a directory");
    let board = Harness::with_config(|config| {
        config.push.private_directory = Some(outer.path().join("private"));
        config.listen = ListenAddresses::default().with_https_address(Some(HttpsAddress::new(
            "desk.example.test".to_owned(),
            None,
        )));
    });

    let reply = post(&board, OWNER, CODES, &json!({})).await;

    let code = told(&reply, "code");
    let link = told(&reply, "link");
    assert!(
        link == format!("https://desk.example.test/#pair={code}"),
        "not the link to the HTTPS address"
    );
    let drawn = told(&reply, "qrCode");
    let expected = QrCode::new(link)
        .expect("a QR code")
        .render::<svg::Color>()
        .build();
    assert!(drawn.contains("<svg"));
    assert!(drawn == expected, "not the QR code of the link");
}

async fn redeem(board: &Harness, code: &str) -> Reply {
    post(board, NOBODY, REDEEM, &json!({"code": code})).await
}

/// The device token of a device paired as `name`.
async fn pair(board: &Harness, name: &str) -> String {
    let code = make_code(board, OWNER, Some(name)).await;
    told(&redeem(board, &code).await, "token")
}

async fn make_ticket(board: &Harness, token: &str, terminal: &str) -> String {
    let request = json!({"terminal": terminal});
    let reply = post(board, device(token), TICKETS, &request).await;
    let ticket = told(&reply, "ticket");
    assert_eq!(reply.json()["expiresInSeconds"], 30);
    ticket
}

async fn revoke(board: &Harness, name: &str) -> Reply {
    post(board, OWNER, REVOKE, &json!({"name": name})).await
}

async fn names(board: &Harness) -> Vec<String> {
    let reply = get(board, OWNER, DEVICES).await;
    assert_eq!(reply.status, StatusCode::OK);
    let devices = reply.json()["devices"].take();
    let devices = devices.as_array().expect("the devices");
    devices
        .iter()
        .map(|device| device["name"].as_str().expect("a name").to_owned())
        .collect()
}

fn assert_refused(reply: &Reply, status: StatusCode, error: &str) {
    assert_eq!((reply.status, reply.error()), (status, error.to_owned()));
}

/// A board that keeps its private directory outside its state directory, in `directory`.
fn board_with_private(directory: &Path) -> Harness {
    Harness::with_config(|config| config.push.private_directory = Some(directory.to_owned()))
}

/// The request to upgrade the terminal at `path`.
fn upgrade_request(served: &Served, path: &str, token: Option<&str>, origin: &str) -> Request {
    let address = served.address();
    let mut request = format!("ws://{address}{path}")
        .into_client_request()
        .expect("an upgrade request");
    let headers = request.headers_mut();
    headers.insert(HOST, OWN_HOST.parse().expect("a host header"));
    headers.insert(ORIGIN, origin.parse().expect("an origin header"));
    if let Some(token) = token {
        let bearer = format!("Bearer {token}").parse().expect("a token header");
        headers.insert(AUTHORIZATION, bearer);
    }
    request
}

/// The answer to an upgrade of the terminal at `path`, which no session host is behind.
async fn refused_upgrade(
    served: &Served,
    path: &str,
    token: Option<&str>,
    origin: &str,
) -> (StatusCode, String) {
    let request = upgrade_request(served, path, token, origin);
    let stream = TcpStream::connect(served.address())
        .await
        .expect("connected");
    match client_async(request, stream).await {
        Err(WebSocketError::Http(response)) => {
            let body = response.body().as_deref().expect("a body");
            let body: Value = serde_json::from_slice(body).expect("a JSON body");
            let error = body["error"].as_str().expect("an error reply");
            (response.status(), error.to_owned())
        }
        Err(error) => panic!("no reply to the upgrade request: {error}"),
        Ok(_) => panic!("the upgrade was accepted"),
    }
}

async fn open(served: &Served, terminal: &str, ticket: Option<&str>) -> (StatusCode, String) {
    let path = ticket.map_or_else(
        || terminal.to_owned(),
        |ticket| format!("{terminal}?ticket={ticket}"),
    );
    refused_upgrade(served, &path, None, OWN_ORIGIN).await
}

fn invalid_ticket() -> (StatusCode, String) {
    (StatusCode::FORBIDDEN, INVALID_TICKET.to_owned())
}

/// Gives the board a session `s` that no terminal is linked to.
fn write_session(board: &Harness) {
    board.write_board(
        "s",
        &json!({
            "version": 1,
            "seq": 3,
            "session": {"title": "Work"},
            "items": {},
            "deliveries": {},
        }),
    );
}

/// The files below `directory`, at any depth, that hold one of `secrets`.
fn files_with(directory: &Path, secrets: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).expect("a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(files_with(&path, secrets));
        } else {
            let bytes = match fs::read(&path) {
                // The board replaces its files while it runs.
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                bytes => bytes.expect("a file"),
            };
            let text = String::from_utf8_lossy(&bytes);
            if secrets.iter().any(|secret| text.contains(secret)) {
                found.push(path);
            }
        }
    }
    found
}

#[tokio::test]
async fn each_route_of_the_paired_devices_answers_each_kind_of_caller_as_its_row_says() {
    const OK: StatusCode = StatusCode::OK;
    const UNAUTHORIZED: StatusCode = StatusCode::UNAUTHORIZED;
    const FORBIDDEN: StatusCode = StatusCode::FORBIDDEN;
    const NOT_FOUND: StatusCode = StatusCode::NOT_FOUND;
    let board = Harness::new();
    let token = pair(&board, "Phone").await;
    let no_credential = [
        ("nobody", NOBODY),
        ("an unrecognised value", Sender::Port(Some("example"))),
    ];
    let sessions = [
        ("a session", Sender::Port(Some(SESSION_KEY))),
        (
            "a session on the owner's channel",
            Sender::OwnersChannel(Some(SESSION_KEY)),
        ),
    ];
    let wrong = [
        ("a wrong token", device(WRONG_TOKEN)),
        (
            "a wrong token on the owner's channel",
            Sender::OwnersChannel(Some(WRONG_TOKEN)),
        ),
    ];

    let codes = json!({});
    let unknown = json!({"name": "Nobody"});
    let ticket = json!({"terminal": TERMINAL});
    for (method, path, body, of_a_device, of_the_owner) in [
        (Method::POST, CODES, Some(&codes), (OK, None), (OK, None)),
        (Method::GET, DEVICES, None, (OK, None), (OK, None)),
        (
            Method::POST,
            REVOKE,
            Some(&unknown),
            (NOT_FOUND, Some(NO_SUCH_DEVICE)),
            (NOT_FOUND, Some(NO_SUCH_DEVICE)),
        ),
        (
            Method::POST,
            TICKETS,
            Some(&ticket),
            (OK, None),
            (FORBIDDEN, Some(FOR_A_DEVICE_ONLY)),
        ),
    ] {
        let refusals = no_credential
            .iter()
            .map(|sender| (sender, (UNAUTHORIZED, Some(NO_CREDENTIAL))))
            .chain(
                sessions
                    .iter()
                    .map(|sender| (sender, (FORBIDDEN, Some(NOT_FOR_A_SESSION)))),
            )
            .chain(
                wrong
                    .iter()
                    .map(|sender| (sender, (UNAUTHORIZED, Some(NOT_PAIRED)))),
            );
        let served = [
            (&("a device", device(&token)), of_a_device),
            (&("the owner", OWNER), of_the_owner),
        ];
        for (&(who, sender), (status, error)) in refusals.chain(served) {
            let reply = ask(&board, sender, method.clone(), path, body).await;
            assert_eq!(reply.status, status, "{path} for {who}");
            if let Some(error) = error {
                assert_eq!(reply.error(), error, "{path} for {who}");
            }
        }
    }
}

#[tokio::test]
async fn a_pairing_code_is_redeemed_by_whoever_has_it() {
    let board = Harness::new();
    let token = pair(&board, "Phone").await;

    for sender in [
        NOBODY,
        OWNER,
        Sender::Port(Some("example")),
        Sender::Port(Some(SESSION_KEY)),
        device(&token),
    ] {
        let code = make_code(&board, OWNER, Some("Tablet")).await;
        let reply = post(&board, sender, REDEEM, &json!({"code": code})).await;
        assert_eq!(reply.status, StatusCode::OK);
    }

    let code = make_code(&board, OWNER, None).await;
    let refused = post(&board, device(WRONG_TOKEN), REDEEM, &json!({"code": code})).await;
    assert_refused(&refused, StatusCode::UNAUTHORIZED, NOT_PAIRED);
}

#[tokio::test]
async fn a_paired_device_is_known_listed_and_kept_over_a_restart_until_it_is_revoked() {
    let outer = TempDir::new().expect("a temporary directory");
    let private = outer.path().join("private");
    let board = board_with_private(&private);
    let token = pair(&board, "Phone").await;
    let unused = get(&board, OWNER, DEVICES).await.json();
    assert_eq!(unused["devices"][0]["name"], "Phone");
    assert_eq!(unused["devices"][0]["lastUse"], Value::Null);
    let day = unused["devices"][0]["pairedOn"].as_str().expect("a day");
    assert_eq!(day.len(), "2026-07-14".len(), "{day}");

    let board_reply = get(&board, device(&token), "/api/board").await;
    assert_eq!(board_reply.status, StatusCode::OK);
    let used = get(&board, device(&token), DEVICES).await.json();
    assert!(used["devices"][0]["lastUse"].is_string());
    // The device makes the code of the next one.
    let code = make_code(&board, device(&token), Some("Tablet")).await;
    let tablet = told(&redeem(&board, &code).await, "token");
    let dropped_code = make_code(&board, OWNER, None).await;
    write_session(&board);
    let dropped_ticket = make_ticket(&board, &token, TERMINAL).await;

    let restarted = board_with_private(&private);

    write_session(&restarted);
    for token in [&token, &tablet] {
        let reply = get(&restarted, device(token), "/api/board").await;
        assert_eq!(reply.status, StatusCode::OK);
    }
    assert_eq!(names(&restarted).await, ["Phone", "Tablet"]);
    assert_refused(
        &redeem(&restarted, &dropped_code).await,
        StatusCode::FORBIDDEN,
        INVALID_CODE,
    );
    let served = restarted.serve().await;
    assert_eq!(
        open(&served, TERMINAL, Some(&dropped_ticket)).await,
        invalid_ticket()
    );

    assert_eq!(revoke(&restarted, "Phone").await.json()["name"], "Phone");
    assert_refused(
        &get(&restarted, device(&token), "/api/board").await,
        StatusCode::UNAUTHORIZED,
        NOT_PAIRED,
    );
    assert_eq!(names(&restarted).await, ["Tablet"]);
    let again = board_with_private(&private);
    assert_eq!(names(&again).await, ["Tablet"]);
}

#[tokio::test]
async fn a_pairing_code_is_good_once_and_for_ten_minutes() {
    let clock = PairingClockByHand::new();
    let board = Harness::with_pairing_clock(&clock);
    let code = make_code(&board, OWNER, None).await;
    let late = make_code(&board, OWNER, None).await;

    // As a user may type it.
    let typed = code.replace('-', " ").to_lowercase();
    assert_eq!(redeem(&board, &typed).await.status, StatusCode::OK);
    let used = redeem(&board, &code).await;
    clock.advance(Duration::from_secs(600));
    let expired = redeem(&board, &late).await;
    let wrong = redeem(&board, "example").await;

    for refused in [used, expired, wrong] {
        assert_refused(&refused, StatusCode::FORBIDDEN, INVALID_CODE);
    }
    assert_eq!(names(&board).await.len(), 1);
}

#[tokio::test]
async fn ten_wrong_tries_end_every_pairing_code() {
    let board = Harness::new();
    let codes = [
        make_code(&board, OWNER, None).await,
        make_code(&board, OWNER, None).await,
    ];

    for _ in 0..9 {
        let refused = redeem(&board, "example").await;
        assert_refused(&refused, StatusCode::FORBIDDEN, INVALID_CODE);
    }
    let last = redeem(&board, "example").await;

    assert_refused(&last, StatusCode::FORBIDDEN, TOO_MANY_WRONG_TRIES);
    for code in &codes {
        let ended = redeem(&board, code).await;
        assert_refused(&ended, StatusCode::FORBIDDEN, INVALID_CODE);
    }
    let new = make_code(&board, OWNER, None).await;
    assert_eq!(redeem(&board, &new).await.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pairing_code_redeemed_by_two_at_once_pairs_one() {
    let board = Harness::new();
    let code = make_code(&board, OWNER, None).await;

    let (one, other) = tokio::join!(redeem(&board, &code), redeem(&board, &code));

    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::FORBIDDEN]);
    assert_eq!(names(&board).await.len(), 1);
}

#[tokio::test]
async fn a_token_of_no_paired_device_is_refused_everywhere_and_no_token_nowhere() {
    let board = Harness::new();
    write_session(&board);
    let asset = page_build_names()
        .into_iter()
        .find(|name| name.starts_with("assets/"))
        .expect("a file of the page build");
    let asset = format!("/{asset}");

    for path in ["/api/board", "/", "/health", &asset] {
        let refused = get(&board, device(WRONG_TOKEN), path).await;
        assert_refused(&refused, StatusCode::UNAUTHORIZED, NOT_PAIRED);
        for sender in [NOBODY, device("example"), device(SESSION_KEY)] {
            let reply = get(&board, sender, path).await;
            assert_eq!(reply.status, StatusCode::OK, "{path}");
        }
    }
    let unknown = get(&board, device(WRONG_TOKEN), "/api/nothing").await;
    assert_refused(&unknown, StatusCode::UNAUTHORIZED, NOT_PAIRED);

    let served = board.serve().await;
    for terminal in [TERMINAL, TERMINAL_BY_NAME] {
        assert_eq!(
            refused_upgrade(&served, terminal, Some(WRONG_TOKEN), OWN_ORIGIN).await,
            (StatusCode::UNAUTHORIZED, NOT_PAIRED.to_owned())
        );
        let without = open(&served, terminal, None).await;
        assert_ne!(without.0, StatusCode::UNAUTHORIZED);
        for token in ["example", SESSION_KEY] {
            assert_eq!(
                refused_upgrade(&served, terminal, Some(token), OWN_ORIGIN).await,
                without
            );
        }
    }
}

#[tokio::test]
async fn a_terminal_ticket_opens_its_own_terminal_once() {
    let board = Harness::new();
    write_session(&board);
    let token = pair(&board, "Phone").await;
    let served = board.serve().await;

    for terminal in [TERMINAL, TERMINAL_BY_NAME] {
        // The answer of the step after the ticket, as there is no session host.
        let let_through = open(&served, terminal, None).await;
        assert_ne!(let_through, invalid_ticket());
        let ticket = make_ticket(&board, &token, terminal).await;

        assert_eq!(open(&served, terminal, Some(&ticket)).await, let_through);
        assert_eq!(
            open(&served, terminal, Some(&ticket)).await,
            invalid_ticket()
        );

        let elsewhere = make_ticket(&board, &token, OTHER_TERMINAL).await;
        for _ in 0..2 {
            assert_eq!(
                open(&served, terminal, Some(&elsewhere)).await,
                invalid_ticket()
            );
        }
        for wrong in ["", "example", "abt_example"] {
            assert_eq!(open(&served, terminal, Some(wrong)).await, invalid_ticket());
        }
    }
}

#[tokio::test]
async fn a_terminal_ticket_is_looked_at_only_for_a_page_of_the_board() {
    let board = Harness::new();
    write_session(&board);
    let token = pair(&board, "Phone").await;
    let served = board.serve().await;
    let let_through = open(&served, TERMINAL, None).await;
    let ticket = make_ticket(&board, &token, TERMINAL).await;
    let path = format!("{TERMINAL}?ticket={ticket}");

    let foreign = refused_upgrade(&served, &path, None, "https://elsewhere.example").await;

    assert_eq!(
        foreign,
        (
            StatusCode::FORBIDDEN,
            "this page may not open the terminal".to_owned()
        )
    );
    assert_eq!(open(&served, TERMINAL, Some(&ticket)).await, let_through);
}

#[tokio::test]
async fn a_terminal_ticket_ends_after_thirty_seconds_and_with_its_device() {
    let clock = PairingClockByHand::new();
    let board = Harness::with_pairing_clock(&clock);
    write_session(&board);
    let phone = pair(&board, "Phone").await;
    let tablet = pair(&board, "Tablet").await;
    let served = board.serve().await;
    let let_through = open(&served, TERMINAL, None).await;

    let late = make_ticket(&board, &phone, TERMINAL).await;
    clock.advance(Duration::from_secs(30));
    assert_eq!(open(&served, TERMINAL, Some(&late)).await, invalid_ticket());

    let of_the_phone = make_ticket(&board, &phone, TERMINAL).await;
    let of_the_tablet = make_ticket(&board, &tablet, TERMINAL).await;
    assert_eq!(revoke(&board, "Phone").await.status, StatusCode::OK);
    assert_eq!(
        open(&served, TERMINAL, Some(&of_the_phone)).await,
        invalid_ticket()
    );
    assert_eq!(
        open(&served, TERMINAL, Some(&of_the_tablet)).await,
        let_through
    );
}

#[tokio::test]
async fn a_terminal_ticket_is_for_the_path_of_a_terminal_alone() {
    let board = Harness::new();
    let token = pair(&board, "Phone").await;

    for body in [
        json!({}),
        json!({"terminal": 1}),
        json!({"terminal": "/api/board"}),
        json!({"terminal": "/api/sessions/s/terminal?x=1"}),
    ] {
        let reply = post(&board, device(&token), TICKETS, &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
    }
}

/// Takes the next connection to the session host that `listener` plays, up to the join.
async fn joined_host(listener: &UnixListener) -> UnixStream {
    let (mut host, _) = listener.accept().await.expect("a connection");
    protocol::accept(&mut host, &Hello::new(Role::SessionHost))
        .await
        .expect("a handshake");
    let info = SessionInfo {
        name: "work".to_owned(),
        kind: SessionKind::Claude,
        location: SessionLocation::Host,
        directory: "/work".to_owned(),
        program_pid: 48211,
        session_host_pids: vec![48210, 1],
        size: Size { cols: 80, rows: 24 },
        viewers: Vec::new(),
        size_owner: None,
        takes_deliveries: true,
        resumed_start: None,
    };
    protocol::write_message(&mut host, &Message::SessionInfo(info))
        .await
        .expect("the session is described");
    let joined = protocol::read_message(&mut host).await.expect("a message");
    assert_eq!(joined, Some(Message::Join));
    host
}

#[tokio::test]
async fn a_revoked_device_ends_the_wait_within_a_second() {
    const PATIENCE: Duration = Duration::from_secs(5);
    /// How much later than due a loaded machine may be.
    const MARGIN: Duration = Duration::from_secs(1);
    let directory = TempDir::new().expect("a directory");
    let sockets = SocketDirectory::new(directory.path().join("sockets"));
    fs::create_dir(directory.path().join("sockets")).expect("a control-socket directory");
    let board = Harness::with_config(|config| {
        config.push.private_directory = Some(directory.path().join("private"));
        config.control_sockets = Some(directory.path().join("sockets"));
    });
    board.write_board(
        "s",
        &json!({
            "version": 1,
            "seq": 3,
            "session": {"title": "Work"},
            "items": {},
            "deliveries": {},
            "link": {"name": "work", "programPid": 48211, "location": "host", "cwd": "/work"},
        }),
    );
    let _lifeline = lifeline::hold(&board.path("lifelines/s"));
    let name: SessionName = "work".parse().expect("a session name");
    let _claim = sockets.claim(&name).expect("the name is free");
    let listener = UnixListener::bind(sockets.socket_path(&name)).expect("a socket");
    let served = board.serve().await;
    let token = pair(&board, "phone").await;
    let ticket = make_ticket(&board, &token, TERMINAL).await;
    let path = format!("{TERMINAL}?ticket={ticket}");
    let request = upgrade_request(&served, &path, None, OWN_ORIGIN);
    let stream = TcpStream::connect(served.address())
        .await
        .expect("connected");

    let (page, mut host) = tokio::join!(client_async(request, stream), joined_host(&listener));
    let Ok((mut page, _)) = page else {
        panic!("the page got no terminal");
    };
    page.send(PageMessage::binary(b"typed".to_vec()))
        .await
        .expect("input is sent");
    page.close(None).await.expect("the page goes");
    for expected in [Some(Message::Input(b"typed".to_vec())), None] {
        let received = timeout(PATIENCE, protocol::read_message(&mut host))
            .await
            .expect("in time")
            .expect("a message or the end");
        assert_eq!(received, expected);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let output = Message::Output(b"output".to_vec());
    protocol::write_message(&mut host, &output)
        .await
        .expect("the server waits for the session host");

    let reply = revoke(&board, "phone").await;
    assert_eq!(reply.status, StatusCode::OK);

    let closed = async {
        while protocol::write_message(&mut host, &output).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(1) + MARGIN, closed)
        .await
        .expect("the server closes the connection");
}

#[tokio::test]
async fn revoking_a_paired_device_ends_the_pairing_codes_it_made() {
    let board = Harness::new();
    let token = pair(&board, "Phone").await;
    let of_the_phone = make_code(&board, device(&token), None).await;
    let of_the_owner = make_code(&board, OWNER, None).await;

    assert_eq!(revoke(&board, "Phone").await.status, StatusCode::OK);

    assert_refused(
        &redeem(&board, &of_the_phone).await,
        StatusCode::FORBIDDEN,
        INVALID_CODE,
    );
    assert_eq!(redeem(&board, &of_the_owner).await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_board_without_a_private_directory_pairs_no_device_and_serves_the_rest() {
    let board = Harness::with_config(|config| config.push.private_directory = None);

    for (sender, path, body) in [
        (OWNER, CODES, json!({})),
        (NOBODY, REDEEM, json!({"code": "example"})),
        (OWNER, REVOKE, json!({"name": "Phone"})),
        (device(WRONG_TOKEN), TICKETS, json!({"terminal": TERMINAL})),
    ] {
        let reply = post(&board, sender, path, &body).await;
        assert_refused(&reply, StatusCode::CONFLICT, NO_PRIVATE_DIRECTORY);
    }
    let listed = get(&board, OWNER, DEVICES).await;
    assert_refused(&listed, StatusCode::CONFLICT, NO_PRIVATE_DIRECTORY);

    let served = get(&board, NOBODY, "/api/board").await;
    assert_eq!(served.status, StatusCode::OK);
    let refused = get(&board, device(WRONG_TOKEN), "/api/board").await;
    assert_refused(&refused, StatusCode::UNAUTHORIZED, NOT_PAIRED);
}

#[tokio::test]
async fn a_list_of_paired_devices_that_cannot_be_used_is_left_as_it_is() {
    for content in ["not a list", r#"{"version":2,"machines":[]}"#] {
        let outer = TempDir::new().expect("a temporary directory");
        let private = outer.path().join("private");
        let token = pair(&board_with_private(&private), "Phone").await;
        let file = private.join("paired-devices.json");
        fs::write(&file, content).expect("the list is replaced");

        let board = board_with_private(&private);

        let refused = post(&board, OWNER, CODES, &json!({})).await;
        assert_eq!(refused.status, StatusCode::CONFLICT);
        assert!(
            refused.error().contains("paired-devices.json"),
            "{}",
            refused.error()
        );
        assert_refused(
            &get(&board, device(&token), "/api/board").await,
            StatusCode::UNAUTHORIZED,
            NOT_PAIRED,
        );
        let served = get(&board, NOBODY, "/api/board").await;
        assert_eq!(served.status, StatusCode::OK);
        assert_eq!(fs::read_to_string(&file).expect("the list"), content);
    }
}

#[tokio::test]
async fn no_secret_of_a_paired_device_is_written_down() {
    capture_logs();
    let outer = TempDir::new().expect("a temporary directory");
    let private = outer.path().join("private");
    let board = board_with_private(&private);
    write_session(&board);
    let served = board.serve().await;
    let code = make_code(&board, OWNER, Some("Phone")).await;
    let token = told(&redeem(&board, &code).await, "token");
    assert_eq!(redeem(&board, &code).await.status, StatusCode::FORBIDDEN);
    let spent = make_ticket(&board, &token, TERMINAL).await;
    open(&served, TERMINAL, Some(&spent)).await;
    assert_eq!(
        open(&served, TERMINAL, Some(&spent)).await,
        invalid_ticket()
    );
    let unused = make_ticket(&board, &token, TERMINAL).await;
    let waiting = make_code(&board, device(&token), None).await;

    let file = private.join("paired-devices.json");
    let mode = |path: &Path| fs::metadata(path).expect("a file").permissions().mode() & 0o777;
    assert_eq!((mode(&private), mode(&file)), (0o700, 0o600));

    let (bare_code, bare_waiting) = (code.replace('-', ""), waiting.replace('-', ""));
    let secrets = [
        &*code,
        &*bare_code,
        &*waiting,
        &*bare_waiting,
        &*token,
        &*spent,
        &*unused,
    ];
    assert_eq!(files_with(&private, &secrets), Vec::<PathBuf>::new());
    assert_eq!(revoke(&board, "Phone").await.status, StatusCode::OK);
    let used_after = get(&board, device(&token), "/api/board").await;
    assert_eq!(used_after.status, StatusCode::UNAUTHORIZED);

    for directory in [board.dir.path(), &private] {
        assert_eq!(files_with(directory, &secrets), Vec::<PathBuf>::new());
    }
    let log = logged();
    assert!(!secrets.iter().any(|secret| log.contains(secret)));
    let events: Vec<Value> = board
        .events()
        .into_iter()
        .filter(|event| event["device"].is_string())
        .collect();
    let kinds: Vec<&Value> = events.iter().map(|event| &event["event"]).collect();
    assert_eq!(kinds, ["device_paired", "device_revoked"]);
    for event in &events {
        assert_eq!(event["device"], "Phone");
        assert_eq!(event.as_object().expect("an event").len(), 3);
    }
}
