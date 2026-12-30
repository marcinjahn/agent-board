//! The record of who called which route with which credential, read at `GET /api/callers`.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use board_session_host::protocol::{self, Hello, Message, Role};
use board_session_host::secret::{DeviceToken, SessionKey};
use board_session_host::socket_dir::{NameClaim, SessionName, SocketDirectory};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

use crate::common::{Harness, PORT, Reply};

const PAGE: &[(&str, &str)] = &[("sec-fetch-site", "same-origin")];
const COMMAND_LINE: &[(&str, &str)] = &[("user-agent", "ureq/3.0.0")];
const USERSCRIPT: &[(&str, &str)] = &[("origin", "https://github.com")];
const OTHER: &[(&str, &str)] = &[("user-agent", "curl/8.0.0")];

/// A row as the tests compare it: route, credential, program, whether refused, and count.
type Row = (String, String, String, String, u64);

fn row(route: &str, credential: &str, program: &str, refused: &str, count: u64) -> Row {
    (
        route.to_owned(),
        credential.to_owned(),
        program.to_owned(),
        refused.to_owned(),
        count,
    )
}

pub(crate) fn bearer(secret: &str) -> String {
    format!("Bearer {secret}")
}

/// A GET over the port with `headers`, showing `secret` if there is one.
async fn get(board: &Harness, path: &str, secret: Option<&str>, headers: &[(&str, &str)]) -> Reply {
    let mut request = board.request(Method::GET, path);
    if let Some(secret) = secret {
        request = request.header(AUTHORIZATION, bearer(secret));
    }
    for &(name, value) in headers {
        request = request.header(name, value);
    }
    board
        .send(request.body(Body::empty()).expect("a request"))
        .await
}

async fn get_as_owner(board: &Harness, path: &str, headers: &[(&str, &str)]) -> Reply {
    let mut request = board.request(Method::GET, path);
    for &(name, value) in headers {
        request = request.header(name, value);
    }
    board
        .send_over_owners_channel(request.body(Body::empty()).expect("a request"))
        .await
}

async fn record(board: &Harness) -> Value {
    let reply = get_as_owner(board, "/api/callers", COMMAND_LINE).await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()
}

async fn rows(board: &Harness) -> Vec<Row> {
    let text = |row: &Value, field: &str| row[field].as_str().expect("a text").to_owned();
    record(board).await["rows"]
        .as_array()
        .expect("the rows")
        .iter()
        .map(|row| {
            (
                text(row, "route"),
                text(row, "credential"),
                text(row, "program"),
                text(row, "refused"),
                row["count"].as_u64().expect("a count"),
            )
        })
        .collect()
}

