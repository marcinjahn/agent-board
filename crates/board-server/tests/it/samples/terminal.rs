//! The text messages of the terminal's WebSocket.

use std::fs;

use super::{SHOWN_WITHIN, bind, check, live, session_info, session_name};
use crate::common::Harness;
use axum::http::header::{HOST, ORIGIN};
use board_session_host::protocol::{self, Hello, Message, Role, SessionLocation};
use board_session_host::socket_dir::SocketDirectory;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::net::{TcpStream, UnixListener, UnixStream};
use tokio::sync::oneshot;
use tokio_tungstenite::client_async;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

/// The messages in the order they are listed: one of every kind, and the end of a session whose
/// exit status nobody learned.
const KINDS: [&str; 6] = ["reset", "size", "sizeFact", "responder", "alive", "ended"];

/// Answers connections with the session's information until one joins, which it returns.
async fn joined(listener: &UnixListener) -> UnixStream {
    loop {
        let (mut stream, _) = listener.accept().await.expect("a connection");
        if protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
            .await
            .is_err()
        {
            continue;
        }
        let info = Message::SessionInfo(session_info("work", SessionLocation::Host));
        if protocol::write_message(&mut stream, &info).await.is_err() {
            continue;
        }
        if let Ok(Some(Message::Join)) = protocol::read_message(&mut stream).await {
            return stream;
        }
    }
}

/// What the page receives of a session that ends with `exit_code`, or without telling one.
async fn messages(exit_code: Option<u8>) -> Vec<Value> {
    let runtime = tempfile::tempdir().expect("a control-socket directory");
    let sockets = SocketDirectory::new(runtime.path().to_owned());
    let path = runtime.path().to_owned();
    let board = Harness::with_config(|config| config.control_sockets = Some(path));
    board.write_board(
        "s",
        &json!({
            "version": 1,
            "seq": 1,
            "session": {},
            "items": {},
            "deliveries": {},
            "link": {"name": "work", "programPid": 4242, "location": "host", "cwd": "/work"},
        }),
    );
    let _lifeline = live(&board, "s");
    let listener = bind(&sockets, "work");
    let socket = sockets.socket_path(&session_name("work"));
    let (end, ended) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let mut stream = joined(&listener).await;
        let size = session_info("work", SessionLocation::Host).size;
        for message in [
            Message::Size(size),
            Message::Snapshot(b"$ ".to_vec()),
            Message::Resync,
            Message::Snapshot(b"$ ".to_vec()),
            Message::Responder { responder: true },
        ] {
            protocol::write_message(&mut stream, &message)
                .await
                .expect("a message is sent");
        }
        let _ = ended.await;
        match exit_code {
            Some(exit_code) => {
                let _ = protocol::write_message(&mut stream, &Message::Exit { exit_code }).await;
            }
            None => fs::remove_file(socket).expect("the control socket goes"),
        }
    });

    let served = board.serve().await;
    let stream = TcpStream::connect(served.address())
        .await
        .expect("a connection");
    let mut request = "ws://127.0.0.1:47433/api/sessions/s/terminal"
        .into_client_request()
        .expect("a request");
    let headers = request.headers_mut();
    headers.insert(HOST, "127.0.0.1:47433".parse().expect("a host"));
    headers.insert(ORIGIN, "http://127.0.0.1:47433".parse().expect("an origin"));
    let (mut page, _) = client_async(request, stream).await.expect("a WebSocket");

    let mut received: Vec<Value> = Vec::new();
    let mut end = Some(end);
    while let Some(Ok(frame)) = page.next().await {
        let Frame::Text(text) = frame else { continue };
        let message: Value = serde_json::from_str(&text).expect("JSON");
        if message["type"] == "alive"
            && let Some(end) = end.take()
        {
            let _ = end.send(());
        }
        let last = message["type"] == "ended";
        received.push(message);
        if last {
            break;
        }
    }
    received
}

#[tokio::test]
async fn terminal_messages() {
    let both = async { tokio::join!(messages(Some(0)), messages(None)) };
    let (told, untold) = tokio::time::timeout(SHOWN_WITHIN, both)
        .await
        .expect("both sessions end");

    for message in &told {
        let kind = message["type"].as_str().expect("a type");
        assert!(KINDS.contains(&kind), "a kind no sample holds: {message}");
    }
    let mut sample: Vec<Value> = KINDS
        .iter()
        .map(|kind| {
            let of_kind = told.iter().find(|message| message["type"] == **kind);
            of_kind
                .unwrap_or_else(|| panic!("no {kind}: {told:?}"))
                .clone()
        })
        .collect();
    sample.push(untold.last().expect("an end").clone());
    check("terminal-messages.ts", "TerminalMessage[]", &sample.into());
}
