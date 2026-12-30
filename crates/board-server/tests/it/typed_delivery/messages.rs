//! The messages of a session's message box: which are accepted, when each is typed, and what the
//! board and its files tell of them.

use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

use super::*;

/// Made-up words that no other text of a test holds.
const WORDS: &str = "marmalade zeppelin";
/// The most messages that may wait to be typed.
const WAITING_MAX: usize = 20;
const NOT_RUNNING: &str = "this session is not running";
const NOT_TYPED_INTO: &str = "the board cannot type messages into this session";

impl Desk {
    /// A desk with the live session `s` in the session host `work`.
    fn with_session(items: &Value, manner: Manner) -> (Self, Host, File) {
        let desk = Self::new();
        let host = desk.host("work", manner);
        desk.board.write_board("s", &linked("work", items));
        let lifeline = desk.live("s");
        (desk, host, lifeline)
    }

    async fn post_message(&self, sid: &str, body: &Value) -> Reply {
        let path = format!("/api/sessions/{sid}/messages");
        self.board.post(&path, body).await
    }

    /// Sends a message that is accepted, and answers its id.
    async fn message(&self, text: &str) -> String {
        let reply = self.post_message("s", &json!({"text": text})).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let answer = reply.json();
        assert_eq!(answer.as_object().expect("an object").len(), 1, "{answer}");
        answer["id"].as_str().expect("an id").to_owned()
    }

    /// The members of the session about messages, null for one that is absent.
    async fn message_members(&self) -> (Value, Value) {
        let session = self.board.get("/api/sessions/s").await.json();
        let member = |name: &str| session.get(name).cloned().unwrap_or_default();
        (member("takesMessages"), member("messages"))
    }

    async fn messages(&self) -> Value {
        self.message_members().await.1
    }

    async fn until_messages(&self, expected: &Value) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let shown = self.messages().await;
            if shown == *expected {
                return;
            }
            assert!(Instant::now() < deadline, "{shown} is not {expected}");
            tokio::time::sleep(POLL).await;
        }
    }

    /// The events about messages so far, without their times.
    fn told_of_messages(&self) -> Vec<Value> {
        self.board
            .events()
            .into_iter()
            .filter(|event| event.get("message").is_some() || event["event"] == "message_requested")
            .map(|mut event| {
                event.as_object_mut().expect("an event").remove("at");
                event
            })
            .collect()
    }

    async fn until_told_of(&self, name: &str, id: &str) {
        until(&format!("told {name} of {id}"), || {
            self.told_of_messages()
                .iter()
                .any(|event| event["event"] == name && event["message"] == id)
        })
        .await;
    }

    async fn end_session(&self) {
        let event = json!({"name": "work", "event": "SessionEnd", "at": SUBMITTED_AT});
        let reply = self.board.post("/api/sessions/s/events", &event).await;
        assert_eq!(reply.json()["result"], "taken");
    }
}

fn mark(id: &str) -> String {
    format!("[[board:s-{id}]]")
}

/// The message `text` as it is typed, without its mark.
fn message_text(text: &str) -> String {
    format!("Message from the user, sent from the board (answer with a report): {text} ")
}

fn accepted(id: &str) -> Value {
    json!({
        "event": "message_requested",
        "session": "s",
        "message": id,
        "from": "a page",
        "outcome": "accepted",
    })
}

fn delivery_event(name: &str, id: &str) -> Value {
    json!({"event": name, "session": "s", "message": id})
}

/// The file of the board, which every save replaces with another one.
fn board_file(board: &Harness) -> (u64, SystemTime, Value) {
    let file = fs::metadata(board.path("boards/s.json")).expect("the board file");
    let modified = file.modified().expect("a time");
    (file.ino(), modified, board.read_board("s"))
}

