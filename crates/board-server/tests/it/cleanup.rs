//! Listing and removing what is kept for gone sessions, over the board's API.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::collections::BTreeMap;
use std::fs::{self, File, Permissions};
use std::net::SocketAddr;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::common::{Harness, Reply, assert_is_temporary, capture_logs, logged};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, StatusCode, header};
use board_core::listen::ListenAddresses;
use board_core::pause;
use board_session_host::socket_dir::SocketDirectory;
use jiff::Timestamp;
use serde_json::{Value, json};
use tempfile::TempDir;

const CLEANUP: &str = "/api/cleanup";
/// 2023-11-14T22:13:20Z.
const LONG_AGO: u64 = 1_700_000_000;
const WEEK: u64 = 7 * 24 * 60 * 60;

/// A board over temporary state and runtime directories.
struct Desk {
    board: Harness,
    runtime: TempDir,
}

impl Desk {
    fn new() -> Self {
        let runtime = tempfile::tempdir().expect("a runtime directory");
        let path = runtime.path().to_owned();
        let board = Harness::with_config(|config| config.control_sockets = Some(path));
        assert_is_temporary(board.dir.path());
        assert_is_temporary(runtime.path());
        Self { board, runtime }
    }

    fn state(&self) -> &Path {
        self.board.dir.path()
    }

    fn file(&self, relative: &str, content: &str) {
        let path = self.board.path(relative);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        fs::write(&path, content).expect("a file");
        age(&path);
    }

    fn board_of(&self, sid: &str, board: &Value) {
        self.board.write_board(sid, board);
        age(&self.board.path(&format!("boards/{sid}.json")));
    }

    /// A session nothing holds, last changed long ago.
    fn dead(&self, sid: &str) {
        self.board_of(sid, &board_titled(sid));
        self.file(&format!("sessions/{sid}.json"), "{}");
        self.file(&format!("lifelines/{sid}"), "");
    }

    /// As [`Desk::dead`], linked to the session host `name`.
    fn dead_and_linked(&self, sid: &str, name: &str) {
        self.dead(sid);
        let mut board = board_titled(sid);
        board["link"] = json!({"name": name, "programPid": 1, "location": "host", "cwd": "/made"});
        self.board_of(sid, &board);
    }

    fn has_session(&self, sid: &str) -> bool {
        self.board.path(&format!("boards/{sid}.json")).exists()
    }

    async fn list(&self) -> Value {
        let reply = self.send(&self.request(None)).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        reply.json()
    }

    async fn remove(&self, ids: &[&str]) -> Value {
        let reply = self.send(&self.request(Some(ids))).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        reply.json()
    }

    fn request(&self, remove: Option<&[&str]>) -> Value {
        let mut request = json!({"stateDir": self.state(), "olderThanSeconds": WEEK});
        if let Some(ids) = remove {
            request["remove"] = json!(ids);
        }
        request
    }

    /// Asks for a cleanup as the user's own command does.
    async fn send(&self, body: &Value) -> Reply {
        self.board.post_over_owners_channel(CLEANUP, body).await
    }

    /// Every file and directory of the state directory, with its content and time.
    fn tree(&self) -> BTreeMap<PathBuf, (Option<Vec<u8>>, SystemTime)> {
        let mut tree = BTreeMap::new();
        let mut directories = vec![self.state().to_owned()];
        while let Some(directory) = directories.pop() {
            for entry in fs::read_dir(directory).expect("a directory") {
                let path = entry.expect("an entry").path();
                let metadata = fs::symlink_metadata(&path).expect("metadata");
                let content = metadata.is_file().then(|| fs::read(&path).expect("a file"));
                if metadata.is_dir() {
                    directories.push(path.clone());
                }
                tree.insert(path, (content, metadata.modified().expect("a time")));
            }
        }
        tree
    }
}

fn age(path: &Path) {
    File::open(path)
        .expect("something to age")
        .set_modified(UNIX_EPOCH + Duration::from_secs(LONG_AGO))
        .expect("a time that can be set");
}

fn board_titled(title: &str) -> Value {
    json!({"version": 1, "seq": 1, "session": {"title": title}, "items": {}, "deliveries": {}})
}