/// The rows once all of `expected` are among them: a request with a session key is counted apart
/// from the request, so it may come a moment later.
async fn rows_with(board: &Harness, expected: &[Row]) -> Vec<Row> {
    let mut held = rows(board).await;
    for _ in 0..200 {
        if expected.iter().all(|row| held.contains(row)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        held = rows(board).await;
    }
    for row in expected {
        assert!(held.contains(row), "{row:?} is not among {held:?}");
    }
    held
}

/// A board with a private directory and one with control sockets, for every credential.
struct Desk {
    board: Harness,
    _private: TempDir,
    _sockets: TempDir,
    directory: SocketDirectory,
}

/// A stand-in session host that holds a session key and tells its digest.
pub(crate) struct Host {
    pub(crate) key: SessionKey,
    serving: JoinHandle<()>,
    _claim: NameClaim,
}

impl Host {
    pub(crate) fn serve(directory: &SocketDirectory, name: &str) -> Self {
        let name: SessionName = name.parse().expect("a session name");
        let key = SessionKey::random().expect("a session key");
        let digest = key.digest();
        let claim = directory.claim(&name).expect("a free name");
        let listener = UnixListener::bind(directory.socket_path(&name)).expect("a control socket");
        let serving = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                if protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                    .await
                    .is_ok()
                {
                    let message = Message::SessionKey { digest };
                    let _ = protocol::write_message(&mut stream, &message).await;
                }
            }
        });
        Self {
            key,
            serving,
            _claim: claim,
        }
    }

    /// Ends it as a session host ends, which leaves neither its socket nor its claim.
    pub(crate) async fn end(mut self, directory: &SocketDirectory, name: &SessionName) {
        self.serving.abort();
        let _ = (&mut self.serving).await;
        fs::remove_file(directory.socket_path(name)).expect("the control socket goes away");
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

impl Desk {
    fn new() -> Self {
        let private = tempfile::tempdir().expect("a place for the private directory");
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        // The board makes it itself, as it takes none that others can read.
        let private_path = private.path().join("private");
        let sockets_path = sockets.path().to_owned();
        let board = Harness::with_config(|config| {
            config.push.private_directory = Some(private_path);
            config.control_sockets = Some(sockets_path);
        });
        let directory = SocketDirectory::new(sockets.path().to_owned());
        Self {
            board,
            _private: private,
            _sockets: sockets,
            directory,
        }
    }

    fn host(&self, name: &str) -> Host {
        Host::serve(&self.directory, name)
    }

    /// Writes the board of `sid`, linked to the session host `name`.
    fn tab(&self, sid: &str, name: &str) {
        self.board.write_board(
            sid,
            &json!({
                "version": 1,
                "seq": 1,
                "session": {"title": "Work", "archived": false},
                "items": {},
                "deliveries": {},
                "link": {
                    "name": name,
                    "programPid": 1,
                    "location": "host",
                    "cwd": "/home/user/code/api",
                },
            }),
        );
    }

    async fn pair(&self) -> String {
        pair(&self.board).await
    }
}

/// The device token of a newly paired device.
pub(crate) async fn pair(board: &Harness) -> String {
    let code = board
        .post_over_owners_channel("/api/pairing-codes", &json!({"name": "Phone"}))
        .await
        .json()["code"]
        .as_str()
        .expect("a code")
        .to_owned();
    let reply = board
        .post("/api/pairing-codes/redeem", &json!({"code": code}))
        .await;
    reply.json()["token"].as_str().expect("a token").to_owned()
}

#[tokio::test]
async fn each_credential_and_each_kind_of_program_is_counted_by_itself() {
    let desk = Desk::new();
    let host = desk.host("own");
    desk.tab("s", "own");
    let token = desk.pair().await;

    get(&desk.board, "/api/board", None, PAGE).await;
    get(&desk.board, "/api/board", Some(&token), USERSCRIPT).await;
    get_as_owner(&desk.board, "/api/usage", COMMAND_LINE).await;
    get_as_owner(&desk.board, "/api/waiting", COMMAND_LINE).await;
    for _ in 0..2 {
        get(
            &desk.board,
            "/api/sessions/s",
            Some(host.key.expose()),
            OTHER,
        )
        .await;
    }

    rows_with(
        &desk.board,
        &[
            row("GET /api/board", "nothing", "page", "yes", 1),
            row("GET /api/board", "device token", "userscript", "no", 1),
            row("GET /api/usage", "owner's channel", "command line", "no", 1),
            row(
                "GET /api/waiting",
                "owner's channel",
                "command line",
                "no",
                1,
            ),
            row("GET /api/sessions/<sid>", "session key", "other", "no", 2),
        ],
    )
    .await;

    let text = record(&desk.board).await.to_string();
    assert!(!text.contains(&token));
    assert!(!text.contains(host.key.expose()));
    assert!(!text.contains("Phone"));
    assert!(!text.contains("sessions/s\""));
}

#[tokio::test]
async fn a_dead_key_a_wrong_token_and_no_credential_are_told_apart() {
    let desk = Desk::new();
    let dead = SessionKey::random().expect("a session key");
    let wrong = DeviceToken::random().expect("a device token");

    get(&desk.board, "/api/board", Some(dead.expose()), OTHER).await;
    let refused = get(&desk.board, "/api/board", Some(wrong.expose()), OTHER).await;
    get(&desk.board, "/api/board", None, OTHER).await;

    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    rows_with(
        &desk.board,
        &[
            row("GET /api/board", "dead session key", "other", "yes", 1),
            row("GET /api/board", "wrong device token", "other", "yes", 1),
            row("GET /api/board", "nothing", "other", "yes", 1),
        ],
    )
    .await;
}

#[tokio::test]
async fn a_request_that_would_be_refused_is_marked_and_still_answered() {
    let board = Harness::new();

    let reply = get(&board, "/api/board", None, PAGE).await;

    assert_eq!(reply.status, StatusCode::OK);
    let row = record(&board).await["rows"][0].take();
    assert_eq!(row["refused"], "yes");
    assert_eq!(row["for"], json!(["device"]));
}

#[tokio::test]
async fn what_is_outside_the_route_table_is_counted_too() {
    let desk = Desk::new();
    let token = desk.pair().await;
    let terminal = "/api/sessions/s/terminal";
    let ticket = desk
        .board
        .send(
            desk.board
                .request(Method::POST, "/api/terminal-tickets")
                .header(AUTHORIZATION, bearer(&token))
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"terminal": terminal}).to_string()))
                .expect("a request"),
        )
        .await
        .json()["ticket"]
        .as_str()
        .expect("a ticket")
        .to_owned();

    for path in [
        "/",
        "/service-worker.js",
        "/deploy-hub.user.js",
        "/manifest.webmanifest",
        "/health",
        "/api/qr",
        "/nothing/here",
        "/api/start/app/terminal",
    ] {
        get(&desk.board, path, None, PAGE).await;
    }
    let with_ticket = format!("{terminal}?ticket={ticket}");
    let origin = format!("http://127.0.0.1:{PORT}");
    let page = [
        ("sec-fetch-site", "same-origin"),
        ("origin", origin.as_str()),
    ];
    for _ in 0..2 {
        get(&desk.board, &with_ticket, None, &page).await;
    }

    let held = rows(&desk.board).await;
    for expected in [
        row("GET /", "nothing", "page", "no", 1),
        row("GET /service-worker.js", "nothing", "page", "no", 1),
        row("GET /deploy-hub.user.js", "nothing", "page", "no", 1),
        row("GET <page file>", "nothing", "page", "no", 1),
        row("GET /health", "nothing", "page", "no", 1),
        row("GET /api/qr", "nothing", "page", "yes", 1),
        row("no route", "nothing", "page", "no", 1),
        row(
            "GET /api/start/<name>/terminal",
            "nothing",
            "page",
            "yes",
            1,
        ),
        row(
            "GET /api/sessions/<sid>/terminal",
            "terminal ticket",
            "page",
            "no",
            1,
        ),
        // The first request used the ticket up.
        row(
            "GET /api/sessions/<sid>/terminal",
            "wrong terminal ticket",
            "page",
            "yes",
            1,
        ),
    ] {
        assert!(
            held.contains(&expected),
            "{expected:?} is not among {held:?}"
        );
    }
}