fn assert_no_file_holds(directory: &Path, words: &str) {
    for entry in fs::read_dir(directory).expect("a directory") {
        let entry = entry.expect("an entry");
        let kind = entry.file_type().expect("a file type");
        if kind.is_dir() {
            assert_no_file_holds(&entry.path(), words);
        } else if kind.is_file() {
            let content = fs::read(entry.path()).expect("a file");
            let content = String::from_utf8_lossy(&content);
            assert!(!content.contains(words), "{}", entry.path().display());
        }
    }
}

#[tokio::test]
async fn a_message_is_typed_once_and_its_mark_delivers_it_without_a_write_to_the_board() {
    capture_logs();
    let items = json!({"pick": decision("Which?")});
    let (desk, host, _live) = Desk::with_session(&items, Manner::Takes);
    desk.prompt("s", "work", &[]).await;
    let before = board_file(&desk.board);

    let id = desk.message(WORDS).await;

    let typed = format!("{}{}", message_text(WORDS), mark(&id));
    host.until_typed(&[&typed]).await;
    assert!(!typed.starts_with("Board:"));
    desk.until_told_of("typed_sent", &id).await;
    assert_eq!(
        desk.message_members().await,
        (json!(true), json!([{"id": id, "state": "sending"}]))
    );

    assert_eq!(desk.prompt("s", "work", &[&mark(&id)]).await, "taken");
    assert_eq!(desk.prompt("s", "work", &[&mark(&id)]).await, "taken");

    assert_eq!(
        desk.messages().await,
        json!([{"id": id, "state": "delivered"}])
    );
    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed().len(), 1);
    assert_eq!(host.joined(), 0);
    assert_eq!(board_file(&desk.board), before);
    assert_eq!(desk.shown("s", "pick").await["status"], "open");
    assert_eq!(
        desk.told_of_messages(),
        [
            accepted(&id),
            delivery_event("typed_sent", &id),
            delivery_event("confirmed", &id),
        ]
    );
    assert_no_file_holds(&desk.board.path(""), WORDS);
    assert!(!logged().contains(WORDS));
}

#[tokio::test]
async fn the_mark_of_a_message_is_never_that_of_an_item() {
    let items = json!({"pick": decision("Which?")});
    let (desk, host, _live) = Desk::with_session(&items, Manner::Takes);
    desk.hand_back("s", "pick", &json!({"answer": "A"})).await;
    let ids = [desk.message("one").await, desk.message("two").await];
    until("typed all", || host.typed().len() == 3).await;

    assert_ne!(ids[0], ids[1]);
    for id in &ids {
        assert!(id.starts_with('m') && id.len() > 16, "{id}");
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric()), "{id}");
    }
    desk.prompt("s", "work", &["[[board:s-11]]"]).await;

    assert_eq!(desk.shown("s", "pick").await["typed"], "delivered");
    assert_eq!(
        desk.messages().await,
        json!([{"id": ids[0], "state": "sending"}, {"id": ids[1], "state": "sending"}])
    );
}

