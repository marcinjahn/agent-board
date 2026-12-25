//! The handshake of the terminal WebSocket, over a real socket: who may open it and for which
//! session.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs::{self, File};
use std::os::unix::net::UnixListener;

use axum::body::Body;
use axum::http::header::{HOST, ORIGIN};
use axum::http::{Method, StatusCode};
use board_core::listen::ListenAddresses;
use board_core::local_name::LocalName;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use common::{Harness, Served};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpStream;
use tokio_tungstenite::client_async;
use tokio_tungstenite::tungstenite::Error as WebSocketError;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const TERMINAL: &str = "/api/sessions/s/terminal";
const TERMINAL_BY_NAME: &str = "/api/start/work/terminal";
const OWN_HOST: &str = "127.0.0.1:47433";
const OWN_ORIGIN: &str = "http://127.0.0.1:47433";
const HOST_GUARD_REFUSAL: &str = "open the board at http://127.0.0.1";
const ORIGIN_REFUSAL: &str = "this page may not open the terminal";
const NOT_CONTROLLABLE: &str = "this session is not controllable";
const ENDED: &str = "this session has ended";
const NO_ANSWER: &str = "the session does not answer";

fn board_with(link: Option<&str>) -> Value {
    let mut board = json!({
        "version": 1,
        "seq": 3,
        "session": {"title": "Work"},
        "items": {},
        "deliveries": {},
    });
    if let Some(name) = link {
        board["link"] =
            json!({"name": name, "programPid": 48211, "location": "host", "cwd": "/work"});
    }
    board
}

/// A board served over a socket, with a control-socket directory of its own.
struct Desk {
    board: Harness,
    served: Served,
    sockets: TempDir,
}

impl Desk {
    async fn new() -> Self {
        Self::build(ListenAddresses::default(), true).await
    }

    async fn with_listen(listen: ListenAddresses) -> Self {
        Self::build(listen, true).await
    }

    /// A server that knows no control-socket directory.
    async fn without_control_sockets() -> Self {
        Self::build(ListenAddresses::default(), false).await
    }

    async fn build(listen: ListenAddresses, with_sockets: bool) -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let path = sockets.path().to_owned();
        let board = Harness::with_config(|config| {
            config.listen = listen;
            config.control_sockets = with_sockets.then_some(path);
        });
        let served = board.serve().await;
        Self {
            board,
            served,
            sockets,
        }
    }

    /// Marks the session as running for as long as the file is kept.
    fn live(&self, sid: &str) -> File {
        let lifelines = self.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    /// What the board answers to a WebSocket upgrade of the terminal of session `s` that comes
    /// from `origin`, addressed to `host`.
    async fn refusal(&self, host: &str, origin: Option<&str>) -> (StatusCode, String) {
        self.refusal_of(TERMINAL, host, origin).await
    }

    async fn refusal_of(
        &self,
        path: &str,
        host: &str,
        origin: Option<&str>,
    ) -> (StatusCode, String) {
        let (status, body) = self.refusal_body_of(path, host, origin).await;
        let error = body["error"].as_str().expect("an error reply").to_owned();
        (status, error)
    }

    async fn refusal_body_of(
        &self,
        path: &str,
        host: &str,
        origin: Option<&str>,
    ) -> (StatusCode, Value) {
        let address = self.served.address();
        let mut request = format!("ws://{address}{path}")
            .into_client_request()
            .expect("an upgrade request");
        request
            .headers_mut()
            .insert(HOST, host.parse().expect("a host header"));
        if let Some(origin) = origin {
            request
                .headers_mut()
                .insert(ORIGIN, origin.parse().expect("an origin header"));
        }
        let stream = TcpStream::connect(address).await.expect("connected");
        match client_async(request, stream).await {
            Err(WebSocketError::Http(response)) => {
                let body = response.body().as_deref().expect("a body");
                let body = serde_json::from_slice(body).expect("a JSON body");
                (response.status(), body)
            }
            Err(error) => panic!("no reply to the upgrade request: {error}"),
            Ok(_) => panic!("the upgrade was accepted"),
        }
    }
}

fn named(listen: ListenAddresses) -> ListenAddresses {
    listen.with_local_name(LocalName::from_host_name("workstation"))
}

#[tokio::test]
async fn an_origin_that_is_not_the_boards_own_is_refused_before_the_session_is_looked_at() {
    let desk = Desk::new().await;
    for origin in [
        Some("http://evil.example:47433"),
        None,
        Some("https://127.0.0.1:47433"),
        Some("null"),
        Some("http://127.0.0.1:47434"),
        Some("http://127.0.0.1:47433/"),
        Some("http://user@127.0.0.1:47433"),
        Some("http://127.0.0.1"),
    ] {
        assert_eq!(
            desk.refusal(OWN_HOST, origin).await,
            (StatusCode::FORBIDDEN, ORIGIN_REFUSAL.to_owned()),
            "{origin:?}"
        );
    }
}