fn ids(entries: &Value) -> Vec<&str> {
    entries
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| entry["id"].as_str().expect("an id"))
        .collect()
}

fn size_of(value: &Value) -> u64 {
    u64::try_from(value.to_string().len()).expect("a small file")
}

#[tokio::test]
async fn a_listing_has_exactly_the_entries_their_size_and_what_stays_in_doubt() {
    let desk = Desk::new();
    desk.dead("s1");
    let mut archived = board_titled("s1");
    archived["session"]["archived"] = json!(true);
    desk.board_of("s1", &archived);
    let host_file = desk.runtime.path().join("gone.error");
    fs::write(&host_file, "failed").expect("a file");
    age(&host_file);
    desk.file("layouts/7.json", "abc");
    desk.file("boards/broken.json", "not a board");
    let board_bytes = fs::metadata(desk.board.path("boards/s1.json"))
        .expect("a board")
        .len();

    let listing = desk.list().await;

    let unclear = listing["unclear"][0]["reason"].clone();
    assert!(unclear.as_str().is_some_and(|reason| !reason.is_empty()));
    assert_eq!(
        listing,
        json!({
            "entries": [
                {
                    "id": "session/s1",
                    "kind": "session",
                    "name": "s1",
                    "archived": true,
                    "lastChanged": "2023-11-14T22:13:20Z",
                    "bytes": board_bytes + size_of(&json!({})),
                },
                {
                    "id": "layout/7",
                    "kind": "layout",
                    "name": "7",
                    "lastChanged": "2023-11-14T22:13:20Z",
                    "bytes": 3,
                },
            ],
            "bytes": board_bytes + size_of(&json!({})) + 3,
            "unclear": [{"name": "broken", "reason": unclear}],
            "heldBack": {
                "names": ["gone"],
                "boards": [{"name": "broken", "reason": unclear}],
            },
        })
    );
}

#[tokio::test]
async fn a_listing_changes_nothing() {
    let desk = Desk::new();
    desk.dead_and_linked("s1", "gone");
    desk.file("layouts/7.json", "abc");
    let before = desk.tree();

    let listing = desk.list().await;

    assert_eq!(ids(&listing["entries"]), ["session/s1", "layout/7"]);
    assert_eq!(desk.tree(), before);
}

#[tokio::test]
async fn only_what_the_request_names_is_removed() {
    capture_logs();
    let desk = Desk::new();
    desk.dead("named-session");
    desk.dead("unlisted-session");

    let report = desk
        .remove(&["session/named-session", "session/no-such-session"])
        .await;

    assert_eq!(ids(&report["removed"]), ["session/named-session"]);
    assert_eq!(report["bytes"], report["removed"][0]["bytes"]);
    assert_eq!(report["kept"], json!([]));
    assert_eq!(report["failed"], json!([]));
    assert!(!desk.has_session("named-session"));
    assert!(!desk.board.path("sessions/named-session.json").exists());
    assert!(!desk.board.path("lifelines/named-session").exists());
    assert!(desk.has_session("unlisted-session"));
    let log = logged();
    assert!(log.contains("cleaned up session named-session"), "{log}");
    assert!(!log.contains("unlisted-session"), "{log}");
}

#[tokio::test]
async fn a_paused_session_is_kept_and_counted_also_when_the_request_names_it() {
    let desk = Desk::new();
    desk.dead("gone");
    for sid in ["paused", "paused-too"] {
        desk.dead(sid);
        let pressed = desk.board.change_board(sid, |board| {
            pause::press(board, sid, false, Timestamp::UNIX_EPOCH)
        });
        assert!(pressed.changed);
        age(&desk.board.path(&format!("boards/{sid}.json")));
    }

    let listing = desk.list().await;
    assert_eq!(ids(&listing["entries"]), ["session/gone"]);
    assert_eq!(listing["pausedKept"], 2);

    let report = desk.remove(&["session/gone", "session/paused"]).await;
    assert_eq!(ids(&report["removed"]), ["session/gone"]);
    assert_eq!(report["pausedKept"], 2);
    assert!(desk.has_session("paused") && desk.has_session("paused-too"));
}

