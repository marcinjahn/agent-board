//! Registration reports that show a session key, against stand-in session hosts.
//!
//! No assertion message holds a key: a failed test must not print one.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::future::pending;
use std::os::unix::process::parent_id;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::common::{Harness, Reply, capture_logs, logged};
use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::secret::{SecretDigest, SessionKey};
use board_session_host::socket_dir::{NameClaim, SessionName, SocketDirectory};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinHandle;

const CWD: &str = "/home/user/code/api";
/// A process id that is no ancestor of this test, whether or not a process has it.
const ELSEWHERE: u32 = u32::MAX - 1;

const NOT_ITS_TERMINAL: &str = "this Claude does not run under the terminal its session key was \
                                made for, so its tab gets no link to a terminal: start it with \
                                `agent-board launch`";
const LINKED_ELSEWHERE: &str = "the board's tab of this session belongs to another terminal that \
                                still runs: end that one, then resume this session again";
const KEY_NOT_CHECKED: &str = "the board could not check this session's key just now, so its tab \
                               was left as it is: if the tab does not show this terminal after \
                               your next prompt, resume this session again";

/// The process that reports a session, which is this test.
fn own_pid() -> u32 {
    std::process::id()
}

/// How a stand-in session host answers when it is asked for its session key.
#[derive(Clone, Copy)]
enum Asked {
    Answers,
    /// Never answers.
    Hangs,
    /// Refuses, as a session host does that is older than session keys.
    KnowsNoKeys,
}

/// What a stand-in session host does before it answers the listing with this number, from 1 on.
type OnListing = Arc<dyn Fn(usize) + Send + Sync>;

/// A stand-in session host.
struct Host {
    name: SessionName,
    key: SessionKey,
    serving: JoinHandle<()>,
    claim: NameClaim,
}

/// A board and the directory its session hosts listen in.
struct Desk {
    board: Harness,
    _sockets: TempDir,
    directory: SocketDirectory,
}

impl Desk {
    fn new() -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let path = sockets.path().to_owned();
        let board = Harness::with_config(|config| config.control_sockets = Some(path));
        let directory = SocketDirectory::new(sockets.path().to_owned());
        Self {
            board,
            _sockets: sockets,
            directory,
        }
    }

    /// Starts the session host `name` that runs the program `program_pid`.
    fn host(&self, name: &str, program_pid: u32) -> Host {
        self.host_that(name, program_pid, Asked::Answers, Arc::new(|_| {}))
    }

    fn host_that(&self, name: &str, program_pid: u32, asked: Asked, on_listing: OnListing) -> Host {
        let name: SessionName = name.parse().expect("a session name");
        let key = SessionKey::random().expect("a session key");
        let claim = self.directory.claim(&name).expect("a free name");
        let listener =
            UnixListener::bind(self.directory.socket_path(&name)).expect("a control socket");
        let info = info(&name, program_pid);
        let digest = key.digest();
        let listings = Arc::new(AtomicUsize::new(0));
        let serving = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (info, on_listing) = (info.clone(), Arc::clone(&on_listing));
                let listings = Arc::clone(&listings);
                tokio::spawn(async move {
                    let on_listing = || on_listing(listings.fetch_add(1, Ordering::SeqCst) + 1);
                    answer(stream, info, digest, asked, on_listing).await;
                });
            }
        });
        Host {
            name,
            key,
            serving,
            claim,
        }
    }

    /// Reports the session `sid` from this test, with `authorization` if there is one.
    async fn register(&self, sid: &str, authorization: Option<&str>) -> Reply {
        register(&self.board, sid, authorization).await
    }

    async fn register_with(&self, sid: &str, key: &SessionKey) -> Reply {
        self.register(sid, Some(&bearer(key))).await
    }

    fn board_text(&self, sid: &str) -> String {
        fs::read_to_string(self.board.path(&format!("boards/{sid}.json"))).expect("the board file")
    }

    fn has_board(&self, sid: &str) -> bool {
        self.board.path(&format!("boards/{sid}.json")).exists()
    }

    /// The outcomes in the event log, each with its reason, if it has one.
    fn outcomes(&self) -> Vec<(String, Option<String>)> {
        let text = |entry: &Value, field: &str| entry[field].as_str().map(str::to_owned);
        self.board
            .events()
            .iter()
            .filter(|entry| entry["event"] == "registration")
            .map(|entry| {
                let outcome = text(entry, "outcome").expect("an outcome");
                (outcome, text(entry, "reason"))
            })
            .collect()
    }

    fn assert_linked(&self, sid: &str, host: &Host) {
        let link = &self.board.read_board(sid)["link"];
        assert_eq!(link["name"], host.name.as_str());
        assert_eq!(link["programPid"], own_pid());
        assert_eq!(link["cwd"], CWD);
    }
}

