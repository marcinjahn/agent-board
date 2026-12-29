//! Giving the board an image for a controllable session, what the board tells the page about
//! images, and the sweep of the images directory.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::common::{Harness, Reply};
use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use board_core::config::Config;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use jiff::Timestamp;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

const IMAGES: &str = "/api/sessions/s/images";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nthe rest of a picture";
const MAX_IMAGE_BYTES: usize = 5_242_880;
const NOT_BASE64: &str = "the image is not valid base64";
const UNKNOWN_TYPE: &str = "only PNG, JPEG, GIF and WebP images are taken";
const TOO_LARGE: &str = "the image is larger than 5 MiB";
const NOT_CONTROLLABLE: &str = "this session is not controllable";
const ENDED: &str = "this session has ended";
const CAGE_CANNOT_READ: &str = "this cage cannot read the board's images directory";
const NO_ANSWER: &str = "the session does not answer";
const NOT_OWN_DIRECTORY: &str = "the board's images directory is not a directory of its own";
const PATH_CHARACTER: &str =
    "the board's images directory has a character in its path that a session cannot take";
/// The session host has two seconds to answer, and its handshake alone would have five.
const GIVEN_UP_WITHIN: Duration = Duration::from_secs(4);
const SWEPT_WITHIN: Duration = Duration::from_secs(10);

/// A board with a control-socket directory of its own.
struct Desk {
    board: Harness,
    state: PathBuf,
    sockets: TempDir,
}

impl Desk {
    fn new() -> Self {
        Self::with_config(|_| {})
    }

    fn with_config(adjust: impl FnOnce(&mut Config)) -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let mut state = PathBuf::new();
        let board = Harness::with_config(|config| {
            config.control_sockets = Some(sockets.path().to_owned());
            adjust(config);
            state.clone_from(&config.state_dir);
        });
        fs::create_dir_all(&state).expect("a state directory");
        Self {
            board,
            state,
            sockets,
        }
    }

    /// A board on which session `s` runs, linked to the session host `work`.
    fn with_session(adjust: impl FnOnce(&mut Config)) -> (Self, File) {
        let desk = Self::with_config(adjust);
        desk.write_board(Some("work"));
        let lifeline = desk.live();
        (desk, lifeline)
    }

    /// Writes the board of session `s`.
    fn write_board(&self, link: Option<&str>) {
        self.write_board_in("host", link);
    }

    /// Writes the board of session `s`, whose link says it runs in `location`.
    fn write_board_in(&self, location: &str, link: Option<&str>) {
        let mut board = json!({
            "version": 1,
            "seq": 3,
            "session": {"title": "Work", "images": "x"},
            "items": {},
            "deliveries": {},
        });
        if let Some(name) = link {
            board["link"] =
                json!({"name": name, "programPid": 48211, "location": location, "cwd": "/work"});
        }
        let boards = self.state.join("boards");
        fs::create_dir_all(&boards).expect("boards directory");
        fs::write(boards.join("s.json"), board.to_string()).expect("board file");
    }

    /// Marks session `s` as running for as long as the file is kept.
    fn live(&self) -> File {
        let lifelines = self.state.join("lifelines");
        fs::create_dir_all(&lifelines).expect("lifelines directory");
        let lifeline = File::create(lifelines.join("s")).expect("lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    fn listen(&self) -> UnixListener {
        let name: SessionName = "work".parse().expect("a session name");
        let directory = SocketDirectory::new(self.sockets.path().to_owned());
        UnixListener::bind(directory.socket_path(&name)).expect("a socket")
    }

    /// Stands in for the session host `work`, answering every listing.
    fn host_in(&self, location: SessionLocation) -> StandIn {
        let listener = self.listen();
        StandIn(tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                    .await
                    .expect("a handshake");
                let info = SessionInfo {
                    name: "work".to_owned(),
                    kind: SessionKind::Claude,
                    location,
                    directory: "/work".to_owned(),
                    program_pid: 48211,
                    session_host_pids: vec![48210, 1],
                    size: Size { cols: 80, rows: 24 },
                    viewers: Vec::new(),
                    size_owner: None,
                    takes_deliveries: false,
                    resumed_start: None,
                };
                protocol::write_message(&mut stream, &Message::SessionInfo(info))
                    .await
                    .expect("the session information is sent");
            }
        }))
    }

    /// Stands in for a session host that takes connections and never says anything.
    fn silent_host(&self) -> StandIn {
        let listener = self.listen();
        StandIn(tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                held.push(stream);
            }
        }))
    }

    /// The `images` field of session `s`, which the session route and the board agree on.
    async fn shown_images(&self) -> Option<Value> {
        let session = self.board.get("/api/sessions/s").await.json();
        let board = self.board.get("/api/board").await.json();
        assert_eq!(board["sessions"][0].get("images"), session.get("images"));
        session.get("images").cloned()
    }

    async fn give(&self, image: &[u8]) -> Reply {
        self.board.post(IMAGES, &body_with(image)).await
    }

    /// Asserts that `reply` is this refusal, and that nothing was stored or recorded.
    fn assert_refused(&self, reply: &Reply, status: StatusCode, sentence: &str) {
        assert_eq!(reply.json(), json!({"error": sentence}));
        assert_eq!(reply.status, status, "{sentence}");
        self.assert_nothing_taken();
    }

    fn assert_nothing_taken(&self) {
        assert!(!self.state.join("images/work").exists());
        assert!(!self.state.join("events.jsonl").exists());
    }

    /// Puts an image into the images directory as if it had been taken from `host` at `taken`.
    fn stored(&self, host: &str, taken: Timestamp) -> PathBuf {
        let directory = self.state.join("images").join(host);
        fs::create_dir_all(&directory).expect("a session host's directory");
        let stamp = taken.strftime("%Y%m%dT%H%M%SZ");
        let file = directory.join(format!("{stamp}-0123abcd.png"));
        fs::write(&file, PNG).expect("an image");
        file
    }
}