#[tokio::test]
async fn a_message_that_cannot_be_taken_is_refused_and_leaves_no_trace_of_its_text() {
    let (desk, host, _live) = Desk::with_session(&json!({}), Manner::Takes);
    desk.board
        .write_board("ended", &linked("ended", &json!({})));
    desk.board
        .write_board("old", &linked_without_the_flag("old", &json!({})));
    desk.board.write_board("unlinked", &board_with(&json!({})));
    let _others = [desk.live("old"), desk.live("unlinked")];
    let too_long = format!("{WORDS}{}", "é".repeat(50_000));
    for (sid, body, status, error) in [
        ("s", json!({}), 400, "text must be a string"),
        ("s", json!({"text": 7}), 400, "text must be a string"),
        ("s", json!({"text": ""}), 400, "the message is empty"),
        ("s", json!({"text": " \n\t"}), 400, "the message is empty"),
        (
            "s",
            json!({"text": "\u{1b}\u{7}"}),
            400,
            "the message is empty",
        ),
        (
            "s",
            json!({"text": too_long}),
            400,
            "the message is longer than 100000 bytes",
        ),
        ("ended", json!({"text": WORDS}), 409, NOT_RUNNING),
        ("old", json!({"text": WORDS}), 409, NOT_TYPED_INTO),
        ("unlinked", json!({"text": WORDS}), 409, NOT_TYPED_INTO),
    ] {
        let reply = desk.post_message(sid, &body).await;

        assert_eq!(reply.status.as_u16(), status, "{sid}: {}", reply.text());
        assert_eq!(reply.json(), json!({"error": error}), "{sid}");
    }
    let unknown = desk.post_message("unknown", &json!({"text": WORDS})).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert!(unknown.json()["error"].is_string());

    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed(), Vec::<String>::new());
    assert_eq!(desk.messages().await, Value::Null);
    let refused = [
        ("ended", NOT_RUNNING),
        ("old", NOT_TYPED_INTO),
        ("unlinked", NOT_TYPED_INTO),
    ]
    .map(|(sid, error)| {
        json!({
            "event": "message_requested",
            "session": sid,
            "from": "a page",
            "outcome": "refused",
            "error": error,
            "status": 409,
        })
    });
    assert_eq!(desk.told_of_messages(), refused);
    assert_no_file_holds(&desk.board.path(""), WORDS);
}

#[tokio::test]
async fn a_message_of_the_greatest_length_is_typed_whole() {
    let (desk, host, _live) = Desk::with_session(&json!({}), Manner::Takes);
    let longest = "é".repeat(50_000);

    desk.message(&longest).await;

    until_typed_texts(&host, &[message_text(&longest)]).await;
}

#[tokio::test]
async fn control_characters_and_marks_in_a_message_are_not_typed_as_such() {
    let (desk, host, _live) = Desk::with_session(&json!({}), Manner::Takes);

    let id = desk
        .message("a\u{1b}[201~b\r\u{7}\nsee [[board:s-3]] and [\u{1b}[board:s-4]]")
        .await;

    let text = "a[201~b\nsee [[ board:s-3]] and [[ board:s-4]]";
    host.until_typed(&[&format!("{}{}", message_text(text), mark(&id))])
        .await;
}

#[tokio::test]
async fn messages_and_answers_are_typed_in_the_order_the_user_gave_them() {
    let items = json!({
        "a": decision("First"),
        "b": decision("Second"),
        "c": decision("Fourth"),
    });
    let (desk, host, _live) = Desk::with_session(&items, Manner::ClosesWhenTold);
    let answer = json!({"answer": "A"});
    desk.hand_back("s", "a", &answer).await;
    let mut expected = vec![answer_text("a", "First", "A")];
    until_typed_texts(&host, &expected).await;

    desk.hand_back("s", "b", &answer).await;
    desk.message("third").await;
    desk.hand_back("s", "c", &answer).await;
    desk.message("fifth").await;

    for next in [
        answer_text("b", "Second", "A"),
        message_text("third"),
        answer_text("c", "Fourth", "A"),
        message_text("fifth"),
    ] {
        host.close_one();
        expected.push(next);
        until_typed_texts(&host, &expected).await;
    }
}

#[tokio::test]
async fn a_message_waits_for_the_page_that_holds_the_prompt_and_is_sent_only_then() {
    let (desk, host, _live) = Desk::with_session(&json!({}), Manner::Takes);
    let served = desk.board.serve().await;
    let mut page = desk.page(&served, "s").await;
    page.frame("holdPrompt").await;
    page.input("draft").await;
    host.until_typed(&["draft"]).await;

    let id = desk.message(WORDS).await;

    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed(), ["draft"]);
    assert_eq!(
        desk.messages().await,
        json!([{"id": id, "state": "sending"}])
    );
    // The time in which the mark has to come back runs from the send, which is not recorded yet.
    assert_eq!(desk.told_of_messages(), [accepted(&id)]);

    page.frame("releasePrompt").await;
    until("typed after the release", || host.typed().len() == 2).await;

    assert!(host.typed()[1].ends_with(&mark(&id)));
    desk.until_told_of("typed_sent", &id).await;
    assert_eq!(
        desk.messages().await,
        json!([{"id": id, "state": "sending"}])
    );
}