impl Host {
    /// Goes as a session host does.
    async fn end(self, directory: &SocketDirectory) {
        self.serving.abort();
        let _ = self.serving.await;
        fs::remove_file(directory.socket_path(&self.name)).expect("its control socket");
        self.claim.release().expect("its name");
    }
}

async fn register(board: &Harness, sid: &str, authorization: Option<&str>) -> Reply {
    let report = json!({"hostPid": own_pid(), "cwd": CWD});
    send(board, sid, authorization, &report).await
}

async fn send(board: &Harness, sid: &str, authorization: Option<&str>, report: &Value) -> Reply {
    let mut request = board
        .request(Method::POST, &format!("/api/sessions/{sid}/registration"))
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(authorization) = authorization {
        request = request.header(header::AUTHORIZATION, authorization);
    }
    let request = request
        .body(Body::from(report.to_string()))
        .expect("a request");
    board.send(request).await
}

fn bearer(key: &SessionKey) -> String {
    format!("Bearer {}", key.expose())
}

fn info(name: &SessionName, program_pid: u32) -> SessionInfo {
    SessionInfo {
        name: name.to_string(),
        kind: SessionKind::Claude,
        location: SessionLocation::Host,
        directory: CWD.to_owned(),
        program_pid,
        session_host_pids: Vec::new(),
        size: Size { cols: 80, rows: 24 },
        viewers: Vec::new(),
        size_owner: None,
        takes_deliveries: false,
        resumed_start: None,
    }
}

async fn answer(
    mut stream: UnixStream,
    info: SessionInfo,
    digest: SecretDigest,
    asked: Asked,
    on_listing: impl Fn(),
) {
    let Ok(opened) = protocol::accept(&mut stream, &Hello::new(Role::SessionHost)).await else {
        return;
    };
    let message = match (opened.peer.role, asked) {
        (Role::SessionKey, Asked::Answers) => Message::SessionKey { digest },
        (Role::SessionKey, Asked::Hangs) => pending().await,
        (Role::SessionKey, Asked::KnowsNoKeys) => Message::Refused {
            reason: "unknown role".to_owned(),
        },
        _ => {
            on_listing();
            Message::SessionInfo(info)
        }
    };
    let _ = protocol::write_message(&mut stream, &message).await;
}

/// A board of a session with an item, linked to `link` if there is one.
fn board_with(link: Option<(&str, u32)>) -> Value {
    let mut board = json!({
        "version": 1,
        "seq": 3,
        "session": {"title": "Work", "archived": false},
        "items": {"todo": {"kind": "action", "status": "open", "title": "T", "seq": 2}},
        "deliveries": {},
    });
    if let Some((name, program_pid)) = link {
        board["link"] = json!({
            "name": name,
            "programPid": program_pid,
            "location": "host",
            "cwd": "/home/user/code/other",
        });
    }
    board
}

fn assert_refused(reply: &Reply, message: &str) {
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.error(), message);
}

fn assert_controllable(reply: &Reply, controllable: bool) {
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json(), json!({"controllable": controllable}));
}

fn linked() -> (String, Option<String>) {
    ("linked".to_owned(), None)
}

fn refused(reason: &str) -> (String, Option<String>) {
    ("refused".to_owned(), Some(reason.to_owned()))
}

#[tokio::test]
async fn a_live_session_cannot_take_the_board_of_another_with_its_own_key() {
    let desk = Desk::new();
    let own = desk.host("own", own_pid());
    let _other = desk.host("other", ELSEWHERE);
    desk.board
        .write_board("theirs", &board_with(Some(("other", ELSEWHERE))));
    assert_controllable(&desk.register_with("mine", &own.key).await, true);
    let (mine, theirs) = (desk.board_text("mine"), desk.board_text("theirs"));

    let reply = desk.register_with("theirs", &own.key).await;

    assert_refused(&reply, LINKED_ELSEWHERE);
    assert_eq!(desk.board_text("theirs"), theirs);
    assert_eq!(desk.board_text("mine"), mine);
    assert_eq!(desk.outcomes(), [linked(), refused("linked_elsewhere")]);
}