/// A stand-in session host, for as long as this is kept.
struct StandIn(JoinHandle<()>);

impl Drop for StandIn {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn body_with(image: &[u8]) -> Value {
    json!({"data": STANDARD.encode(image)})
}

fn image_of(size: usize) -> Vec<u8> {
    let mut image = PNG.to_vec();
    image.resize(size, 0);
    image
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).expect("metadata").permissions().mode() & 0o777
}

/// Whether `name` is `<YYYYMMDDTHHMMSSZ>-<8 hex digits>.<extension>`.
fn is_image_name(name: &str, extension: &str) -> bool {
    let shape: String = name
        .chars()
        .map(|character| match character {
            '0'..='9' => '0',
            other => other,
        })
        .collect();
    let digits = name.get(17..25).unwrap_or_default();
    shape.starts_with("00000000T000000Z-")
        && digits.len() == 8
        && digits
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        && name.get(25..) == Some(&format!(".{extension}"))
}

#[tokio::test]
async fn an_image_is_stored_for_its_session_host_and_answered_with_its_path() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);
    let cases: [(&[u8], &str, &str); 4] = [
        (PNG, "image/png", "png"),
        (b"\xff\xd8\xff\xe0rest", "image/jpeg", "jpg"),
        (b"GIF89arest", "image/gif", "gif"),
        (b"RIFF\x01\x02\x03\x04WEBPrest", "image/webp", "webp"),
    ];
    for (image, media_type, extension) in cases {
        let reply = desk.give(image).await;

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let reply = reply.json();
        let path = Path::new(reply["path"].as_str().expect("a path"));
        assert_eq!(
            reply,
            json!({"path": path, "type": media_type, "bytes": image.len()})
        );
        assert!(path.is_absolute());
        assert_eq!(path.parent(), Some(&*desk.state.join("images/work")));
        let name = path.file_name().and_then(|name| name.to_str());
        assert!(
            name.is_some_and(|name| is_image_name(name, extension)),
            "{name:?}"
        );
        assert_eq!(fs::read(path).expect("the image"), image);
        assert_eq!(mode_of(path), 0o600);
    }
    assert_eq!(mode_of(&desk.state.join("images")), 0o700);
    assert_eq!(mode_of(&desk.state.join("images/work")), 0o700);
}

