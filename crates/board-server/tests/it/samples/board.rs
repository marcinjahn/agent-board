//! The answer that tells the whole board.
//!
//! What a session sends as events is kept in memory, beside its board file. So the events and
//! the title come first, and the board files get their fixed content after them.

use std::fs;
use std::path::Path;
use std::process;

use super::initiative::{write, write_plan};
use super::start::StartDesk;
use super::{answered, bind, check, live, relocate, replace, serve_session_host};
use super::{session_info, session_name, until};
use crate::common::Harness;
use crate::common::deploy_hub::write_board_into;
use board_core::session_tag::SessionTag;
use board_core::time::format_millis;
use board_session_host::protocol::{SessionInfo, SessionLocation};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

const BOARD: &str = "/api/board";
/// The time that stands for every one the test takes from the clock.
const NOW: &str = "2026-03-02T10:00:00.000Z";
/// A typed text is on its way for some seconds after this many since the epoch: for good here.
const NEVER_LONG_AGO: f64 = 4e9;
/// A pull request that is being deployed.
const BASKET: &str = "https://github.com/example-org/shop/pull/41";

/// What a board file holds of a session that runs in the session host `name`.
fn linked(name: &str, location: &str, program_pid: u32, session: &Value, items: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 9,
        "session": session,
        "items": items,
        "deliveries": {},
        "link": {
            "name": name,
            "programPid": program_pid,
            "location": location,
            "cwd": format!("/work/{name}"),
        },
    })
}

/// The events of one session, each a second after the one before, all in the last minute so that
/// a dialog that ended is still shown.
struct Events<'a> {
    board: &'a Harness,
    sid: &'a str,
    name: &'a str,
    at: Timestamp,
}

impl<'a> Events<'a> {
    fn new(board: &'a Harness, sid: &'a str, name: &'a str) -> Self {
        let at = Timestamp::now() - SignedDuration::from_secs(20);
        Self {
            board,
            sid,
            name,
            at,
        }
    }

    async fn send(&mut self, kind: &str, more: Value) {
        self.at += SignedDuration::from_secs(1);
        let mut event = json!({"name": self.name, "event": kind, "at": format_millis(self.at)});
        for (field, value) in more.as_object().expect("an object") {
            event[field] = value.clone();
        }
        let path = format!("/api/sessions/{}/events", self.sid);
        let reply = answered(&self.board.post(&path, &event).await);
        assert_eq!(reply, json!({"result": "taken"}), "{event}");
    }

    async fn ask(&mut self, call: &str) {
        let questions = json!([{
            "question": "Which colour?",
            "options": [{"label": "Blue", "description": "As the logo"}, {"label": "Green"}],
        }]);
        let more = json!({"tool": "AskUserQuestion", "callId": call, "questions": questions});
        self.send("PreToolUse", more).await;
    }

    async fn propose_plan(&mut self, call: &str) {
        let more = json!({"tool": "ExitPlanMode", "callId": call});
        self.send("PreToolUse", more).await;
    }

    async fn ask_permission(&mut self, more: Value) {
        self.send("PermissionRequest", more).await;
    }

    async fn deny(&mut self) {
        let more = json!({"reason": "permission_denied"});
        self.send("Interrupt", more).await;
    }
}

/// A session at work with open dialogs: a question, and the permission a subagent asks for.
async fn open_dialogs(events: &mut Events<'_>) {
    let running = json!({"tool": "Bash", "callId": "call-1", "description": "Runs the tests"});
    events.send("PreToolUse", running).await;
    events.ask("call-2").await;
    let asked = json!({"tool": "Bash", "description": "Lists the files", "agentId": "agent-1"});
    events.ask_permission(asked).await;
}

/// A session whose five dialogs ended in five ways, and what it said last.
async fn ended_dialogs(events: &mut Events<'_>) {
    events.ask("call-1").await;
    let answers = json!([{"question": "Which colour?", "answer": "Blue"}]);
    let answered = json!({"tool": "AskUserQuestion", "callId": "call-1", "answers": answers});
    events.send("PostToolUse", answered).await;
    events.propose_plan("call-2").await;
    let approved = json!({"tool": "ExitPlanMode", "callId": "call-2"});
    events.send("PostToolUse", approved).await;
    events.ask("call-3").await;
    events.deny().await;
    events.propose_plan("call-4").await;
    events.deny().await;
    events
        .ask_permission(json!({"tool": "Bash", "description": "Removes the build"}))
        .await;
    events.deny().await;
    let said = json!({"excerpt": "The login page is ready."});
    events.send("Stop", said).await;
}

