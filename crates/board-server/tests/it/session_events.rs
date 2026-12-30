//! Session events: what the server derives from them, shows, stores and records.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;

use crate::common::{Harness, Reply, capture_logs, logged};
use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use board_core::pause;
use board_core::paused_and_silenced::set_silenced;
use board_core::session_event::SessionEvent;
use board_core::session_tag::{self, SessionTag};
use board_core::time;
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::SocketDirectory;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

const EVENTS: &str = "/api/sessions/s/events";
const NAME: &str = "work";
const DESCRIPTION: &str = "Run the quokka tests";
const SUBJECT: &str = "Write the wombat parser";
const UPDATED_AT: &str = "2025-12-15T06:00:00Z";

/// The stamp of an event, `second` seconds into the test's minute.
fn at(second: u32) -> String {
    format!("2025-12-15T07:00:{second:02}.000Z")
}

pub(crate) fn event(name: &str, second: u32) -> Value {
    json!({"name": NAME, "event": name, "at": at(second)})
}

/// The event with the fields of `more` added.
pub(crate) fn event_with(name: &str, second: u32, more: &Value) -> Value {
    let mut event = event(name, second);
    for (key, value) in more.as_object().expect("an object") {
        event[key] = value.clone();
    }
    event
}

fn question(second: u32) -> Value {
    event_with("PreToolUse", second, &json!({"tool": "AskUserQuestion"}))
}

fn call(second: u32) -> Value {
    event_with(
        "PreToolUse",
        second,
        &json!({"tool": "Bash", "description": DESCRIPTION}),
    )
}

/// A board linked to session host `work`, whose session holds the fields of `session`.
pub(crate) fn linked(session: &Value, items: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 3,
        "session": session,
        "items": items,
        "deliveries": {},
        "link": {
            "name": NAME,
            "programPid": std::process::id(),
            "location": "cage",
            "cwd": "/work",
        },
    })
}

/// A board server with the linked board of session `s`.
struct Desk {
    board: Harness,
}

impl Desk {
    fn new() -> Self {
        Self::with_session(&json!({
            "title": "Work",
            "state": "waiting_for_you",
            "now": "Waiting",
            "goal": "Deliver",
            "archived": false,
            "updatedAt": UPDATED_AT,
        }))
    }

    fn with_session(session: &Value) -> Self {
        let board = Harness::new();
        board.write_board("s", &linked(session, &json!({})));
        Self { board }
    }

    /// A board whose stored derived state is `state`, as a server finds it after a restart.
    fn restarted(state: &str, reason: &str) -> Self {
        Self::with_session(&json!({
            "title": "Work",
            "derivedState": {
                "state": state,
                "reason": reason,
                "since": at(10),
                "turnStartedAt": at(5),
            },
        }))
    }

    async fn post(&self, event: &Value) -> Reply {
        self.board.post(EVENTS, event).await
    }

    async fn take(&self, event: &Value) {
        let reply = self.post(event).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        assert_eq!(reply.json()["result"], "taken");
    }

    /// What the event log holds besides the wishes for a registration report, which the server has
    /// with the events of this session, as it is not live.
    fn recorded(&self) -> Vec<Value> {
        let mut recorded = self.board.events();
        recorded.retain(|entry| entry["event"] != "report_wanted");
        recorded
    }

    /// The session as the board poll shows it.
    async fn shown(&self) -> Value {
        let polled = self.board.get("/api/board").await.json();
        polled["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .find(|session| session["id"] == "s")
            .expect("the session is shown")
            .clone()
    }

    async fn state(&self) -> Value {
        self.shown().await["derivedState"].clone()
    }

    async fn now(&self) -> Option<Value> {
        self.shown().await.get("derivedNow").cloned()
    }

    fn stored_state(&self) -> Value {
        self.board.read_board("s")["session"]["derivedState"].clone()
    }

    fn stored_text(&self) -> String {
        fs::read_to_string(self.board.path("boards/s.json")).expect("board file")
    }

    fn log_text(&self) -> String {
        fs::read_to_string(self.board.path("events.jsonl")).unwrap_or_default()
    }
}

fn state(state: &str, reason: &str, since: u32, turn_started_at: Option<u32>) -> Value {
    let mut derived = json!({"state": state, "reason": reason, "since": at(since)});
    if let Some(second) = turn_started_at {
        derived["turnStartedAt"] = at(second).into();
    }
    derived
}

#[tokio::test]
async fn a_session_without_a_board_or_a_link_is_answered_and_nothing_is_kept() {
    let board = Harness::new();
    let reply = board.post(EVENTS, &event("Stop", 1)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json(), json!({"result": "no_link"}));
    assert!(!board.path("boards/s.json").exists());

    let mut unlinked = linked(&json!({"title": "Work"}), &json!({}));
    unlinked.as_object_mut().expect("an object").remove("link");
    board.write_board("s", &unlinked);
    let reply = board.post(EVENTS, &call(1)).await;
    assert_eq!(reply.json(), json!({"result": "no_link"}));
    assert_eq!(board.read_board("s"), unlinked);
    assert_eq!(board.events(), Vec::<Value>::new());
    let shown = board.get("/api/sessions/s").await.json();
    assert!(shown.get("derivedNow").is_none(), "{shown}");
}

#[tokio::test]
async fn an_event_under_another_name_is_dropped_without_a_trace() {
    let desk = Desk::new();
    desk.take(&event("UserPromptSubmit", 1)).await;
    let (stored, log, shown) = (desk.stored_text(), desk.recorded(), desk.shown().await);

    let mut other = call(2);
    other["name"] = "other".into();
    let reply = desk.post(&other).await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.json(),
        json!({"result": "dropped", "reportWanted": true})
    );
    assert_eq!(desk.stored_text(), stored);
    assert_eq!(desk.recorded(), log);
    assert_eq!(desk.shown().await, shown);
}