#[tokio::test]
async fn an_image_taken_is_recorded_without_its_data() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);

    let reply = desk.give(PNG).await.json();

    let path = Path::new(reply["path"].as_str().expect("a path"));
    let mut events = desk.board.events();
    assert_eq!(events.len(), 1, "{events:?}");
    let at = events[0]
        .as_object_mut()
        .expect("an event object")
        .remove("at");
    assert!(at.is_some());
    assert_eq!(
        events[0],
        json!({
            "event": "image_taken",
            "session": "s",
            "name": "work",
            "file": path.file_name().and_then(|name| name.to_str()),
            "type": "image/png",
            "bytes": PNG.len(),
            "remote": "127.0.0.1",
        })
    );
}

#[tokio::test]
async fn nothing_but_the_data_of_a_request_counts() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);
    let mut body = body_with(PNG);
    body["path"] = "/tmp/elsewhere.gif".into();
    body["name"] = "../../escape".into();
    body["type"] = "image/gif".into();

    let reply = desk.board.post(IMAGES, &body).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    let reply = reply.json();
    let path = Path::new(reply["path"].as_str().expect("a path"));
    assert_eq!(reply["type"], "image/png");
    assert_eq!(path.parent(), Some(&*desk.state.join("images/work")));
    let name = path.file_name().and_then(|name| name.to_str());
    assert!(
        name.is_some_and(|name| is_image_name(name, "png")),
        "{name:?}"
    );
}

#[tokio::test]
async fn data_that_is_missing_no_text_or_no_base64_is_refused() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);
    for body in [
        json!({}),
        json!({"data": null}),
        json!({"data": 7}),
        json!({"data": true}),
        json!({"data": ["iVBORw0KGgo="]}),
        json!({"data": {"base64": "iVBORw0KGgo="}}),
        json!({"data": "not base64!"}),
        json!({"data": "data:image/png;base64,iVBORw0KGgo="}),
    ] {
        let reply = desk.board.post(IMAGES, &body).await;
        desk.assert_refused(&reply, StatusCode::BAD_REQUEST, NOT_BASE64);
    }
}

#[tokio::test]
async fn data_that_is_no_image_of_a_known_type_is_refused() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);
    for data in [&b""[..], b"#!/bin/sh\n", b"<svg/>", b"BM a bitmap"] {
        let reply = desk.give(data).await;
        desk.assert_refused(&reply, StatusCode::BAD_REQUEST, UNKNOWN_TYPE);
    }
}

#[tokio::test]
async fn an_image_may_have_five_mebibytes_and_no_byte_more() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);

    let reply = desk.give(&image_of(MAX_IMAGE_BYTES + 1)).await;
    desk.assert_refused(&reply, StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);

    let reply = desk.give(&image_of(MAX_IMAGE_BYTES)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["bytes"], MAX_IMAGE_BYTES);
}

#[tokio::test]
async fn a_body_past_the_limit_is_refused_as_for_every_route() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);
    let mut replies = Vec::new();
    for path in [IMAGES, "/api/board"] {
        let request = desk
            .board
            .request(Method::POST, path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_LENGTH, 9 * 1024 * 1024)
            .body(Body::from(vec![b' '; 9 * 1024 * 1024]))
            .expect("request");
        replies.push(desk.board.send(request).await);
    }

    assert_eq!(replies[0].status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(replies[0].body, replies[1].body);
    desk.assert_nothing_taken();
}

#[tokio::test]
async fn a_request_that_is_not_json_or_has_a_foreign_host_is_refused() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);
    let own = format!("127.0.0.1:{}", desk.board.port);
    let valid = body_with(PNG).to_string();
    let cases = [
        (
            own.as_str(),
            "application/json",
            "not json",
            StatusCode::BAD_REQUEST,
            "the body is not valid JSON",
        ),
        (
            &own,
            "application/json",
            "[]",
            StatusCode::BAD_REQUEST,
            "the body must be a JSON object",
        ),
        (
            &own,
            "image/png",
            &valid,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "send application/json",
        ),
        (
            &own,
            "text/plain",
            &valid,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "send application/json",
        ),
        (
            "evil.example",
            "application/json",
            &valid,
            StatusCode::FORBIDDEN,
            "open the board at http://127.0.0.1",
        ),
    ];
    for (host, content_type, body, status, sentence) in cases {
        let request = Harness::request_to(host, Method::POST, IMAGES)
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(body.to_owned()))
            .expect("request");
        let reply = desk.board.send(request).await;
        desk.assert_refused(&reply, status, sentence);
    }
}