#[tokio::test]
async fn a_foreign_host_is_refused_by_the_host_guard_whatever_the_origin() {
    let desk = Desk::new().await;
    for host in [
        "evil.example",
        "evil.example:47433",
        "127.0.0.1",
        "127.0.0.1:1",
    ] {
        for origin in [
            Some(OWN_ORIGIN),
            Some("http://evil.example:47433"),
            Some("http://evil.example"),
            None,
        ] {
            assert_eq!(
                desk.refusal(host, origin).await,
                (StatusCode::FORBIDDEN, HOST_GUARD_REFUSAL.to_owned()),
                "{host} {origin:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_boards_own_addresses_and_configured_host_names_may_open_the_terminal() {
    let desk = Desk::with_listen(ListenAddresses::new(
        vec!["192.168.1.20".parse().expect("an address")],
        vec!["pc.lan".to_owned()],
    ))
    .await;
    desk.board.write_board("s", &board_with(None));
    for (host, origin) in [
        (OWN_HOST, OWN_ORIGIN),
        ("localhost:47433", "http://localhost:47433"),
        ("pc.lan:47433", "http://pc.lan:47433"),
        ("PC.LAN:47433", "http://pc.lan:47433"),
        ("pc.lan:47433", "http://PC.LAN:47433"),
        (OWN_HOST, "http://pc.lan:47433"),
        ("192.168.1.20:47433", "http://192.168.1.20:47433"),
        ("pc.lan", "https://pc.lan"),
        ("pc.lan:47433", "https://pc.lan:47433"),
    ] {
        assert_eq!(
            desk.refusal(host, Some(origin)).await,
            (StatusCode::CONFLICT, NOT_CONTROLLABLE.to_owned()),
            "{host} {origin}"
        );
    }
    for origin in [
        "http://other.lan:47433",
        "https://other.lan:47433",
        "https://192.168.1.20:47433",
        "https://localhost:47433",
    ] {
        assert_eq!(
            desk.refusal("pc.lan:47433", Some(origin)).await,
            (StatusCode::FORBIDDEN, ORIGIN_REFUSAL.to_owned()),
            "{origin}"
        );
    }
}

#[tokio::test]
async fn the_local_name_may_open_the_terminal() {
    let desk = Desk::with_listen(named(ListenAddresses::new(vec![], vec![]))).await;
    desk.board.write_board("s", &board_with(None));
    for (host, origin) in [
        ("workstation.local:47433", "http://workstation.local:47433"),
        ("WORKSTATION.Local:47433", "http://workstation.local:47433"),
        ("workstation:47433", "http://workstation:47433"),
        (OWN_HOST, "http://workstation.local:47433"),
    ] {
        assert_eq!(
            desk.refusal(host, Some(origin)).await,
            (StatusCode::CONFLICT, NOT_CONTROLLABLE.to_owned()),
            "{host} {origin}"
        );
    }
    assert_eq!(
        desk.refusal(OWN_HOST, Some("http://workstation.local:47434"))
            .await,
        (StatusCode::FORBIDDEN, ORIGIN_REFUSAL.to_owned()),
    );
}

#[tokio::test]
async fn a_session_without_a_board_or_with_an_invalid_id_is_a_404() {
    let desk = Desk::new().await;
    assert_eq!(
        desk.refusal(OWN_HOST, Some(OWN_ORIGIN)).await,
        (
            StatusCode::NOT_FOUND,
            "session s has no board; a session gets one when it is started with `agent-board launch`".to_owned()
        )
    );
    for path in [
        "/api/sessions/bad%20id/terminal",
        "/api/sessions/.s/terminal",
    ] {
        assert_eq!(
            desk.refusal_of(path, OWN_HOST, Some(OWN_ORIGIN)).await,
            (StatusCode::NOT_FOUND, format!("nothing at GET {path}")),
            "{path}"
        );
    }
}

#[tokio::test]
async fn a_board_without_a_link_is_not_controllable() {
    let desk = Desk::new().await;
    desk.board.write_board("s", &board_with(None));
    let _live = desk.live("s");
    assert_eq!(
        desk.refusal(OWN_HOST, Some(OWN_ORIGIN)).await,
        (StatusCode::CONFLICT, NOT_CONTROLLABLE.to_owned())
    );
}

#[tokio::test]
async fn a_link_with_a_name_no_session_host_has_is_not_controllable() {
    let desk = Desk::new().await;
    desk.board.write_board("s", &board_with(Some("not a name")));
    let _live = desk.live("s");
    assert_eq!(
        desk.refusal(OWN_HOST, Some(OWN_ORIGIN)).await,
        (StatusCode::CONFLICT, NOT_CONTROLLABLE.to_owned())
    );
}

#[tokio::test]
async fn a_board_is_not_controllable_by_a_server_without_a_control_socket_directory() {
    let desk = Desk::without_control_sockets().await;
    desk.board.write_board("s", &board_with(Some("work")));
    let _live = desk.live("s");
    assert_eq!(
        desk.refusal(OWN_HOST, Some(OWN_ORIGIN)).await,
        (StatusCode::CONFLICT, NOT_CONTROLLABLE.to_owned())
    );
}

#[tokio::test]
async fn a_linked_board_that_is_not_live_has_ended() {
    let desk = Desk::new().await;
    desk.board.write_board("s", &board_with(Some("work")));
    assert_eq!(
        desk.refusal(OWN_HOST, Some(OWN_ORIGIN)).await,
        (StatusCode::CONFLICT, ENDED.to_owned())
    );
}

#[tokio::test]
async fn a_live_session_whose_session_host_is_gone_has_ended() {
    let desk = Desk::new().await;
    desk.board.write_board("s", &board_with(Some("work")));
    let _live = desk.live("s");
    assert_eq!(
        desk.refusal(OWN_HOST, Some(OWN_ORIGIN)).await,
        (StatusCode::CONFLICT, ENDED.to_owned())
    );
}

#[tokio::test]
async fn a_session_host_that_does_not_listen_does_not_answer() {
    let desk = Desk::new().await;
    desk.board.write_board("s", &board_with(Some("work")));
    let _live = desk.live("s");
    let name: SessionName = "work".parse().expect("a session name");
    let directory = SocketDirectory::new(desk.sockets.path().to_owned());
    drop(UnixListener::bind(directory.socket_path(&name)).expect("a socket"));
    assert_eq!(
        desk.refusal(OWN_HOST, Some(OWN_ORIGIN)).await,
        (StatusCode::SERVICE_UNAVAILABLE, NO_ANSWER.to_owned())
    );
}

#[tokio::test]
async fn the_terminal_of_a_name_that_is_no_starting_session_is_an_unknown_path() {
    let desk = Desk::new().await;
    for path in [
        "/api/start/work/terminal",
        "/api/start/two%20words/terminal",
        "/api/start/.work/terminal",
    ] {
        assert_eq!(
            desk.refusal_body_of(path, OWN_HOST, Some(OWN_ORIGIN)).await,
            (
                StatusCode::NOT_FOUND,
                json!({"error": format!("nothing at GET {path}")})
            ),
            "{path}"
        );
    }
}

#[tokio::test]
async fn the_terminal_of_a_name_a_live_session_is_linked_to_is_refused_with_its_sid() {
    let desk = Desk::new().await;
    desk.board.write_board("s", &board_with(Some("work")));
    let _live = desk.live("s");
    assert_eq!(
        desk.refusal_body_of(TERMINAL_BY_NAME, OWN_HOST, Some(OWN_ORIGIN))
            .await,
        (
            StatusCode::CONFLICT,
            json!({"error": "this session has registered", "sid": "s"})
        )
    );
}

#[tokio::test]
async fn the_terminal_by_name_has_the_host_and_origin_checks_of_the_terminal_by_session() {
    let desk = Desk::new().await;
    assert_eq!(
        desk.refusal_of(TERMINAL_BY_NAME, "evil.example", Some(OWN_ORIGIN))
            .await,
        (StatusCode::FORBIDDEN, HOST_GUARD_REFUSAL.to_owned())
    );
    for origin in [None, Some("http://evil.example:47433")] {
        assert_eq!(
            desk.refusal_of(TERMINAL_BY_NAME, OWN_HOST, origin).await,
            (StatusCode::FORBIDDEN, ORIGIN_REFUSAL.to_owned()),
            "{origin:?}"
        );
    }
}

#[tokio::test]
async fn a_request_that_is_no_upgrade_is_a_400_after_the_host_and_origin_checks() {
    let board = Harness::new();
    board.write_board("s", &board_with(None));
    let get = |host: &'static str, origin: Option<&'static str>| {
        let mut request = Harness::request_to(host, Method::GET, TERMINAL);
        if let Some(origin) = origin {
            request = request.header(ORIGIN, origin);
        }
        board.send(request.body(Body::empty()).expect("a request"))
    };
    let plain = get(OWN_HOST, Some(OWN_ORIGIN)).await;
    assert_eq!(plain.status, StatusCode::BAD_REQUEST);
    assert_eq!(plain.error(), "expected a WebSocket upgrade");
    let foreign_origin = get(OWN_HOST, Some("http://evil.example:47433")).await;
    assert_eq!(foreign_origin.status, StatusCode::FORBIDDEN);
    assert_eq!(foreign_origin.error(), ORIGIN_REFUSAL);
    let foreign_host = get("evil.example", Some(OWN_ORIGIN)).await;
    assert_eq!(foreign_host.status, StatusCode::FORBIDDEN);
    assert_eq!(foreign_host.error(), HOST_GUARD_REFUSAL);
}