#[tokio::test]
async fn a_session_key_on_another_sessions_tab_is_told_apart() {
    let desk = Desk::new();
    let host = desk.host("own");
    desk.tab("mine", "own");
    desk.tab("theirs", "other");

    for sid in ["mine", "theirs"] {
        let path = format!("/api/sessions/{sid}");
        let reply = get(&desk.board, &path, Some(host.key.expose()), OTHER).await;
        assert_eq!(reply.status, StatusCode::OK, "{sid}");
    }

    rows_with(
        &desk.board,
        &[
            row("GET /api/sessions/<sid>", "session key", "other", "no", 1),
            row(
                "GET /api/sessions/<sid>",
                "session key",
                "other",
                "yes, another's tab",
                1,
            ),
        ],
    )
    .await;
}

#[tokio::test]
async fn the_record_is_for_the_owner_alone_and_reading_it_is_not_counted() {
    let desk = Desk::new();
    let token = desk.pair().await;
    let host = desk.host("own");
    let fresh = Harness::new();
    assert_eq!(rows(&fresh).await, []);
    assert_eq!(rows(&fresh).await, []);

    for (secret, status) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(token.as_str()), StatusCode::FORBIDDEN),
        (Some(host.key.expose()), StatusCode::FORBIDDEN),
    ] {
        let reply = get(&desk.board, "/api/callers", secret, OTHER).await;
        assert_eq!(reply.status, status);
    }

    rows_with(
        &desk.board,
        &[
            row("GET /api/callers", "nothing", "other", "yes", 1),
            row("GET /api/callers", "device token", "other", "yes", 1),
            row("GET /api/callers", "session key", "other", "yes", 1),
        ],
    )
    .await;
}

#[tokio::test]
async fn a_server_started_again_has_an_empty_record() {
    let first = Harness::new();
    get(&first, "/api/board", None, PAGE).await;
    assert_eq!(rows(&first).await.len(), 1);
    let state = first.path("");

    let again = Harness::with_config(|config| config.state_dir = state);

    assert_eq!(rows(&again).await, []);
}

#[tokio::test]
async fn distinct_paths_add_no_rows() {
    let board = Harness::new();
    let ask = async |number: u32| {
        get(&board, &format!("/nothing/{number}"), None, OTHER).await;
        get(&board, &format!("/api/sessions/s{number}"), None, OTHER).await;
    };
    ask(0).await;
    let before = rows(&board).await.len();

    for number in 1..50 {
        ask(number).await;
    }

    assert_eq!(before, 2);
    assert_eq!(rows(&board).await.len(), before);
}

#[tokio::test]
async fn a_request_to_another_host_name_is_not_counted() {
    let board = Harness::new();
    let request = Harness::request_to("board.example", Method::GET, "/api/board")
        .body(Body::empty())
        .expect("a request");

    let reply = board.send(request).await;

    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(rows(&board).await, []);
}

#[tokio::test]
async fn one_item_is_for_a_device_and_the_owner() {
    let desk = Desk::new();
    let token = desk.pair().await;
    desk.board.write_board(
        "s",
        &json!({
            "version": 1,
            "seq": 1,
            "session": {},
            "items": {"r": {"kind": "report", "status": "done", "title": "T", "body": "Text"}},
            "deliveries": {},
        }),
    );
    let path = "/api/sessions/s/items/r";

    let to_device = get(&desk.board, path, Some(&token), OTHER).await;
    let to_owner = get_as_owner(&desk.board, path, COMMAND_LINE).await;
    let unknown = get(&desk.board, "/api/sessions/s/items/x", Some(&token), OTHER).await;

    for reply in [to_device, to_owner] {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        assert_eq!(reply.json()["body"], "Text");
    }
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    let route = "GET /api/sessions/<sid>/items/<item>";
    rows_with(
        &desk.board,
        &[
            row(route, "device token", "other", "no", 2),
            row(route, "owner's channel", "command line", "no", 1),
        ],
    )
    .await;
}