#[tokio::test]
async fn what_cannot_be_removed_is_told_as_failed_and_logged() {
    capture_logs();
    let desk = Desk::new();
    desk.dead("stuck-session");
    let records = desk.board.path("sessions");
    fs::set_permissions(&records, Permissions::from_mode(0o500)).expect("permissions");

    let report = desk.remove(&["session/stuck-session"]).await;

    fs::set_permissions(&records, Permissions::from_mode(0o700)).expect("permissions");
    assert_eq!(report["removed"], json!([]));
    assert_eq!(report["failed"][0]["id"], "session/stuck-session");
    assert!(report["failed"][0]["error"].is_string());
    assert!(desk.has_session("stuck-session"));
    let log = logged();
    assert!(
        log.contains("cannot clean up session/stuck-session: "),
        "{log}"
    );
}

#[tokio::test]
async fn owners_channel_only_the_port_never_answers_a_cleanup() {
    let mut desk = Desk::new();
    desk.board = Harness::with_config(|config| {
        config.control_sockets = Some(desk.runtime.path().to_owned());
        config.listen = ListenAddresses::new(Vec::new(), vec!["board.lan".to_owned()]);
    });
    assert_is_temporary(desk.board.dir.path());
    desk.dead("s1");
    let before = desk.tree();
    let removal = desk.request(Some(&["session/s1"])).to_string();
    let loopback = format!("127.0.0.1:{}", desk.board.port);
    let named = format!("board.lan:{}", desk.board.port);
    let forwarded: &[(&str, &str)] = &[
        ("X-Forwarded-For", "192.168.1.5"),
        ("X-Forwarded-Host", "board.lan"),
        ("X-Forwarded-Proto", "https"),
    ];
    let forged: &[(&str, &str)] = &[
        ("OwnersChannel", "true"),
        ("X-Owners-Channel", "owner"),
        ("Authorization", "Bearer owner"),
    ];

    for peer in [
        None,
        Some("127.0.0.1"),
        Some("::1"),
        Some("::ffff:127.0.0.1"),
        Some("192.168.1.5"),
        Some("::ffff:192.168.1.5"),
    ] {
        for (host, headers) in [
            (loopback.as_str(), &[][..]),
            (loopback.as_str(), forwarded),
            (loopback.as_str(), forged),
            (named.as_str(), &[]),
            ("board.lan", &[]),
        ] {
            for body in [removal.as_str(), "{}"] {
                let mut request = Harness::request_to(host, Method::POST, CLEANUP)
                    .header(header::CONTENT_TYPE, "application/json");
                for &(name, value) in headers {
                    request = request.header(name, value);
                }
                if let Some(peer) = peer {
                    let peer = SocketAddr::new(peer.parse().expect("an address"), 47434);
                    request = request.extension(ConnectInfo(peer));
                }
                let request = request.body(Body::from(body.to_owned())).expect("request");
                let reply = desk.board.send_as_is(request).await;
                let sent = format!("{peer:?} {host} {headers:?} {body}");
                assert_eq!(reply.status, StatusCode::FORBIDDEN, "{sent}");
                let error = reply.error();
                assert!(error.contains("`agent-board cleanup`"), "{sent}: {error}");
            }
        }
    }
    assert_eq!(desk.tree(), before);

    let report = desk.remove(&["session/s1"]).await;
    assert_eq!(ids(&report["removed"]), ["session/s1"]);
}

#[tokio::test]
async fn a_request_for_another_state_directory_is_refused() {
    let desk = Desk::new();
    desk.dead("s1");
    let other = Desk::new();
    let before = desk.tree();

    for meant in [other.state().to_owned(), desk.state().join("missing")] {
        let mut request = desk.request(Some(&["session/s1"]));
        request["stateDir"] = json!(meant);
        let reply = desk.send(&request).await;
        assert_eq!(reply.status, StatusCode::CONFLICT, "{}", meant.display());
        assert!(
            reply
                .error()
                .starts_with("the board server has another state directory: ")
        );
    }
    assert_eq!(desk.tree(), before);

    let link = other.state().join("link");
    symlink(desk.state(), &link).expect("a symlink");
    let mut request = desk.request(None);
    request["stateDir"] = json!(link);
    let reply = desk.send(&request).await;
    assert_eq!(ids(&reply.json()["entries"]), ["session/s1"]);
}