#[tokio::test]
async fn an_unknown_session_is_a_404_whatever_it_is_given() {
    let desk = Desk::new();
    let unknown = desk.board.get("/api/sessions/s").await.error();

    for body in [body_with(PNG), json!({"data": 7})] {
        let reply = desk.board.post(IMAGES, &body).await;
        desk.assert_refused(&reply, StatusCode::NOT_FOUND, &unknown);
    }
}

#[tokio::test]
async fn a_starting_session_has_no_such_route() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);

    let reply = desk
        .board
        .post("/api/start/work/images", &body_with(PNG))
        .await;

    desk.assert_refused(
        &reply,
        StatusCode::NOT_FOUND,
        "nothing at POST /api/start/work/images",
    );
}

#[tokio::test]
async fn a_session_without_a_link_is_not_controllable() {
    let desk = Desk::new();
    desk.write_board(None);
    let _lifeline = desk.live();

    let reply = desk.give(PNG).await;

    desk.assert_refused(&reply, StatusCode::CONFLICT, NOT_CONTROLLABLE);
}

#[tokio::test]
async fn a_session_that_is_not_live_or_whose_session_host_is_gone_has_ended() {
    let desk = Desk::new();
    desk.write_board(Some("work"));
    let reply = desk.give(PNG).await;
    desk.assert_refused(&reply, StatusCode::CONFLICT, ENDED);

    let _lifeline = desk.live();
    let reply = desk.give(PNG).await;
    desk.assert_refused(&reply, StatusCode::CONFLICT, ENDED);
}

#[tokio::test]
async fn a_session_host_that_does_not_listen_does_not_answer() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    drop(desk.listen());

    let reply = desk.give(PNG).await;

    desk.assert_refused(&reply, StatusCode::SERVICE_UNAVAILABLE, NO_ANSWER);
}

#[tokio::test]
async fn a_session_host_that_says_nothing_is_given_up_on() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.silent_host();

    let reply = tokio::time::timeout(GIVEN_UP_WITHIN, desk.give(PNG))
        .await
        .expect("a reply in time");

    desk.assert_refused(&reply, StatusCode::SERVICE_UNAVAILABLE, NO_ANSWER);
}

#[tokio::test]
async fn a_cage_is_given_images_only_where_it_can_read_them() {
    let (desk, _lifeline) = Desk::with_session(|config| {
        config.start.home = Some("/home/tester".into());
        config.start.cage_work_roots = vec!["/home/tester/work".into()];
    });
    let _host = desk.host_in(SessionLocation::Cage);
    let reply = desk.give(PNG).await;
    desk.assert_refused(&reply, StatusCode::CONFLICT, CAGE_CANNOT_READ);

    let under_claude = |config: &mut Config| {
        config.start.home = Some(config.state_dir.clone());
        config.state_dir.push(".claude/agent-board");
    };
    let under_a_work_root = |config: &mut Config| {
        config.start.cage_work_roots = vec![config.state_dir.clone()];
        config.state_dir.push("board");
    };
    for (desk, _lifeline) in [
        Desk::with_session(under_claude),
        Desk::with_session(under_a_work_root),
    ] {
        let _host = desk.host_in(SessionLocation::Cage);
        let reply = desk.give(PNG).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let reply = reply.json();
        let path = Path::new(reply["path"].as_str().expect("a path"));
        assert!(path.starts_with(desk.state.join("images/work")));
    }
}