/// A session whose dialog closed without telling how.
async fn closed_dialog(events: &mut Events<'_>) {
    events.ask_permission(json!({"tool": "WebFetch"})).await;
    events.send("Stop", json!({})).await;
}

fn checkout_items() -> Value {
    json!({
        "colour": {
            "kind": "decision", "status": "open", "title": "Which colour has the button?",
            "why": "The design has two.", "unblocks": "The checkout page", "recommended": "Blue",
            "options": [{"label": "Blue", "detail": "As the logo"}, {"label": "Green"}],
            "order": 1, "seq": 2, "createdAt": NOW, "updatedAt": NOW,
        },
        "restart": {
            "kind": "action", "status": "open", "title": "Restart the service",
            "commands": [{"label": "Restart", "text": "systemctl restart shop"}],
            "url": "https://docs.example/restart", "linkLabel": "How to", "note": "Takes a minute.",
            "user": {"done": true, "note": "It took two.", "seq": 4}, "seq": 3, "updatedAt": NOW,
        },
        "size": {
            "kind": "decision", "status": "open", "title": "Which size?",
            "user": {"answer": "Large", "by": "agent", "seq": 5}, "seq": 3,
        },
        "font": {
            "kind": "decision", "status": "open", "title": "Which font?",
            "user": {"answer": "Serif", "seq": 6}, "seq": 3,
        },
        "logo": {
            "kind": "decision", "status": "open", "title": "Which logo?",
            "user": {"answer": "The new one", "seq": 7}, "seq": 3,
        },
        "pull-request": {
            "kind": "pr", "status": "open", "title": "Checkout page", "automatic": true,
            "url": "https://github.com/example-org/shop/pull/42", "prState": "open",
            "checks": "passing", "prStateRead": NOW, "deployReady": true, "seq": 8,
            "updatedAt": NOW,
        },
        "basket": {
            "kind": "pr", "status": "open", "title": "Basket", "url": BASKET, "seq": 1,
            "updatedAt": NOW,
        },
        "review": {
            "kind": "waiting", "status": "done", "title": "Review of the texts",
            "resolvedAt": NOW, "seq": 1, "updatedAt": NOW,
        },
        "slow-tests": {
            "kind": "report", "status": "open", "title": "The tests take twice as long",
            "body": "The new page adds **40** tests.\n\n- 4 minutes before\n- 8 minutes now\n",
            "tone": "warning", "seq": 9, "createdAt": NOW, "updatedAt": NOW,
        },
        "browsers": {
            "kind": "report", "status": "open", "title": "The page works in every browser",
            "body": "Tried in `Firefox`, `Chrome` and `Safari`.",
            "user": {"answer": "Try it on a phone too", "seq": 9}, "seq": 8,
            "createdAt": NOW, "updatedAt": NOW,
        },
        "prices": {
            "kind": "report", "status": "done", "title": "Prices are shown with tax",
            "body": "The old page did so as well.", "resolvedAt": NOW, "seq": 1,
            "createdAt": NOW, "updatedAt": NOW,
        },
    })
}

fn deliveries() -> Value {
    json!({
        "restart": {"ref": 4, "confirmed": false, "typed": "sent", "typedAt": NEVER_LONG_AGO},
        "size": {"ref": 5, "confirmed": false, "typed": "sent", "typedAt": 1.0},
        "font": {"ref": 6, "confirmed": false, "typed": "failed", "typedAt": 1.0},
        "logo": {"ref": 7, "confirmed": true, "typed": "sent", "typedAt": 1.0},
    })
}

/// The board of a hub that ended before the board had a deploy queue. The queue of the server that
/// starts on it takes over its row.
fn deployments_board() -> Value {
    json!({
        "version": 1,
        "seq": 5,
        "session": {
            "archived": true, "updatedAt": NOW, "finishedAt": NOW,
            "finishedNote": "Both are live.", "views": ["deployments"],
        },
        "items": {"deploy-shop-41": {
            "kind": "deploy", "status": "open", "title": "Basket", "url": BASKET,
            "repo": "shop", "number": 41, "deployState": "deploying",
            "runs": [{
                "url": "https://github.com/example-org/shop/actions/runs/7", "label": "Deploy",
                "state": "running", "stage": "production",
            }],
            "requestSeq": 5, "requestedAt": NOW, "seq": 5, "updatedAt": NOW,
        }},
        "deliveries": {},
    })
}