#[tokio::test]
async fn an_unknown_event_is_taken_and_changes_nothing() {
    let desk = Desk::new();
    let (stored, shown) = (desk.stored_text(), desk.shown().await);

    desk.take(&event_with("Later", 1, &json!({"added": {"later": true}})))
        .await;

    assert_eq!(desk.stored_text(), stored);
    assert_eq!(desk.shown().await, shown);
    assert_eq!(desk.recorded().len(), 1);
}

#[tokio::test]
async fn each_turn_event_shows_in_the_payload_and_the_stored_board() {
    let desk = Desk::new();
    for (event, expected) in [
        (
            event_with("SessionStart", 1, &json!({"source": "startup"})),
            state("your_turn", "started", 1, None),
        ),
        (
            event("UserPromptSubmit", 2),
            state("working", "prompt", 2, Some(2)),
        ),
        (
            event_with("Stop", 3, &json!({"backgroundRunning": true})),
            state("working", "prompt", 2, Some(2)),
        ),
        (event("Stop", 4), state("your_turn", "finished", 4, Some(2))),
        (
            event_with("UserPromptSubmit", 5, &json!({"report": true})),
            state("working", "report", 5, Some(5)),
        ),
        (
            event("StopFailure", 6),
            state("your_turn", "error", 6, Some(5)),
        ),
        (call(7), state("working", "call", 7, Some(7))),
        (
            event_with("PermissionRequest", 8, &json!({"tool": "Bash"})),
            state("blocked", "permission", 8, Some(7)),
        ),
        (
            event("Interrupt", 9),
            state("your_turn", "interrupted", 9, Some(7)),
        ),
    ] {
        desk.take(&event).await;
        assert_eq!(desk.state().await, expected, "after {event}");
        let mut stored = expected;
        if stored["state"] == "blocked" {
            stored["openDialogs"] =
                json!([{"kind": "permission", "openedAt": at(8), "tool": "Bash"}]);
        }
        assert_eq!(desk.stored_state(), stored, "after {event}");
    }
}

#[tokio::test]
async fn the_kind_of_an_error_shows_beside_the_stop_until_the_next_turn() {
    let desk = Desk::new();
    desk.take(&event("UserPromptSubmit", 1)).await;
    let mut stopped = state("your_turn", "error", 2, Some(1));
    stopped["errorKind"] = "rate_limit".into();

    desk.take(&event_with(
        "StopFailure",
        2,
        &json!({"errorKind": "rate_limit"}),
    ))
    .await;
    assert_eq!(desk.state().await, stopped);
    assert_eq!(desk.stored_state(), stopped);

    // A server that starts on the stored board shows the same.
    let restarted = Desk::with_session(&json!({"title": "Work", "derivedState": stopped}));
    assert_eq!(restarted.state().await, stopped);
    restarted.take(&event("UserPromptSubmit", 3)).await;
    assert_eq!(
        restarted.state().await,
        state("working", "prompt", 3, Some(3))
    );
}

#[tokio::test]
async fn an_error_of_a_kind_the_server_does_not_know_is_a_stop_without_one() {
    let desk = Desk::new();
    desk.take(&event("UserPromptSubmit", 1)).await;

    desk.take(&event_with(
        "StopFailure",
        2,
        &json!({"errorKind": "later_kind"}),
    ))
    .await;

    assert_eq!(desk.state().await, state("your_turn", "error", 2, Some(1)));
    assert!(!desk.stored_text().contains("later_kind"));
}

#[tokio::test]
async fn an_answered_question_and_plan_no_longer_block() {
    let desk = Desk::new();
    desk.take(&event("UserPromptSubmit", 1)).await;
    for (tool, reason, second) in [
        ("AskUserQuestion", "question", 2),
        ("ExitPlanMode", "plan", 4),
    ] {
        desk.take(&event_with("PreToolUse", second, &json!({"tool": tool})))
            .await;
        assert_eq!(
            desk.state().await,
            state("blocked", reason, second, Some(1))
        );
        desk.take(&event_with(
            "PostToolUse",
            second + 1,
            &json!({"tool": tool}),
        ))
        .await;
        assert_eq!(desk.state().await["state"], "working");
    }
}

#[tokio::test]
async fn a_question_that_failed_blocks_until_its_own_thread_ends_its_turn() {
    let desk = Desk::new();
    desk.take(&event("UserPromptSubmit", 1)).await;
    desk.take(&question(2)).await;

    desk.take(&event_with("SubagentStop", 3, &json!({"agentId": "a1"})))
        .await;
    assert_eq!(desk.state().await, state("blocked", "question", 2, Some(1)));

    desk.take(&event("Stop", 4)).await;
    assert_eq!(
        desk.state().await,
        state("your_turn", "finished", 4, Some(1))
    );
}