#[tokio::test]
async fn a_repeated_registration_report_of_a_second_program_is_refused_as_its_first_one() {
    let desk = Desk::new();
    let own = desk.host("own", own_pid());
    let _other = desk.host("other", ELSEWHERE);
    desk.board
        .write_board("s", &board_with(Some(("other", ELSEWHERE))));
    let before = desk.board_text("s");
    let key = bearer(&own.key);

    for again in [false, true] {
        let report = json!({"hostPid": own_pid(), "cwd": CWD, "again": again});
        let reply = send(&desk.board, "s", Some(&key), &report).await;
        assert_refused(&reply, LINKED_ELSEWHERE);
    }

    assert_eq!(desk.board_text("s"), before);
    assert_eq!(desk.outcomes(), vec![refused("linked_elsewhere"); 2]);
    let last = desk.board.events().pop().expect("an entry");
    assert_eq!(last["again"], true);
}

#[tokio::test]
async fn the_key_of_the_own_session_host_links_a_board_that_no_other_one_holds() {
    let desk = Desk::new();
    let own = desk.host("own", own_pid());
    let _other = desk.host("other", ELSEWHERE);
    desk.board.write_board("unlinked", &board_with(None));
    desk.board
        .write_board("own", &board_with(Some(("own", own_pid()))));
    desk.board
        .write_board("gone", &board_with(Some(("gone", ELSEWHERE))));
    // The name lives on under another program.
    desk.board
        .write_board("replaced", &board_with(Some(("other", ELSEWHERE - 1))));

    // The own board first: each of the next takes the link from the one before.
    for sid in ["own", "new", "unlinked", "gone", "replaced"] {
        assert_controllable(&desk.register_with(sid, &own.key).await, true);
        desk.assert_linked(sid, &own);
    }

    assert_eq!(desk.outcomes(), vec![linked(); 5]);
}

#[tokio::test]
async fn a_board_can_be_taken_once_its_session_host_has_ended() {
    let desk = Desk::new();
    let own = desk.host("own", own_pid());
    let other = desk.host("other", ELSEWHERE);
    desk.board
        .write_board("s", &board_with(Some(("other", ELSEWHERE))));
    assert_refused(&desk.register_with("s", &own.key).await, LINKED_ELSEWHERE);

    other.end(&desk.directory).await;

    assert_controllable(&desk.register_with("s", &own.key).await, true);
    desk.assert_linked("s", &own);
}

#[tokio::test]
async fn a_link_that_changes_while_its_session_host_is_asked_is_looked_at_again() {
    let desk = Desk::new();
    let own = desk.host("own", own_pid());
    let _third = desk.host("third", ELSEWHERE);
    let file = desk.board.path("boards/s.json");
    let changed = board_with(Some(("third", ELSEWHERE))).to_string();
    // Its first listing is the one that finds the session host of the report.
    let _other = desk.host_that(
        "other",
        ELSEWHERE - 1,
        Asked::Answers,
        Arc::new(move |listing| {
            if listing == 2 {
                fs::write(&file, &changed).expect("the board file");
            }
        }),
    );
    desk.board
        .write_board("s", &board_with(Some(("other", ELSEWHERE - 2))));

    let reply = desk.register_with("s", &own.key).await;

    assert_refused(&reply, LINKED_ELSEWHERE);
    assert_eq!(desk.board.read_board("s")["link"]["name"], "third");
}

#[tokio::test]
async fn a_session_key_outside_its_session_host_links_nothing() {
    let desk = Desk::new();
    let other = desk.host("other", ELSEWHERE);
    desk.board.write_board("s", &board_with(None));
    let before = desk.board_text("s");

    for sid in ["s", "new"] {
        assert_refused(&desk.register_with(sid, &other.key).await, NOT_ITS_TERMINAL);
    }
    let _own = desk.host("own", own_pid());
    for sid in ["s", "new"] {
        assert_refused(&desk.register_with(sid, &other.key).await, NOT_ITS_TERMINAL);
    }

    assert_eq!(desk.board_text("s"), before);
    assert!(!desk.has_board("new"));
    assert_eq!(desk.outcomes(), vec![refused("not_its_terminal"); 4]);
}

#[tokio::test]
async fn a_dead_session_key_links_nothing() {
    let desk = Desk::new();
    let _own = desk.host("own", own_pid());
    let dead = SessionKey::random().expect("a session key");

    assert_refused(&desk.register_with("s", &dead).await, NOT_ITS_TERMINAL);
    let malformed = desk.register("s", Some("Bearer abs_example")).await;
    assert_refused(&malformed, NOT_ITS_TERMINAL);

    assert!(!desk.has_board("s"));
}