#[tokio::test]
async fn a_body_that_is_not_exactly_a_cleanup_request_is_refused() {
    let desk = Desk::new();
    desk.dead("s1");
    let before = desk.tree();
    let state = json!(desk.state());

    for body in [
        "{}".to_owned(),
        format!(r#"{{"stateDir": {state}}}"#),
        r#"{"olderThanSeconds": 0}"#.to_owned(),
        r#"{"stateDir": "relative", "olderThanSeconds": 0}"#.to_owned(),
        r#"{"stateDir": 1, "olderThanSeconds": 0}"#.to_owned(),
        format!(r#"{{"stateDir": {state}, "olderThanSeconds": -1}}"#),
        format!(r#"{{"stateDir": {state}, "olderThanSeconds": 1.5}}"#),
        format!(r#"{{"stateDir": {state}, "olderThanSeconds": "0"}}"#),
        format!(r#"{{"stateDir": {state}, "olderThanSeconds": 18446744073709551616}}"#),
        format!(r#"{{"stateDir": {state}, "olderThanSeconds": 0, "remove": "session/s1"}}"#),
        format!(r#"{{"stateDir": {state}, "olderThanSeconds": 0, "remove": [1]}}"#),
        format!(r#"{{"stateDir": {state}, "olderThanSeconds": 0, "remove": null}}"#),
        format!(r#"{{"stateDir": {state}, "olderThanSeconds": 0, "dryRun": true}}"#),
    ] {
        let request = desk
            .board
            .request(Method::POST, CLEANUP)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.clone()))
            .expect("request");
        let reply = desk.board.send_over_owners_channel(request).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(desk.tree(), before);
}

#[tokio::test]
async fn other_methods_content_types_and_hosts_are_refused_as_elsewhere() {
    let desk = Desk::new();
    desk.dead("s1");
    let body = desk.request(Some(&["session/s1"])).to_string();

    let reply = desk.board.get(CLEANUP).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    let reply = desk.board.patch(CLEANUP, &json!({})).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    for method in [Method::PUT, Method::DELETE] {
        let request = desk.board.request(method, CLEANUP).body(Body::empty());
        let reply = desk
            .board
            .send_over_owners_channel(request.expect("request"))
            .await;
        assert_eq!(reply.status, StatusCode::NOT_IMPLEMENTED);
    }
    let request = desk
        .board
        .request(Method::POST, CLEANUP)
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(body.clone()));
    let reply = desk
        .board
        .send_over_owners_channel(request.expect("request"))
        .await;
    assert_eq!(reply.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let request = Harness::request_to("evil.example", Method::POST, CLEANUP)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body));
    let reply = desk
        .board
        .send_over_owners_channel(request.expect("request"))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);

    assert!(desk.has_session("s1"));
}

#[tokio::test]
async fn a_session_that_comes_into_use_after_the_listing_stays() {
    let desk = Desk::new();
    desk.dead("revived");
    desk.dead_and_linked("hosted", "work");
    let listing = desk.list().await;
    assert_eq!(listing["entries"].as_array().map(Vec::len), Some(2));

    let lifeline = File::open(desk.board.path("lifelines/revived")).expect("a lifeline");
    lifeline.try_lock().expect("nothing else locks it");
    let claim = SocketDirectory::new(desk.runtime.path().to_owned())
        .claim(&"work".parse().expect("a session name"))
        .expect("the name is free");
    let report = desk.remove(&["session/revived", "session/hosted"]).await;

    assert_eq!(report["removed"], json!([]));
    assert!(desk.has_session("revived"));
    assert!(desk.has_session("hosted"));
    drop(claim);
}

#[tokio::test]
async fn a_removed_session_is_gone_from_the_board_with_what_its_events_told() {
    let desk = Desk::new();
    desk.dead_and_linked("s1", "gone");
    let mut board = desk.board.read_board("s1");
    board["session"]["initiativeDir"] = json!("/made/plan");
    desk.board_of("s1", &board);
    let reply = desk
        .board
        .post(
            "/api/sessions/s1/events",
            &json!({
                "name": "gone",
                "event": "PreToolUse",
                "tool": "Bash",
                "callId": "call-1",
                "description": "Run the made-up tests",
                "at": "2023-11-14T22:13:20Z",
            }),
        )
        .await;
    assert_eq!(reply.json()["result"], "taken", "{}", reply.text());
    let session = desk.board.get("/api/sessions/s1").await.json();
    assert!(!session["derivedNow"].is_null(), "{session}");
    let reply = desk
        .board
        .post(
            "/api/sessions/s1/events",
            &json!({
                "name": "gone",
                "event": "SubagentStart",
                "agentId": "agent-1",
                "at": "2023-11-14T22:13:20Z",
            }),
        )
        .await;
    assert_eq!(reply.json()["result"], "taken", "{}", reply.text());
    let timeline = desk.board.path("private/timelines/s1.jsonl");
    assert!(timeline.exists());
    age(&desk.board.path("boards/s1.json"));

    let report = desk.remove(&["session/s1"]).await;

    assert_eq!(ids(&report["removed"]), ["session/s1"]);
    assert!(!timeline.exists());
    let board = desk.board.get("/api/board").await.json();
    assert_eq!(board["sessions"], json!([]));
    desk.board.write_board("s1", &board_titled("again"));
    let session = desk.board.get("/api/sessions/s1").await.json();
    assert!(session["derivedNow"].is_null(), "{session}");
}

#[tokio::test]
async fn a_removed_session_leaves_neither_its_dialog_nor_its_last_message() {
    let asked = json!({
        "event": "PreToolUse",
        "tool": "AskUserQuestion",
        "callId": "call-1",
        "questions": [{"question": "Which numbat?", "options": [{"label": "The first"}]}],
    });
    let stopped = json!({"event": "Stop", "excerpt": "All wombats are parsed."});
    for (mut event, field) in [(asked, "mirroredItems"), (stopped, "excerpt")] {
        let desk = Desk::new();
        desk.dead_and_linked("s1", "gone");
        event["name"] = json!("gone");
        event["at"] = json!("2023-11-14T22:13:20Z");
        let reply = desk.board.post("/api/sessions/s1/events", &event).await;
        assert_eq!(reply.json()["result"], "taken", "{}", reply.text());
        let board = desk.board.get("/api/board").await.json();
        assert!(!board["sessions"][0][field].is_null(), "{board}");
        age(&desk.board.path("boards/s1.json"));

        let report = desk.remove(&["session/s1"]).await;

        assert_eq!(ids(&report["removed"]), ["session/s1"]);
        desk.board.write_board("s1", &board_titled("again"));
        let board = desk.board.get("/api/board").await.json();
        assert_eq!(board["sessions"][0]["id"], "s1", "{board}");
        assert!(board["sessions"][0].get(field).is_none(), "{board}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removal_and_other_writes_of_boards_lose_nothing() {
    let desk = Desk::new();
    let dead: Vec<String> = (0..20).map(|number| format!("dead{number}")).collect();
    for sid in &dead {
        desk.dead(sid);
    }
    let dead_ids: Vec<String> = dead.iter().map(|sid| format!("session/{sid}")).collect();
    let dead_ids: Vec<&str> = dead_ids.iter().map(String::as_str).collect();

    for number in 0..4 {
        let sid = format!("new{number}");
        desk.board.write_board(&sid, &board_titled(&sid));
    }

    let writes = async {
        for number in 0..40 {
            let path = format!("/api/sessions/new{}/items/{number}", number % 4);
            let body = json!({"title": "made up", "order": number});
            let reply = desk.board.patch(&path, &body).await;
            assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        }
    };
    let ((), report) = tokio::join!(writes, desk.remove(&dead_ids));

    assert_eq!(report["removed"].as_array().map(Vec::len), Some(20));
    for sid in &dead {
        assert!(!desk.has_session(sid));
    }
    for number in 0..40 {
        let board = desk.board.read_board(&format!("new{}", number % 4));
        assert_eq!(board["items"][number.to_string()]["order"], number);
    }
}