#[tokio::test]
async fn now_is_shown_but_neither_stored_nor_logged() {
    let desk = Desk::new();

    desk.take(&call(1)).await;
    assert_eq!(
        desk.now().await,
        Some(json!({"text": DESCRIPTION, "at": at(1)}))
    );
    desk.take(&event_with("TaskCreated", 2, &json!({"subject": SUBJECT})))
        .await;
    assert_eq!(
        desk.now().await,
        Some(json!({"text": SUBJECT, "at": at(2)}))
    );

    for text in [desk.stored_text(), desk.log_text()] {
        assert_ne!(text, "");
        for secret in ["quokka", "wombat", "derivedNow"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}

#[tokio::test]
async fn a_stored_now_is_never_shown() {
    let desk = Desk::with_session(&json!({
        "title": "Work",
        "derivedNow": {"text": "Written by hand", "at": at(1)},
    }));
    assert_eq!(desk.now().await, None);

    desk.take(&call(2)).await;
    assert_eq!(
        desk.now().await,
        Some(json!({"text": DESCRIPTION, "at": at(2)}))
    );
}

#[tokio::test]
async fn an_old_board_shows_the_derived_state_and_now_in_place_of_its_stored_ones() {
    let desk = Desk::with_session(&json!({
        "title": "Stored title",
        "goal": "Stored goal",
        "state": "done",
        "now": "Stored now",
    }));
    desk.take(&event("UserPromptSubmit", 1)).await;
    desk.take(&call(2)).await;

    let shown = desk.shown().await;

    for unread in ["title", "goal", "state", "now", "displayedTitle"] {
        assert!(shown.get(unread).is_none(), "{unread}: {shown}");
    }
    assert_eq!(shown["derivedState"]["state"], "working");
    assert_eq!(shown["derivedNow"]["text"], DESCRIPTION);
}

#[tokio::test]
async fn events_change_nothing_but_the_derived_fields() {
    let desk = Desk::new();
    let before = desk.board.read_board("s");

    for event in [
        event("UserPromptSubmit", 1),
        call(2),
        event_with("TaskCreated", 3, &json!({"subject": SUBJECT})),
        question(4),
        event("Stop", 5),
    ] {
        desk.take(&event).await;
    }

    let mut after = desk.board.read_board("s");
    let derived = after["session"]
        .as_object_mut()
        .expect("a session")
        .remove("derivedState");
    assert!(derived.is_some());
    assert_eq!(after, before);
    assert_eq!(desk.shown().await["updatedAt"], UPDATED_AT);
}

#[tokio::test]
async fn an_event_that_changes_nothing_is_recorded_but_not_saved() {
    let desk = Desk::new();
    desk.take(&event("UserPromptSubmit", 1)).await;
    // Written by hand in another layout, which any save would undo.
    let mut stored = desk.board.read_board("s").to_string();
    stored.push_str("\n\n");
    desk.board.write_board_text("s", &stored);

    for event in [call(2), event("Notification", 3), event("Later", 4)] {
        desk.take(&event).await;
    }
    assert_eq!(desk.stored_text(), stored);
    assert_eq!(desk.recorded().len(), 4);

    desk.take(&event("Stop", 5)).await;
    assert_ne!(desk.stored_text(), stored);
}

#[tokio::test]
async fn a_change_of_the_turn_start_alone_is_saved() {
    let desk = Desk::with_session(&json!({"title": "Work"}));
    // The dialog is seen first, as events may arrive out of order.
    desk.take(&event_with(
        "PermissionRequest",
        2,
        &json!({"tool": "Bash"}),
    ))
    .await;
    assert_eq!(desk.state().await, state("blocked", "permission", 2, None));

    desk.take(&event("UserPromptSubmit", 1)).await;

    let mut expected = state("blocked", "permission", 2, Some(1));
    assert_eq!(desk.state().await, expected);
    expected["openDialogs"] = json!([{"kind": "permission", "openedAt": at(2), "tool": "Bash"}]);
    assert_eq!(desk.stored_state(), expected);
}

#[tokio::test]
async fn a_dialog_that_opens_behind_another_is_stored_but_in_no_answer() {
    let desk = Desk::new();
    desk.take(&event("UserPromptSubmit", 1)).await;
    desk.take(&event_with(
        "PermissionRequest",
        2,
        &json!({"tool": "Bash", "agentId": "a1", "description": DESCRIPTION}),
    ))
    .await;
    let blocked = state("blocked", "permission", 2, Some(1));
    assert_eq!(desk.state().await, blocked);

    let ask = json!({
        "tool": "AskUserQuestion",
        "callId": "c1",
        "questions": [{"question": SUBJECT,"options": [{"label": "Red"}]}],
    });
    desk.take(&event_with("PreToolUse", 3, &ask)).await;

    let mut stored = blocked.clone();
    stored["openDialogs"] = json!([
        {"kind": "permission", "openedAt": at(2), "agentId": "a1", "tool": "Bash"},
        {"kind": "question", "openedAt": at(3), "callId": "c1"},
    ]);
    assert_eq!(desk.stored_state(), stored);
    assert_eq!(desk.state().await, blocked);
    let one = desk.board.get("/api/sessions/s").await.json();
    assert_eq!(one["derivedState"], blocked);
}

#[tokio::test]
async fn an_entry_holds_the_session_the_hook_event_and_the_tool() {
    let desk = Desk::new();
    desk.take(&call(1)).await;
    desk.take(&event_with(
        "Stop",
        2,
        &json!({"agentId": "a1", "backgroundRunning": true}),
    ))
    .await;

    let entries: Vec<Value> = desk
        .recorded()
        .into_iter()
        .map(|mut entry| {
            let logged = entry.as_object_mut().expect("an entry").remove("at");
            assert!(
                logged.is_some_and(|logged| logged != at(1).as_str() && logged != at(2).as_str())
            );
            entry
        })
        .collect();
    assert_eq!(
        entries,
        [
            json!({"event": "session_event", "session": "s", "hook_event": "PreToolUse", "tool": "Bash"}),
            json!({"event": "session_event", "session": "s", "hook_event": "Stop"}),
        ]
    );
}

#[tokio::test]
async fn a_restarted_server_continues_from_the_stored_state() {
    let working = Desk::restarted("working", "prompt");
    working.take(&event("Notification", 11)).await;
    assert_eq!(
        working.state().await,
        state("working", "prompt", 10, Some(5))
    );
    working.take(&event("Stop", 12)).await;
    assert_eq!(
        working.state().await,
        state("your_turn", "finished", 12, Some(5))
    );

    let your_turn = Desk::restarted("your_turn", "finished");
    your_turn.take(&event("UserPromptSubmit", 9)).await;
    assert_eq!(
        your_turn.state().await,
        state("your_turn", "finished", 10, Some(5)),
        "an event older than the stored state"
    );
    your_turn.take(&event("UserPromptSubmit", 11)).await;
    assert_eq!(
        your_turn.state().await,
        state("working", "prompt", 11, Some(11))
    );

    let blocked = Desk::restarted("blocked", "question");
    for unmoving in ["Notification", "UserPromptSubmit"] {
        blocked.take(&event(unmoving, 11)).await;
        assert_eq!(blocked.state().await["state"], "blocked", "{unmoving}");
    }
    blocked
        .take(&event_with(
            "PreToolUse",
            12,
            &json!({"tool": "Bash", "agentId": "a1"}),
        ))
        .await;
    assert_eq!(
        blocked.state().await["state"],
        "blocked",
        "a subagent's call"
    );
    blocked.take(&call(13)).await;
    assert_eq!(blocked.state().await["state"], "working");
}

#[tokio::test]
async fn a_second_server_over_the_same_boards_knows_the_state_but_not_now() {
    let desk = Desk::new();
    desk.take(&call(1)).await;
    let state_dir = desk.board.dir.path().to_owned();

    let restarted = Harness::with_config(|config| config.state_dir = state_dir);

    let shown = restarted.get("/api/sessions/s").await.json();
    assert_eq!(shown["derivedState"], state("working", "call", 1, Some(1)));
    assert!(shown.get("derivedNow").is_none(), "{shown}");
}

#[tokio::test]
async fn the_end_of_the_session_removes_what_was_derived() {
    let desk = Desk::new();
    let before = desk.board.read_board("s");
    desk.take(&event("UserPromptSubmit", 1)).await;
    desk.take(&call(2)).await;

    desk.take(&event("SessionEnd", 4)).await;

    let shown = desk.shown().await;
    assert!(shown.get("derivedState").is_none(), "{shown}");
    assert!(shown.get("derivedNow").is_none(), "{shown}");
    assert_eq!(desk.board.read_board("s"), before);

    // An event of the ended turn that arrives late.
    desk.take(&event("Stop", 3)).await;
    assert_eq!(desk.board.read_board("s"), before);

    desk.take(&event_with("SessionStart", 5, &json!({"source": "resume"})))
        .await;
    assert_eq!(desk.state().await, state("your_turn", "started", 5, None));
}

#[tokio::test]
async fn events_posted_at_once_are_both_taken_in() {
    for _ in 0..20 {
        let desk = Desk::new();
        let (prompt, permission) = (
            event("UserPromptSubmit", 1),
            event_with(
                "PermissionRequest",
                2,
                &json!({"tool": "Bash", "agentId": "a1"}),
            ),
        );

        tokio::join!(desk.take(&prompt), desk.take(&permission));

        let mut expected = state("blocked", "permission", 2, Some(1));
        assert_eq!(desk.state().await, expected);
        expected["openDialogs"] = json!([
            {"kind": "permission", "openedAt": at(2), "agentId": "a1", "tool": "Bash"},
        ]);
        assert_eq!(desk.stored_state(), expected);
        assert_eq!(desk.recorded().len(), 2);
    }
}

#[tokio::test]
async fn a_malformed_body_is_a_400_and_leaves_no_trace() {
    let desk = Desk::new();
    let stored = desk.stored_text();
    for body in [
        json!({}),
        json!({"event": "Stop", "at": at(1)}),
        json!({"name": NAME, "at": at(1)}),
        json!({"name": NAME, "event": "Stop"}),
        json!({"name": NAME, "event": "Stop", "at": "yesterday"}),
        json!({"name": 7, "event": "Stop", "at": at(1)}),
        event_with("Stop", 1, &json!({"backgroundRunning": "yes"})),
    ] {
        let reply = desk.post(&body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
        assert!(
            reply.error().starts_with("not a session event: "),
            "{}",
            reply.error()
        );
    }
    let not_json = desk
        .board
        .request(Method::POST, EVENTS)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{"))
        .expect("request");
    assert_eq!(
        desk.board.send(not_json).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(desk.stored_text(), stored);
    assert_eq!(desk.log_text(), "");
}

#[tokio::test]
async fn the_header_checks_of_the_other_routes_apply() {
    let desk = Desk::new();
    let body = || Body::from(event("Stop", 1).to_string());

    let without_type = desk
        .board
        .request(Method::POST, EVENTS)
        .body(body())
        .expect("request");
    assert_eq!(
        desk.board.send(without_type).await.status,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    let foreign = Harness::request_to("evil.example", Method::POST, EVENTS)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body())
        .expect("request");
    assert_eq!(desk.board.send(foreign).await.status, StatusCode::FORBIDDEN);
    assert_eq!(desk.log_text(), "");
}

/// A board server that finds a stand-in session host `work`, whose program is this test.
pub(crate) struct Hosted {
    pub(crate) board: Harness,
    host: JoinHandle<()>,
    _sockets: TempDir,
}

impl Hosted {
    pub(crate) fn new() -> Self {
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let path = sockets.path().to_owned();
        let name = NAME.parse().expect("a session name");
        let socket = SocketDirectory::new(path.clone()).socket_path(&name);
        let listener = UnixListener::bind(socket).expect("a socket");
        let host = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                protocol::accept(&mut stream, &Hello::new(Role::SessionHost))
                    .await
                    .expect("a handshake");
                protocol::write_message(&mut stream, &Message::SessionInfo(session_info()))
                    .await
                    .expect("the session information is sent");
            }
        });
        Self {
            board: Harness::with_config(|config| config.control_sockets = Some(path)),
            host,
            _sockets: sockets,
        }
    }

    /// Reports session `sid` as the one running under the session host.
    async fn report(&self, sid: &str) -> Reply {
        self.report_with(sid, &json!({})).await
    }

    /// Repeats the report of session `sid`, as the server asked for it.
    pub(crate) async fn report_again(&self, sid: &str) -> Reply {
        self.report_with(sid, &json!({"again": true})).await
    }

    async fn report_with(&self, sid: &str, more: &Value) -> Reply {
        let mut body = json!({"hostPid": std::process::id(), "cwd": "/work"});
        for (key, value) in more.as_object().expect("an object") {
            body[key] = value.clone();
        }
        self.board
            .post(&format!("/api/sessions/{sid}/registration"), &body)
            .await
    }

    /// Reports session `sid`, and expects it to be taken.
    pub(crate) async fn register(&self, sid: &str) {
        let reply = self.report(sid).await;
        assert_eq!(reply.json(), json!({"controllable": true}));
    }

    async fn result(&self, sid: &str, event: &Value) -> Value {
        let reply = self
            .board
            .post(&format!("/api/sessions/{sid}/events"), event)
            .await;
        reply.json()["result"].clone()
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        self.host.abort();
    }
}

fn session_info() -> SessionInfo {
    SessionInfo {
        name: NAME.to_owned(),
        kind: SessionKind::Claude,
        location: SessionLocation::Cage,
        directory: "/work".to_owned(),
        program_pid: std::process::id(),
        session_host_pids: vec![1],
        size: Size { cols: 80, rows: 24 },
        viewers: Vec::new(),
        size_owner: None,
        takes_deliveries: false,
        resumed_start: None,
    }
}

#[tokio::test]
async fn a_board_with_only_a_derived_state_is_deleted_when_its_link_moves() {
    let hosted = Hosted::new();
    hosted.register("old").await;
    assert_eq!(hosted.result("old", &call(1)).await, "taken");
    assert_eq!(
        hosted.board.read_board("old")["session"]["derivedState"]["state"],
        "working"
    );

    hosted.register("new").await;

    assert!(!hosted.board.path("boards/old.json").exists());
    let log = hosted.board.events();
    assert_eq!(
        hosted.result("old", &event("SessionEnd", 2)).await,
        "dropped"
    );
    assert!(!hosted.board.path("boards/old.json").exists());
    assert_eq!(hosted.board.events(), log);

    // Back under its first id, the session starts with nothing of what was known of it.
    hosted.register("old").await;
    let shown = hosted.board.get("/api/sessions/old").await.json();
    assert!(shown.get("derivedState").is_none(), "{shown}");
    assert!(shown.get("derivedNow").is_none(), "{shown}");
    assert_eq!(hosted.result("old", &event("Stop", 3)).await, "taken");
}

#[tokio::test]
async fn a_board_with_an_item_or_a_title_is_kept_when_its_link_moves_and_takes_no_event() {
    let item = json!({"todo": {"kind": "action", "status": "open", "title": "T", "seq": 2}});
    for (session, items) in [
        (json!({"archived": false, "title": "Work"}), json!({})),
        (json!({"archived": false}), item),
    ] {
        let hosted = Hosted::new();
        hosted.board.write_board("old", &linked(&session, &items));
        assert_eq!(hosted.result("old", &call(1)).await, "taken");

        hosted.register("new").await;

        let kept = hosted.board.read_board("old");
        assert!(kept.get("link").is_none(), "{kept}");
        assert_eq!(kept["session"]["derivedState"]["state"], "working");
        let log = hosted.board.events();
        let shown = hosted.board.get("/api/sessions/old").await.json();
        assert_eq!(hosted.result("old", &event("Stop", 2)).await, "dropped");
        assert_eq!(hosted.board.read_board("old"), kept);
        assert_eq!(hosted.board.events(), log);
        assert_eq!(hosted.board.get("/api/sessions/old").await.json(), shown);
    }
}

#[tokio::test]
async fn a_session_whose_link_moved_leaves_no_dialog_behind() {
    let kept = json!({"todo": {"kind": "action", "status": "open", "title": "T", "seq": 2}});
    for items in [json!({}), kept] {
        let hosted = Hosted::new();
        hosted
            .board
            .write_board("old", &linked(&json!({"archived": false}), &items));
        assert_eq!(hosted.result("old", &question(1)).await, "taken");
        let shown = hosted.board.get("/api/board").await.json();
        assert!(shown["sessions"][0]["mirroredItems"].is_array(), "{shown}");

        hosted.register("new").await;
        hosted.register("old").await;

        let shown = hosted.board.get("/api/board").await.json();
        for session in shown["sessions"].as_array().expect("sessions") {
            assert!(session.get("mirroredItems").is_none(), "{session}");
        }
    }
}

#[tokio::test]
async fn a_session_whose_link_moved_takes_its_initiative_along_and_no_dialog_or_excerpt() {
    let initiatives = tempfile::tempdir().expect("a directory for initiatives");
    fs::write(
        initiatives.path().join("PHASES.json"),
        json!({"initiative": "walk", "phases": []}).to_string(),
    )
    .expect("the phases");
    let asked = json!({
        "tool": "AskUserQuestion",
        "questions": [{"question": "Which numbat?", "options": []}],
    });
    for (told, field) in [
        (event_with("PreToolUse", 1, &asked), "mirroredItems"),
        (
            event_with("Stop", 1, &json!({"excerpt": "All wombats are parsed."})),
            "excerpt",
        ),
    ] {
        let hosted = Hosted::new();
        hosted
            .board
            .write_board("old", &linked(&json!({"title": "Work"}), &json!({})));
        let named = hosted
            .board
            .post(
                "/api/sessions/old/initiative",
                &json!({"directory": initiatives.path()}),
            )
            .await;
        assert_eq!(named.status, StatusCode::OK);
        assert_eq!(hosted.result("old", &told).await, "taken");
        let shown = hosted.board.get("/api/board").await.json();
        assert!(shown["sessions"][0].get(field).is_some(), "{shown}");

        hosted.register("new").await;

        let shown = hosted.board.get("/api/board").await.json();
        let sessions = shown["sessions"].as_array().expect("sessions");
        assert_eq!(sessions.len(), 2, "{shown}");
        for session in sessions {
            assert_eq!(session["initiative"]["slug"], "walk", "{session}");
            assert!(session.get(field).is_none(), "{session}");
        }
        for sid in ["old", "new"] {
            let stored = hosted.board.read_board(sid)["session"].clone();
            assert!(stored["initiativeDir"].is_string(), "{stored}");
            assert!(stored.get(field).is_none(), "{stored}");
        }

        assert_eq!(hosted.result("new", &told).await, "taken");
        let shown = hosted.board.get("/api/board").await.json();
        for session in shown["sessions"].as_array().expect("sessions") {
            assert_eq!(
                session.get(field).is_some(),
                session["id"] == "new",
                "{session}"
            );
        }
    }
}

/// Pauses and silences the session at `second`, and answers both as they are stored.
fn pause_and_silence(board: &Harness, sid: &str, second: u32) -> [Value; 2] {
    let moment = time::parse(&at(second)).expect("a time");
    board.change_board(sid, |board| {
        assert!(pause::press(board, sid, false, moment).changed);
        assert!(set_silenced(board, sid, true, moment).changed);
    });
    stored_pause_and_silence(board, sid)
}

/// The stored pause and silence, each null without one.
fn stored_pause_and_silence(board: &Harness, sid: &str) -> [Value; 2] {
    let session = &board.read_board(sid)["session"];
    ["pause", "silenced"].map(|member| session[member].clone())
}

#[tokio::test]
async fn a_session_whose_link_moved_takes_its_pause_and_its_silence_along() {
    let hosted = Hosted::new();
    hosted.register("old").await;
    pause_and_silence(&hosted.board, "old", 1);
    let mark = "[[board:old-1]]";
    let typed = hosted.board.change_board("old", |board| {
        let moment = time::parse(&at(2)).expect("a time");
        pause::take_message(board, "old", mark, false, moment)
    });
    assert!(typed.value.is_some());
    let stored = stored_pause_and_silence(&hosted.board, "old");

    hosted.register("new").await;

    assert_eq!(stored_pause_and_silence(&hosted.board, "new"), stored);
    assert!(!hosted.board.path("boards/old.json").exists());

    let receipt = event_with("UserPromptSubmit", 3, &json!({"marks": [mark]}));
    assert_eq!(hosted.result("new", &receipt).await, "taken");
    assert_eq!(hosted.result("new", &event("Stop", 4)).await, "taken");
    let shown = hosted.board.get("/api/sessions/new").await.json();
    assert_eq!(shown["pause"]["state"], "paused", "{shown}");
    assert_eq!(shown["silenced"], json!({"since": at(1)}));
}

#[tokio::test]
async fn a_link_that_cannot_be_saved_to_the_new_board_leaves_the_old_one_as_it_was() {
    let hosted = Hosted::new();
    hosted.register("old").await;
    let stored = pause_and_silence(&hosted.board, "old", 1);
    let old = hosted.board.read_board("old");
    // A board is written to this file first, so a directory in its place fails that save alone.
    let in_the_way = hosted.board.path("boards/new.tmp");
    fs::create_dir(&in_the_way).expect("a directory");

    let reply = hosted.report("new").await;

    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.text()
    );
    assert!(hosted.board.path("boards/old.json").exists());
    assert_eq!(hosted.board.read_board("old"), old);

    fs::remove_dir(&in_the_way).expect("the directory is removed");
    hosted.register("new").await;

    assert_eq!(stored_pause_and_silence(&hosted.board, "new"), stored);
    assert!(!hosted.board.path("boards/old.json").exists());
}

#[tokio::test]
async fn a_pause_and_a_silence_of_the_new_session_itself_stay_when_a_link_moves_to_it() {
    let hosted = Hosted::new();
    for sid in ["old", "new"] {
        let mut board = linked(&json!({"title": "Work"}), &json!({}));
        if sid == "new" {
            board.as_object_mut().expect("an object").remove("link");
        }
        hosted.board.write_board(sid, &board);
    }
    pause_and_silence(&hosted.board, "old", 1);
    let own = pause_and_silence(&hosted.board, "new", 2);

    hosted.register("new").await;

    assert_eq!(stored_pause_and_silence(&hosted.board, "new"), own);
    assert_eq!(
        stored_pause_and_silence(&hosted.board, "old"),
        [json!(null), json!(null)]
    );
}

fn stored_tag(board: &Harness, sid: &str) -> Value {
    board.read_board(sid)["session"]["tag"].clone()
}

#[tokio::test]
async fn a_session_whose_link_moved_takes_its_tag_along() {
    let hosted = Hosted::new();
    hosted.register("old").await;
    // The tag is all the old board holds, so nothing of that board is left.
    hosted.board.change_board("old", |board| {
        assert!(session_tag::set(board, Some(SessionTag::Teal)));
    });

    hosted.register("new").await;

    assert_eq!(
        stored_tag(&hosted.board, "new"),
        SessionTag::Teal.word(),
        "the new board"
    );
    assert!(!hosted.board.path("boards/old.json").exists());
}

#[tokio::test]
async fn the_new_sessions_own_tag_stays_when_a_link_moves_to_it() {
    let hosted = Hosted::new();
    let tagged = |tag: SessionTag| json!({"title": "Work", "tag": tag.word()});
    hosted
        .board
        .write_board("old", &linked(&tagged(SessionTag::Sky), &json!({})));
    let mut new = linked(&tagged(SessionTag::Pink), &json!({}));
    new.as_object_mut().expect("an object").remove("link");
    hosted.board.write_board("new", &new);

    hosted.register("new").await;

    assert_eq!(stored_tag(&hosted.board, "new"), SessionTag::Pink.word());
    assert_eq!(stored_tag(&hosted.board, "old"), json!(null));
}

#[tokio::test]
async fn the_calls_told_of_before_a_link_moved_stay_with_the_old_session() {
    let hosted = Hosted::new();
    let session = json!({"title": "Work", "initiativeDir": "/work/plan"});
    hosted
        .board
        .write_board("old", &linked(&session, &json!({})));
    let started =
        |agent: &str, second| event_with("SubagentStart", second, &json!({"agentId": agent}));
    let timeline = |sid: &str| {
        let file = hosted.board.path(&format!("private/timelines/{sid}.jsonl"));
        fs::read_to_string(file).expect("a timeline file")
    };
    assert_eq!(hosted.result("old", &started("early", 1)).await, "taken");
    let kept = timeline("old");
    assert!(kept.contains("early"), "{kept}");

    hosted.register("new").await;

    assert_eq!(hosted.result("old", &started("late", 2)).await, "dropped");
    assert_eq!(hosted.result("new", &started("second", 3)).await, "taken");
    assert_eq!(timeline("old"), kept);
    let of_new = timeline("new");
    assert!(of_new.contains("second"), "{of_new}");
    assert!(!of_new.contains("early"), "{of_new}");
}

const PULL_URL: &str = "https://github.com/example-owner/example-repo/pull/42";
const PULL_ITEM: &str = "pr-example-owner-example-repo-42";

/// An event of a call that told of the pull request of [`PULL_URL`].
fn opened(second: u32) -> Value {
    event_with(
        "PostToolUse",
        second,
        &json!({
            "tool": "Bash",
            "pullRequest": {"url": PULL_URL, "repo": "example-owner/example-repo", "number": 42},
        }),
    )
}

impl Desk {
    async fn write_item(&self, item_id: &str, fields: &Value) {
        let path = format!("/api/sessions/s/items/{item_id}");
        let reply = self.board.patch(&path, fields).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    }

    async fn items(&self) -> Vec<Value> {
        self.shown().await["items"]
            .as_array()
            .expect("items")
            .clone()
    }

    async fn item_ids(&self) -> Vec<String> {
        self.items()
            .await
            .iter()
            .map(|item| item["id"].as_str().expect("an id").to_owned())
            .collect()
    }
}

#[tokio::test]
async fn an_event_with_an_address_lists_the_pull_request() {
    let desk = Desk::new();
    desk.write_item("todo", &json!({"kind": "action", "title": "T"}))
        .await;
    let before = desk.board.read_board("s");
    assert_eq!(desk.shown().await["needsYou"], 1);

    // An event that moves no state, so the item alone is what has to be saved.
    let mut later = opened(1);
    later["event"] = "Later".into();
    desk.take(&later).await;

    let shown = desk.shown().await;
    assert_eq!(shown["needsYou"], 1);
    assert_eq!(shown["updatedAt"], before["session"]["updatedAt"]);
    assert_eq!(desk.item_ids().await, ["todo", PULL_ITEM]);
    let item = &desk.items().await[1];
    assert_eq!(item["kind"], "pr");
    assert_eq!(item["status"], "open");
    assert_eq!(item["url"], PULL_URL);
    assert_eq!(item["repo"], "example-owner/example-repo");
    assert_eq!(item["number"], 42);
    assert_eq!(item["automatic"], true);
    assert!(item.get("prState").is_none(), "{item}");
    assert!(item["updatedAt"].is_string(), "{item}");
    let stored = desk.board.read_board("s");
    assert_eq!(stored["seq"], before["seq"].as_i64().expect("a number") + 1);
    assert_eq!(item["seq"], stored["seq"]);
    let log = desk.log_text();
    assert!(log.contains("session_event"), "{log}");
    assert!(!log.contains("example-repo"), "{log}");
}

#[tokio::test]
async fn a_call_that_opened_a_pull_request_reaches_the_state_and_the_log() {
    let desk = Desk::restarted("blocked", "permission");
    let mut opened = opened(12);
    opened["callId"] = "toolu_1".into();
    opened["durationMs"] = 40.into();

    desk.take(&opened).await;

    assert_eq!(desk.state().await["state"], "working");
    assert_eq!(desk.item_ids().await, [PULL_ITEM]);
    let logged = desk.recorded();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert_eq!(logged[0]["hook_event"], "PostToolUse");
    assert_eq!(logged[0]["tool"], "Bash");
}

#[tokio::test]
async fn the_command_and_the_paths_of_a_call_are_in_no_log() {
    capture_logs();
    let desk = Desk::new();
    let command = json!({"text": "quokka --fast"});
    let workspaces = json!([{"directory": "/work/wombat", "how": "named"}]);
    let file = json!({"inWorkspace": {"directory": "/work/wombat", "path": "src/numbat.rs"}});
    let mut opened = opened(5);
    opened["command"] = command.clone();
    opened["workspaces"] = workspaces.clone();
    let of_a_command = json!({"tool": "Bash", "command": command, "workspaces": workspaces});
    let of_an_edit = json!({"tool": "Edit", "file": file, "workspaces": workspaces});

    for (event, private) in [
        (event_with("PreToolUse", 1, &of_a_command), "quokka"),
        (event_with("PermissionRequest", 2, &of_a_command), "quokka"),
        (event_with("PreToolUse", 3, &of_an_edit), "numbat"),
        (event_with("PostToolUse", 4, &of_an_edit), "numbat"),
        (opened, "quokka"),
    ] {
        let read: SessionEvent = serde_json::from_value(event.clone()).expect("an event");
        let read = serde_json::to_string(&read).expect("JSON");
        assert!(read.contains(private) && read.contains("wombat"), "{read}");
        desk.take(&event).await;
    }

    assert_eq!(desk.recorded().len(), 3);
    for text in [desk.log_text(), logged(), desk.stored_text()] {
        for private in ["quokka", "wombat", "numbat"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
    }
}

#[tokio::test]
async fn a_pull_request_is_listed_once_however_often_it_is_told_of() {
    let desk = Desk::new();
    desk.take(&opened(1)).await;
    let listed = desk.board.read_board("s")["items"].clone();

    let mut of_a_subagent = opened(3);
    of_a_subagent["agentId"] = "a1".into();
    for event in [opened(1), opened(2), of_a_subagent] {
        desk.take(&event).await;
    }

    assert_eq!(desk.board.read_board("s")["items"], listed);
}

#[tokio::test]
async fn an_event_that_is_not_taken_lists_nothing() {
    let desk = Desk::new();
    let stored = desk.stored_text();
    let mut other = opened(1);
    other["name"] = "other".into();
    assert_eq!(
        desk.post(&other).await.json(),
        json!({"result": "dropped", "reportWanted": true})
    );
    assert_eq!(desk.stored_text(), stored);

    let board = Harness::new();
    let reply = board.post(EVENTS, &opened(1)).await;
    assert_eq!(reply.json(), json!({"result": "no_link"}));
    assert!(!board.path("boards/s.json").exists());
}

#[tokio::test]
async fn an_item_the_session_wrote_before_stands_for_the_pull_request() {
    for fields in [
        json!({"kind": "pr", "url": PULL_URL}),
        json!({"kind": "pr", "status": "done",
            "repo": "Example-Owner/Example-Repo", "number": 42}),
    ] {
        let desk = Desk::new();
        desk.write_item("own", &fields).await;

        desk.take(&opened(1)).await;

        assert_eq!(desk.item_ids().await, ["own"], "{fields}");
    }
}

#[tokio::test]
async fn an_automatic_item_gives_way_to_the_one_the_session_writes() {
    let desk = Desk::new();
    desk.take(&opened(1)).await;
    desk.write_item("note", &json!({"kind": "note"})).await;

    desk.write_item("own", &json!({"kind": "pr", "url": PULL_URL}))
        .await;

    assert_eq!(desk.item_ids().await, ["note", "own"]);
    desk.take(&opened(2)).await;
    assert_eq!(desk.item_ids().await, ["note", "own"]);
}

#[tokio::test]
async fn an_automatic_item_the_session_writes_to_stays() {
    let desk = Desk::new();
    desk.take(&opened(1)).await;

    for fields in [
        json!({"note": "Waits for review"}),
        json!({"order": 1}),
        json!({"title": "The parser"}),
    ] {
        desk.write_item(PULL_ITEM, &fields).await;
    }

    assert_eq!(desk.item_ids().await, [PULL_ITEM]);
    let item = &desk.items().await[0];
    assert_eq!(item["automatic"], true);
    assert_eq!(item["note"], "Waits for review");
    assert_eq!(item["order"], 1);
    assert_eq!(item["title"], "The parser");
}
