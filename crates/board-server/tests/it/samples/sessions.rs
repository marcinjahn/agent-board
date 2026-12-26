//! The answers to an image for a session and to a session that is asked for by its name.

use super::{answered, check, live, relocate, serve_session_host, session_info};
use crate::common::Harness;
use axum::http::StatusCode;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::SocketDirectory;
use serde_json::{Value, json};
use tempfile::TempDir;

/// A board on which the session `s` is linked to the session host `work`.
fn board() -> (Harness, TempDir) {
    let sockets = tempfile::tempdir().expect("a control-socket directory");
    let path = sockets.path().to_owned();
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
    (board, sockets)
}

#[tokio::test]
async fn image() {
    let (board, sockets) = board();
    let _lifeline = live(&board, "s");
    let _host = serve_session_host(
        &SocketDirectory::new(sockets.path().to_owned()),
        session_info("work", SessionLocation::Host),
    );

    let body = json!({"data": "iVBORw0KGgo="});
    let mut sample = answered(&board.post("/api/sessions/s/images", &body).await);

    relocate(&mut sample, "/path", &board.path(""));
    name_image(&mut sample);
    check("image.ts", "ImageReply", &sample);
}

/// Gives the image a fixed file name in the directory it has.
fn name_image(sample: &mut Value) {
    let path = sample["path"].as_str().expect("a path");
    let (directory, name) = path.rsplit_once('/').expect("a file in a directory");
    let ending = name.rsplit_once('.').expect("a file ending").1;
    sample["path"] = format!("{directory}/image.{ending}").into();
}

#[tokio::test]
async fn starting_session() {
    let (board, _sockets) = board();
    let _lifeline = live(&board, "s");

    let sample = answered(&board.get("/api/start/work").await);

    check("starting-session.ts", "StartingSessionReply", &sample);
}

/// The refusal that names the session which has registered; the others are made by a start.
pub(super) async fn registered() -> Value {
    let (board, _sockets) = board();
    let _lifeline = live(&board, "s");

    let reply = board.post("/api/start/work/ending", &json!({})).await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.text());
    reply.json()
}