#[tokio::test]
async fn a_message_that_cannot_be_typed_fails_with_its_reason_until_its_mark_comes_back() {
    for (manner, reason, sent) in [
        (Manner::HangsUp, "the session does not answer", false),
        (
            Manner::ClosesEarly,
            "typing it into the session failed",
            true,
        ),
    ] {
        let (desk, host, _live) = Desk::with_session(&json!({}), manner);

        let id = desk.message(WORDS).await;

        desk.until_messages(&json!([{"id": id, "state": "failed", "error": reason}]))
            .await;
        desk.until_told_of("typed_failed", &id).await;
        let mut expected = vec![accepted(&id)];
        if sent {
            expected.push(delivery_event("typed_sent", &id));
        }
        expected.push(delivery_event("typed_failed", &id));
        assert_eq!(desk.told_of_messages(), expected, "{manner:?}");
        let tries = host.connected();
        tokio::time::sleep(QUIET).await;
        assert_eq!(host.connected(), tries, "{manner:?}: it is not tried again");

        desk.prompt("s", "work", &[&mark(&id)]).await;

        assert_eq!(
            desk.messages().await,
            json!([{"id": id, "state": "delivered"}]),
            "{manner:?}"
        );
        assert_no_file_holds(&desk.board.path(""), WORDS);
    }
}

#[tokio::test]
async fn a_message_that_waits_when_its_session_ends_fails_with_the_reason() {
    let (desk, host, lifeline) = Desk::with_session(&json!({}), Manner::Takes);
    let served = desk.board.serve().await;
    let mut page = desk.page(&served, "s").await;
    page.frame("holdPrompt").await;
    page.input("draft").await;
    host.until_typed(&["draft"]).await;
    let id = desk.message(WORDS).await;

    desk.end_session().await;
    drop(lifeline);

    let failed = json!([{"id": id, "state": "failed", "error": "this session has ended"}]);
    assert_eq!(desk.message_members().await, (Value::Null, failed));
    assert_eq!(
        desk.told_of_messages(),
        [accepted(&id), delivery_event("typed_failed", &id)]
    );
    let refused = desk.post_message("s", &json!({"text": "more"})).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    page.frame("releasePrompt").await;
    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed(), ["draft"]);
}

#[tokio::test]
async fn a_message_fails_as_well_when_its_session_dies_without_a_word() {
    let desk = Desk::sweeping();
    let host = desk.host("work", Manner::Takes);
    desk.board.write_board("s", &linked("work", &json!({})));
    let lifeline = desk.live("s");
    let served = desk.board.serve().await;
    let mut page = desk.page(&served, "s").await;
    page.frame("holdPrompt").await;
    page.input("draft").await;
    host.until_typed(&["draft"]).await;
    drop(desk.board.app.spawn_background());
    let id = desk.message(WORDS).await;

    drop(lifeline);

    desk.until_messages(&json!([
        {"id": id, "state": "failed", "error": "this session has ended"},
    ]))
    .await;
}

#[tokio::test]
async fn an_archived_session_is_given_its_messages_but_no_answer() {
    let (desk, host, _live) =
        Desk::with_session(&json!({"pick": answered("Which?", 40)}), Manner::Takes);
    desk.board.change_board("s", |board| {
        board.session_mut().set("archived", json!(true));
    });

    desk.message("hello").await;

    until("typed the message", || !host.typed().is_empty()).await;
    assert_eq!(without_marks(&host.typed())[0], message_text("hello"));
}