#[tokio::test]
async fn a_nested_run_with_an_inherited_session_key_is_answered_as_ever() {
    let desk = Desk::new();
    let own = desk.host("own", parent_id());
    let dead = SessionKey::random().expect("a session key");

    for key in [&own.key, &dead] {
        assert_controllable(&desk.register_with("s", key).await, false);
    }

    assert!(!desk.has_board("s"));
    assert_eq!(desk.outcomes(), vec![("nested_run".to_owned(), None); 2]);
}

#[tokio::test]
async fn a_report_without_a_session_key_takes_a_board_as_ever() {
    let desk = Desk::new();
    let own = desk.host("own", own_pid());
    let _other = desk.host("other", ELSEWHERE);

    for authorization in [None, Some("Bearer example"), Some("Basic abs_example")] {
        desk.board
            .write_board("s", &board_with(Some(("other", ELSEWHERE))));

        assert_controllable(&desk.register("s", authorization).await, true);
        desk.assert_linked("s", &own);
    }
}

#[tokio::test]
async fn without_a_control_socket_directory_a_session_key_changes_nothing() {
    let board = Harness::new();
    let key = SessionKey::random().expect("a session key");
    board.write_board("s", &board_with(Some(("other", ELSEWHERE))));

    let reply = register(&board, "s", Some(&bearer(&key))).await;

    assert_controllable(&reply, false);
    assert!(board.read_board("s").get("link").is_none());
}

#[tokio::test]
async fn a_session_host_that_does_not_answer_in_time_leaves_the_board_as_it_was() {
    let desk = Desk::new();
    let own = desk.host_that("own", own_pid(), Asked::Hangs, Arc::new(|_| {}));
    desk.board.write_board("s", &board_with(None));
    let before = desk.board_text("s");

    let reply = desk.register_with("s", &own.key).await;

    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.error(), KEY_NOT_CHECKED);
    assert_eq!(desk.board_text("s"), before);
    assert_eq!(desk.outcomes(), [refused("key_not_checked")]);
}

#[tokio::test]
async fn a_session_host_older_than_session_keys_does_not_hold_up_the_others() {
    let desk = Desk::new();
    let own = desk.host("own", own_pid());
    let _old = desk.host_that("old", ELSEWHERE, Asked::KnowsNoKeys, Arc::new(|_| {}));
    desk.board
        .write_board("theirs", &board_with(Some(("old", ELSEWHERE))));

    assert_controllable(&desk.register_with("mine", &own.key).await, true);
    assert_refused(
        &desk.register_with("theirs", &own.key).await,
        LINKED_ELSEWHERE,
    );
}

#[tokio::test]
async fn a_program_of_a_session_host_older_than_session_keys_is_not_let_in_by_another_key() {
    let desk = Desk::new();
    let other = desk.host("other", ELSEWHERE);
    let _own = desk.host_that("own", own_pid(), Asked::KnowsNoKeys, Arc::new(|_| {}));

    assert_controllable(&desk.register("mine", None).await, true);
    assert_refused(&desk.register_with("s", &other.key).await, NOT_ITS_TERMINAL);
}

#[tokio::test]
async fn neither_a_session_key_nor_its_digest_is_answered_logged_or_stored() {
    capture_logs();
    let desk = Desk::new();
    let own = desk.host("own", own_pid());
    let other = desk.host("other", ELSEWHERE);
    desk.board
        .write_board("theirs", &board_with(Some(("other", ELSEWHERE))));

    let mut texts = Vec::new();
    for (sid, key) in [
        ("mine", &own.key),
        ("theirs", &own.key),
        ("mine", &other.key),
    ] {
        let reply = desk.register_with(sid, key).await;
        texts.push(format!("{:?} {}", reply.headers, reply.text()));
    }
    texts.push(logged());
    texts.extend(texts_below(desk.board.dir.path()));

    assert_eq!(desk.outcomes().len(), 3);
    for key in [&own.key, &other.key] {
        let digest = String::from(key.digest());
        for text in &texts {
            assert!(!text.contains(key.expose()), "a text has the key");
            assert!(!text.contains(&digest), "a text has the digest");
        }
    }
}

/// What every file below `directory` holds.
fn texts_below(directory: &Path) -> Vec<String> {
    let mut texts = Vec::new();
    for entry in fs::read_dir(directory).expect("a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            texts.extend(texts_below(&path));
        } else {
            let bytes = fs::read(&path).expect("a file");
            texts.push(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    texts
}