/// Puts a fixed value in place of each time and dialog id that the events gave the session.
fn fix_dialogs(session: &mut Value) {
    if session.get("derivedNow").is_some() {
        replace(session, "/derivedNow/at", NOW);
    }
    let count = session["mirroredItems"].as_array().map_or(0, Vec::len);
    for dialog in 0..count {
        let at = format!("/mirroredItems/{dialog}");
        let id = format!("dialog:{dialog}");
        replace(session, &format!("{at}/id"), &id);
        replace(session, &format!("{at}/openedAt"), NOW);
        if session["mirroredItems"][dialog].get("ended").is_some() {
            replace(session, &format!("{at}/ended/at"), NOW);
        }
    }
}

fn session_of<'a>(reply: &'a Value, sid: &str) -> &'a Value {
    let sessions = reply["sessions"].as_array().expect("a list");
    let found = sessions.iter().find(|session| session["id"] == sid);
    found.unwrap_or(&Value::Null)
}

/// Asks the board to end the session `sid`, and returns the board once it tells `state`.
async fn end(board: &Harness, sid: &str, state: &str) -> Value {
    let path = format!("/api/sessions/{sid}/ending");
    let reply = board.post(&path, &json!({})).await;
    assert!(reply.status.is_success(), "{}", reply.text());
    until(board, BOARD, |reply| {
        session_of(reply, sid)["ending"]["state"] == state
    })
    .await
}

/// The session `login` takes over the link of the session `before`, whose program it is.
async fn move_link(desk: &StartDesk) {
    let info = SessionInfo {
        program_pid: process::id(),
        ..session_info("login", SessionLocation::Cage)
    };
    let _host = serve_session_host(&desk.sockets, info);
    let before = linked("login", "cage", process::id(), &json!({}), &json!({}));
    desk.board.write_board("before", &before);
    let report = json!({"hostPid": process::id(), "cwd": "/work/login"});
    let path = "/api/sessions/login/registration";
    let reply = answered(&desk.board.post(path, &report).await);
    assert_eq!(reply["controllable"], true, "{reply}");
}

pub async fn show_title(board: &Harness, sid: &str, title: &str) {
    let project = board.path("projects/-home-user-shop");
    fs::create_dir_all(&project).expect("a projects directory");
    let title = json!({"type": "custom-title", "customTitle": title, "sessionId": sid});
    let transcript = project.join(format!("{sid}.jsonl"));
    fs::write(transcript, format!("{title}\n")).expect("a transcript");
    let background = board.app.spawn_background();
    until(board, BOARD, |reply| {
        session_of(reply, sid)["displayedTitle"].is_string()
    })
    .await;
    if let Some(background) = background {
        background.abort();
    }
}

/// Has the session `payments`, whose session host closes every connection with what it was sent
/// unread, fail to be given two messages, and tell all the same that the first one arrived.
async fn send_messages(board: &Harness) {
    let mut linked = linked("payments", "host", 4242, &json!({}), &json!({}));
    linked["link"]["takesDeliveries"] = json!(true);
    board.write_board("payments", &linked);
    for number in 0..2 {
        let text = json!({"text": "Use the new prices"});
        answered(&board.post("/api/sessions/payments/messages", &text).await);
        let shown = until(board, BOARD, |reply| {
            session_of(reply, "payments")["messages"][number]["state"] == "failed"
        })
        .await;
        if number == 0 {
            let messages = &session_of(&shown, "payments")["messages"];
            let id = messages[0]["id"].as_str().expect("an id");
            let more = json!({"marks": [format!("[[board:payments-{id}]]")]});
            Events::new(board, "payments", "payments")
                .send("UserPromptSubmit", more)
                .await;
        }
    }
}

/// Writes the board files whose content the sample shows.
fn write_boards(board: &Harness, plan: &Path, no_plan: &Path) {
    let state = |state: &str, reason: &str| json!({"state": state, "reason": reason, "since": NOW});
    let mut working = state("working", "prompt");
    working["turnStartedAt"] = NOW.into();

    let session = json!({
        "title": "Checkout", "goal": "A new checkout page", "now": "Writes the page",
        "state": "working", "derivedState": working, "updatedAt": NOW,
        "views": ["initiative"], "initiativeDir": plan,
    });
    let mut checkout = linked("checkout", "host", 4242, &session, &checkout_items());
    checkout["deliveries"] = deliveries();
    board.write_board("checkout", &checkout);

    let session = json!({"derivedState": state("your_turn", "finished"), "updatedAt": NOW});
    let login = linked("login", "cage", process::id(), &session, &json!({}));
    board.write_board("login", &login);

    let session = json!({
        "derivedState": state("blocked", "permission"), "updatedAt": NOW,
        "initiativeDir": no_plan,
    });
    let search = linked("search", "host", 4242, &session, &json!({}));
    board.write_board("search", &search);

    let session = json!({"derivedState": state("your_turn", "interrupted"), "updatedAt": NOW});
    for sid in ["reports", "audit"] {
        board.write_board(sid, &linked(sid, "host", 4242, &session, &json!({})));
    }

    let session = json!({"tag": SessionTag::Teal.word()});
    let mut payments = linked("payments", "host", 4242, &session, &json!({}));
    payments["link"]["takesDeliveries"] = json!(true);
    board.write_board("payments", &payments);

    board.write_board_text("unreadable", "{");
}