#[tokio::test]
async fn an_images_directory_that_is_a_link_or_a_file_is_refused() {
    let (desk, _lifeline) = Desk::with_session(|_| {});
    let _host = desk.host_in(SessionLocation::Host);
    let elsewhere = tempfile::tempdir().expect("another directory");
    let images = desk.state.join("images");

    symlink(elsewhere.path(), &images).expect("a link");
    let reply = desk.give(PNG).await;
    desk.assert_refused(&reply, StatusCode::INTERNAL_SERVER_ERROR, NOT_OWN_DIRECTORY);

    fs::remove_file(&images).expect("the link is removed");
    fs::write(&images, "").expect("a file");
    let reply = desk.give(PNG).await;
    desk.assert_refused(&reply, StatusCode::INTERNAL_SERVER_ERROR, NOT_OWN_DIRECTORY);

    fs::remove_file(&images).expect("the file is removed");
    fs::create_dir(&images).expect("a directory");
    symlink(elsewhere.path(), images.join("work")).expect("a link");
    let reply = desk.give(PNG).await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(reply.error(), NOT_OWN_DIRECTORY);
    assert_eq!(desk.board.events(), Vec::<Value>::new());

    let written = fs::read_dir(elsewhere.path()).expect("the other directory");
    assert_eq!(written.count(), 0);
}

#[tokio::test]
async fn a_state_directory_whose_path_cannot_be_pasted_is_refused() {
    for name in ["it's", "a \"board\"", "back\\slash", "two\nlines"] {
        let (desk, _lifeline) = Desk::with_session(|config| config.state_dir.push(name));
        let _host = desk.host_in(SessionLocation::Host);

        let reply = desk.give(PNG).await;

        desk.assert_refused(&reply, StatusCode::INTERNAL_SERVER_ERROR, PATH_CHARACTER);
    }
}

#[tokio::test]
async fn the_images_directory_is_swept_when_the_server_starts() {
    let desk = Desk::new();
    let _host = desk.host_in(SessionLocation::Host);
    let now = Timestamp::now();
    let old = desk.stored("work", now - Duration::from_hours(25));
    let recent = desk.stored("work", now - Duration::from_hours(1));
    let of_a_gone_host = desk.stored("gone", now);

    let background = desk.board.app.spawn_background().expect("background tasks");

    tokio::time::timeout(SWEPT_WITHIN, async {
        while old.exists() || of_a_gone_host.parent().is_some_and(Path::exists) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the directory is swept");
    assert!(recent.exists());

    desk.board.app.shutdown().cancel();
    tokio::time::timeout(SWEPT_WITHIN, background)
        .await
        .expect("the background tasks end with the server")
        .expect("no background task fails");
}

#[tokio::test]
async fn a_live_session_on_the_host_takes_images_until_it_ends() {
    let (desk, lifeline) = Desk::with_session(|_| {});
    assert_eq!(desk.shown_images().await, Some(json!(true)));

    drop(lifeline);

    assert_eq!(desk.shown_images().await, None);
}

#[tokio::test]
async fn a_session_that_is_not_controllable_takes_no_images() {
    let desk = Desk::new();
    desk.write_board(None);
    let _lifeline = desk.live();

    assert_eq!(desk.shown_images().await, None);
}

#[tokio::test]
async fn a_session_in_a_cage_takes_images_only_where_it_can_read_them() {
    let under_a_work_root = |config: &mut Config| {
        config.start.cage_work_roots = vec![config.state_dir.clone()];
        config.state_dir.push("board");
    };
    let elsewhere = |config: &mut Config| {
        config.start.cage_work_roots = vec!["/home/tester/work".into()];
    };
    for (desk, shown) in [
        (Desk::with_config(under_a_work_root), Some(json!(true))),
        (Desk::with_config(elsewhere), None),
    ] {
        desk.write_board_in("cage", Some("work"));
        let _lifeline = desk.live();

        assert_eq!(desk.shown_images().await, shown);
    }
}

#[tokio::test]
async fn a_session_in_an_unknown_location_takes_no_images() {
    let desk = Desk::new();
    desk.write_board_in("elsewhere", Some("work"));
    let _lifeline = desk.live();

    assert_eq!(desk.shown_images().await, None);
}