#[tokio::test]
async fn the_board_says_which_sessions_take_messages() {
    let (desk, _host, _live) = Desk::with_session(&json!({}), Manner::Takes);
    desk.board
        .write_board("ended", &linked("ended", &json!({})));
    desk.board
        .write_board("old", &linked_without_the_flag("old", &json!({})));
    let _old = desk.live("old");

    let reply = desk.board.get("/api/board").await.json();

    let mut takes: Vec<_> = reply["sessions"]
        .as_array()
        .expect("sessions")
        .iter()
        .map(|session| {
            assert_eq!(session.get("messages"), None, "{session}");
            let id = session["id"].as_str().expect("an id");
            (id, session.get("takesMessages"))
        })
        .collect();
    takes.sort_by_key(|(id, _)| *id);
    assert_eq!(
        takes,
        [
            ("ended", None),
            ("old", Some(&json!(false))),
            ("s", Some(&json!(true))),
        ]
    );
}

#[tokio::test]
async fn twenty_messages_wait_and_one_more_is_refused_until_one_is_sent() {
    let (desk, host, _live) = Desk::with_session(&json!({}), Manner::ClosesWhenTold);
    let mut ids = vec![desk.message("sent").await];
    until("typed the first", || host.typed().len() == 1).await;
    for number in 0..WAITING_MAX {
        ids.push(desk.message(&number.to_string()).await);
    }
    // Of the twenty kept, none that waits had to go for a newer one.
    let kept = |ids: &[String]| -> Value {
        ids.iter()
            .map(|id| json!({"id": id, "state": "sending"}))
            .collect()
    };
    assert_eq!(desk.messages().await, kept(&ids[1..]));

    let refused = desk.post_message("s", &json!({"text": WORDS})).await;

    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(
        refused.error(),
        "too many messages already wait to be typed into this session"
    );
    assert_eq!(desk.messages().await, kept(&ids[1..]));

    host.close_one();
    until("typed the second", || host.typed().len() == 2).await;
    ids.push(desk.message("again").await);
    assert_eq!(desk.messages().await, kept(&ids[2..]));
}

#[tokio::test]
async fn the_messages_go_with_the_board_of_their_session() {
    let (desk, host, lifeline) = Desk::with_session(&json!({}), Manner::Takes);
    let id = desk.message("hello").await;
    until("typed the message", || !host.typed().is_empty()).await;
    desk.until_told_of("typed_sent", &id).await;
    desk.end_session().await;
    drop(lifeline);
    drop(host);
    let sockets = SocketDirectory::new(desk.sockets.path().to_owned());
    let name: SessionName = "work".parse().expect("a session name");
    fs::remove_file(sockets.socket_path(&name)).expect("the socket is removed");
    assert_eq!(desk.messages().await.as_array().map(Vec::len), Some(1));
    let board = desk.board.read_board("s");
    for file in ["boards/s.json", "lifelines/s"] {
        File::open(desk.board.path(file))
            .expect(file)
            .set_modified(SystemTime::now() - Duration::from_hours(24))
            .expect("a time that can be set");
    }

    let request = json!({
        "stateDir": desk.board.path(""),
        "olderThanSeconds": 0,
        "remove": ["session/s"],
    });
    let reply = desk
        .board
        .post_over_owners_channel("/api/cleanup", &request)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert!(
        !desk.board.path("boards/s.json").exists(),
        "{}",
        reply.text()
    );

    desk.board.write_board("s", &board);
    assert_eq!(desk.messages().await, Value::Null);
}

#[tokio::test]
async fn no_message_is_known_after_a_restart_of_the_server() {
    let (desk, host, _live) = Desk::with_session(&json!({}), Manner::Takes);
    desk.message("hello").await;
    until("typed the message", || !host.typed().is_empty()).await;
    let state_dir = desk.board.dir.path().to_owned();
    let restarted = Harness::with_config(|config| config.state_dir = state_dir);

    let session = restarted.get("/api/sessions/s").await.json();

    assert_eq!(session["takesMessages"], true);
    assert_eq!(session.get("messages"), None);
}
