//! The watcher's held requests, served over a real socket.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::time::{Duration, Instant};

use board_core::config::Config;
use common::Harness;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

/// Long enough for a request that was sent to be held by the server.
const SETTLE: Duration = Duration::from_millis(300);

struct Server {
    board: Harness,
}

impl Server {
    async fn start(adjust: impl FnOnce(&mut Config)) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let port = listener.local_addr().expect("a bound address").port();
        let mut board = Harness::with_config(|config| {
            config.port = port;
            adjust(config);
        });
        board.port = port;
        let router = board.app.router();
        tokio::spawn(async move { axum::serve(listener, router).await });
        Self { board }
    }

    async fn with_board(items: &Value, adjust: impl FnOnce(&mut Config)) -> Self {
        let server = Self::start(adjust).await;
        server.board.write_board(
            "s",
            &json!({
                "version": 1,
                "seq": 10,
                "session": {"title": "S", "updatedAt": "2026-12-15T10:00:00Z"},
                "items": items,
                "deliveries": {},
            }),
        );
        server
    }

    /// Opens a connection and sends a request on it, without waiting for the reply.
    async fn send(&self, method: &str, path: &str, body: &Value) -> TcpStream {
        let body = body.to_string();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
             Content-Type: application/json\r\nContent-Length: {length}\r\n\
             Connection: close\r\n\r\n{body}",
            port = self.board.port,
            length = body.len(),
        );
        let mut stream = TcpStream::connect(("127.0.0.1", self.board.port))
            .await
            .expect("connected");
        stream
            .write_all(request.as_bytes())
            .await
            .expect("request sent");
        stream
    }

    async fn call(&self, method: &str, path: &str, body: &Value) -> (u16, Value) {
        reply(self.send(method, path, body).await).await
    }

    async fn claim(&self, body: &Value) -> TcpStream {
        self.send("POST", "/api/sessions/s/input", body).await
    }

    async fn is_listening(&self) -> bool {
        let (status, session) = self.call("GET", "/api/sessions/s", &json!({})).await;
        assert_eq!(status, 200);
        session["listening"] == true
    }
}

/// The status and JSON body of the reply on a connection that the server closes after it.
async fn reply(mut stream: TcpStream) -> (u16, Value) {
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.expect("a reply");
    let text = String::from_utf8(raw).expect("a UTF-8 reply");
    let (head, body) = text.split_once("\r\n\r\n").expect("a head and a body");
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .expect("a status line");
    (status, serde_json::from_str(body).expect("a JSON body"))
}

async fn is_held(stream: &mut TcpStream) -> bool {
    let mut byte = [0; 1];
    timeout(SETTLE, stream.read(&mut byte)).await.is_err()
}

fn open_decision() -> Value {
    json!({"pick": {"kind": "decision", "status": "open"}})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_request_is_woken_by_a_hand_back_from_another_connection() {
    let server = Server::with_board(&open_decision(), |_| {}).await;
    let mut held = server
        .claim(&json!({"watcher": "w1", "start": true, "wait": 10}))
        .await;
    assert!(is_held(&mut held).await);

    let handed_back = Instant::now();
    let (status, _) = server
        .call(
            "POST",
            "/api/sessions/s/items/pick/user",
            &json!({"answer": "B"}),
        )
        .await;
    assert_eq!(status, 200);
    let (status, report) = reply(held).await;

    assert!(
        handed_back.elapsed() < Duration::from_millis(500),
        "{:?}",
        handed_back.elapsed()
    );
    assert_eq!(status, 200);
    assert_eq!(report["handedBack"], json!([{"id": "pick", "answer": "B"}]));
    assert_eq!(report["wait"], 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_request_with_nothing_to_report_returns_at_its_deadline() {
    let server = Server::with_board(&open_decision(), |_| {}).await;
    let asked = Instant::now();
    let (status, report) = reply(
        server
            .claim(&json!({"watcher": "w1", "start": true, "wait": 0.6}))
            .await,
    )
    .await;

    let waited = asked.elapsed();
    assert!(
        waited >= Duration::from_millis(600) && waited < Duration::from_millis(1500),
        "{waited:?}"
    );
    assert_eq!(status, 200);
    assert_eq!(
        report,
        json!({"handedBack": [], "requests": [], "watching": 1, "wait": 0.6})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_request_returns_when_a_redelivery_falls_due() {
    let answered = json!({"pick": {
        "kind": "decision",
        "status": "open",
        "user": {"answer": "A", "at": "2026-12-15T10:00:00Z", "seq": 3},
    }});
    let server = Server::with_board(&answered, |config| {
        config.redeliver_after = Duration::from_secs(1);
    })
    .await;
    let (_, first) = server
        .call(
            "POST",
            "/api/sessions/s/input",
            &json!({"watcher": "w1", "start": true}),
        )
        .await;
    assert_eq!(first["handedBack"][0]["id"], "pick");
    server
        .call(
            "POST",
            "/api/sessions/s/watchers/w1/ended",
            &json!({"reason": "handed_back"}),
        )
        .await;

    let asked = Instant::now();
    let (status, report) = reply(
        server
            .claim(&json!({"watcher": "w2", "start": true, "wait": 10}))
            .await,
    )
    .await;

    let waited = asked.elapsed();
    assert!(
        waited >= Duration::from_millis(500) && waited < Duration::from_millis(2500),
        "{waited:?}"
    );
    assert_eq!(status, 200);
    assert_eq!(report["handedBack"], json!([{"id": "pick", "answer": "A"}]));
    assert_eq!(
        server.board.read_board("s")["deliveries"]["pick"]["count"],
        2
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn other_requests_are_answered_while_one_is_held() {
    let server = Server::with_board(&open_decision(), |_| {}).await;
    let mut held = server
        .claim(&json!({"watcher": "w1", "start": true, "wait": 3}))
        .await;
    assert!(is_held(&mut held).await);

    for (method, path, body) in [
        ("GET", "/api/sessions/s", json!({})),
        ("PATCH", "/api/sessions/s", json!({"title": "Renamed"})),
        ("GET", "/api/board", json!({})),
    ] {
        let started = Instant::now();
        let (status, _) = server.call(method, path, &body).await;
        assert_eq!(status, 200, "{method} {path}");
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "{method} {path} took {:?}",
            started.elapsed()
        );
    }

    assert!(
        is_held(&mut held).await,
        "a write with nothing to report keeps the request held"
    );
    let (status, report) = reply(held).await;
    assert_eq!(status, 200);
    assert_eq!(report["handedBack"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watcher_that_closes_its_connection_while_held_is_disconnected() {
    let server = Server::with_board(&open_decision(), |_| {}).await;
    let mut held = server
        .claim(&json!({"watcher": "w1", "start": true, "wait": 20}))
        .await;
    assert!(is_held(&mut held).await);
    assert!(server.is_listening().await);

    drop(held);
    let closed = Instant::now();
    while server.is_listening().await {
        assert!(
            closed.elapsed() < Duration::from_secs(1),
            "still listening after the watcher went"
        );
        sleep(Duration::from_millis(20)).await;
    }

    let (_, report) = server
        .call("POST", "/api/sessions/s/input", &json!({"watcher": "w1"}))
        .await;
    assert_eq!(report["watching"], 1);
    assert!(
        server.is_listening().await,
        "the watcher counts again once it asks again"
    );
}