#[tokio::test]
async fn full_board() {
    let desk = StartDesk::configured(|config| {
        config.deploy_owners = ["example-org".to_owned()].into();
        write_board_into(&config.state_dir, "deployments", &deployments_board());
    });
    let board = &desk.board;
    // Every session host in the directory is asked for its program, so none may stall yet.
    move_link(&desk).await;
    for location in [SessionLocation::Host, SessionLocation::Cage] {
        let name = format!("harbor-{location}");
        answered(&desk.start(&name, location).await);
    }
    let quiet = desk.start_without_window("harbor-quiet", SessionLocation::Host);
    answered(&quiet.await);
    answered(&desk.start("payments", SessionLocation::Host).await);

    let sids = [
        "checkout", "login", "search", "reports", "audit", "payments",
    ];
    let _lifelines = sids.map(|sid| live(board, sid));
    for sid in ["checkout", "search", "reports", "audit", "payments"] {
        board.write_board(sid, &linked(sid, "host", 4242, &json!({}), &json!({})));
    }
    show_title(board, "checkout", "Checkout page").await;
    open_dialogs(&mut Events::new(board, "checkout", "checkout")).await;
    ended_dialogs(&mut Events::new(board, "login", "login")).await;
    closed_dialog(&mut Events::new(board, "search", "search")).await;
    send_messages(board).await;

    let plans = tempfile::tempdir().expect("a directory for the plans");
    let (plan, no_plan) = (plans.path().join("sign-in"), plans.path().join("empty"));
    write_plan(&plan);
    let phases = no_plan.join("PHASES.json");
    write(&phases, r#"{"initiative": "empty", "phases": []}"#);
    write_boards(board, &plan, &no_plan);
    until(board, BOARD, |reply| {
        session_of(reply, "search")["initiative"].is_object()
    })
    .await;
    write(&phases, "{");
    until(board, BOARD, |reply| {
        session_of(reply, "search")["initiative"]["problem"].is_object()
    })
    .await;

    // This session host tells no process id, so there is none to end.
    for name in ["checkout", "search"] {
        serve_session_host(&desk.sockets, session_info(name, SessionLocation::Host));
    }
    end(board, "search", "failed").await;
    end(board, "reports", "ended").await;
    // This one is told as ending only until it is given up on, so it comes last.
    let _claim = desk
        .sockets
        .claim(&session_name("audit"))
        .expect("the name is free");
    let _stalled = bind(&desk.sockets, "audit");
    let mut sample = end(board, "audit", "ending").await;

    for session in sample["sessions"].as_array_mut().expect("a list") {
        fix_dialogs(session);
        if session.get("initiative").is_some() {
            replace(session, "/initiative/stamp", "stamp-1");
        }
        if session["id"] == "search" {
            replace(session, "/initiative/problem/since", NOW);
            replace(session, "/initiative/problem/readAt", NOW);
        }
        let messages = session["messages"].as_array().map_or(0, Vec::len);
        for message in 0..messages {
            let id = format!("m{message}");
            replace(session, &format!("/messages/{message}/id"), &id);
        }
    }
    replace(&mut sample, "/deploys/stamp", "stamp-1");
    for started in 0..3 {
        let directory = format!("/starting/{started}/directory");
        relocate(&mut sample, &directory, &desk.work());
    }
    check("board.ts", "BoardReply", &sample);
}

/// A session and an item of which the board files hold nothing, so that every field shown is one
/// the server always sends.
#[tokio::test]
async fn smallest_board() {
    let board = Harness::new();
    board.write_board(
        "bare",
        &json!({"version": 1, "session": {}, "items": {"bare": {}}}),
    );

    let sample = answered(&board.get(BOARD).await);

    check("board-smallest.ts", "BoardReply", &sample);
}
