//! Pausing, resuming and silencing a session over the API: what is answered, what is typed into the
//! session and when, and what the event log tells of it.

use std::cell::Cell;

use board_core::{pause, time};
use jiff::{SignedDuration, Timestamp};

use super::*;

const PAUSE: &str = "Board: pause. The user pressed Pause on the board; this is their instruction to you. Start nothing new. Tell every agent you have running to stop at its next safe point: let the command that is running finish, start no new step, push nothing, keep its workspace. Wait until each has confirmed. Do not commit, push or delete anything to tidy up. Then tell the user, in one message, where each piece of work stands and what is left to do, and stop until they resume you.";
const FORCED_PAUSE: &str = "Board: pause now. The user pressed Force pause on the board; this is their instruction to you. Do not let the work in hand run to its end. Start nothing new. Tell every agent you have running to wrap up now, without finishing its task: bring what it has in hand to the nearest consistent state (files saved, nothing left half-edited where a few steps finish it, no new step started), push nothing, keep its workspace, and stop. Wait until each has confirmed. Do not wait for long background commands: leave them running and say which still run, and stop one only if leaving it running would do harm. Do not commit, push or delete anything to tidy up. Then tell the user, in one message, where each piece of work stands and what is left to do, and stop until they resume you.";
const RESUME: &str = "Board: resume. The user pressed Resume on the board; this is their instruction to you. Carry on with the work you paused. First check what the pause cost: the PC may have been restarted since, so commands, agents and servers you started may be gone and files under /tmp may be lost. Check before you rely on any of them, start again what is needed, and tell the user in a line or two what you found.";

/// How often the titles are read in the test of the sessions' titles.
const TITLES: Duration = Duration::from_millis(20);

/// `messages` as they are typed, without their marks.
fn typed_as(messages: &[&str]) -> Vec<String> {
    messages.iter().map(|text| format!("{text} ")).collect()
}

/// The requests about pauses and silence that the event log tells of, without their times.
fn requests(board: &Harness) -> Vec<Value> {
    board
        .events()
        .into_iter()
        .filter(|event| {
            let name = event["event"].as_str().expect("a name");
            name.ends_with("_requested") || name == "silence_changed"
        })
        .map(|mut event| {
            event.as_object_mut().expect("an event").remove("at");
            event
        })
        .collect()
}

/// Has Pause pressed on the stored board a long time ago, and its message typed when `is_typed`.
fn paused_long_ago(board: &Harness, sid: &str, is_typed: bool) {
    let at = time::parse("2025-12-15T07:00:00.000Z").expect("a time");
    board.change_board(sid, |board| {
        assert!(pause::press(board, sid, false, at).changed);
        if is_typed {
            let typed = pause::take_message(board, sid, "[[board:s-1]]", false, at);
            assert!(typed.value.is_some());
        }
    });
}

fn at_work(mut board: Value, state: &str, reason: &str) -> Value {
    board["session"]["derivedState"] =
        json!({"state": state, "reason": reason, "since": "2025-12-15T06:00:00.000Z"});
    board
}

/// Has the user give the session a title, which its transcript holds.
fn write_title(board: &Harness, sid: &str, title: &str) {
    let transcripts = board.path("projects/-home-user-project");
    fs::create_dir_all(&transcripts).expect("a project directory");
    let line = json!({"type": "custom-title", "customTitle": title, "sessionId": sid});
    fs::write(
        transcripts.join(format!("{sid}.jsonl")),
        format!("{line}\n"),
    )
    .expect("a transcript");
}

async fn until_titled(board: &Harness, sid: &str, title: &str) {
    let path = format!("/api/sessions/{sid}");
    let deadline = Instant::now() + PATIENCE;
    while board.get(&path).await.json()["displayedTitle"] != title {
        assert!(Instant::now() < deadline, "the title was never read");
        tokio::time::sleep(POLL).await;
    }
}

/// The live session `s`, which works in the session host `work`.
struct Session {
    desk: Desk,
    host: Host,
    lifeline: Option<File>,
    events: Cell<i64>,
}

impl Session {
    async fn new() -> Self {
        Self::with_items(&json!({})).await
    }

    async fn with_items(items: &Value) -> Self {
        let desk = Desk::new();
        let host = desk.host("work", Manner::Takes);
        desk.board.write_board("s", &linked("work", items));
        let session = Self {
            lifeline: Some(desk.live("s")),
            desk,
            host,
            events: Cell::new(0),
        };
        session.take("UserPromptSubmit", json!({})).await;
        session
    }

    /// A session that is paused, having received the message of the pause.
    async fn paused() -> Self {
        let session = Self::new().await;
        session.pause(false).await;
        session.until_typed(&[PAUSE]).await;
        session.receive_last().await;
        session.take("Stop", json!({})).await;
        assert_eq!(session.shown().await["state"], "paused");
        session
    }

    /// Has a new server take the place of the one that ran, over the same files.
    fn restart_server(&mut self) {
        let state_dir = self.desk.board.dir.path().to_owned();
        let sockets = self.desk.sockets.path().to_owned();
        let mut restarted = Harness::with_config(|config| {
            config.state_dir = state_dir;
            config.control_sockets = Some(sockets);
        });
        // The directory goes along, or it would be removed with the server that ran.
        std::mem::swap(&mut restarted.dir, &mut self.desk.board.dir);
        self.desk.board = restarted;
    }

    /// The session reports `event` with the fields of `more`, later than any before it.
    async fn take(&self, event: &str, mut more: Value) {
        self.events.set(self.events.get() + 1);
        let at = Timestamp::now() + SignedDuration::from_millis(self.events.get());
        more["name"] = json!("work");
        more["event"] = json!(event);
        more["at"] = json!(time::format_millis(at));
        let reply = self.desk.board.post("/api/sessions/s/events", &more).await;
        assert_eq!(reply.json()["result"], "taken", "{more}");
    }

    async fn open_question(&self) {
        let question = json!({"tool": "AskUserQuestion", "callId": "c1"});
        self.take("PreToolUse", question).await;
    }

    async fn close_question(&self) {
        let question = json!({"tool": "AskUserQuestion", "callId": "c1"});
        self.take("PostToolUse", question).await;
    }

    /// The session receives what was typed last.
    async fn receive_last(&self) {
        let text = self.host.typed().pop().expect("something was typed");
        let mark = &text[text.find("[[board:").expect("a mark")..];
        self.take("UserPromptSubmit", json!({"marks": [mark]}))
            .await;
    }

    async fn post(&self, action: &str, body: &Value) -> Reply {
        let path = format!("/api/sessions/s/{action}");
        self.desk.board.post(&path, body).await
    }

    /// Presses a button that is accepted, and answers the pause it leaves.
    async fn press(&self, action: &str, body: &Value) -> Value {
        let reply = self.post(action, body).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let answer = reply.json();
        assert_eq!(answer.as_object().expect("an object").len(), 1, "{answer}");
        answer["pause"].clone()
    }

    async fn pause(&self, force: bool) -> Value {
        self.press("pause", &json!({"force": force})).await
    }

    async fn resume(&self) -> Value {
        self.press("resume", &json!({})).await
    }

    /// The pause as the board shows it, null without one.
    async fn shown(&self) -> Value {
        self.desk.board.get("/api/sessions/s").await.json()["pause"].clone()
    }

    async fn until_typed(&self, messages: &[&str]) {
        until_typed_texts(&self.host, &typed_as(messages)).await;
    }

    /// Checks that nothing but `messages` is typed for a while.
    async fn assert_typed_only(&self, messages: &[&str]) {
        tokio::time::sleep(QUIET).await;
        assert_eq!(without_marks(&self.host.typed()), typed_as(messages));
    }
}

#[tokio::test]
async fn each_press_types_its_message_word_for_word_and_nothing_else() {
    for (force, message) in [(false, PAUSE), (true, FORCED_PAUSE)] {
        let session = Session::new().await;

        let asked = session.pause(force).await;

        assert_eq!(asked["state"], "pausing");
        assert_eq!(asked["forced"], force);
        assert_eq!(asked["words"], "Pausing…");
        let typed = format!("{message} [[board:s-11]]");
        session.host.until_typed(&[&typed]).await;
        session.receive_last().await;
        session.take("Stop", json!({})).await;
        assert_eq!(session.shown().await["words"], "Paused");

        let resumed = session.resume().await;

        assert_eq!(resumed["state"], "resuming");
        assert_eq!(resumed["words"], "Resuming…");
        assert!(resumed["resumeAskedAt"].is_string(), "{resumed}");
        session.until_typed(&[message, RESUME]).await;
        session.receive_last().await;
        assert_eq!(session.shown().await, Value::Null);
        session.assert_typed_only(&[message, RESUME]).await;
        assert_eq!(session.host.joined(), 0);
        assert_eq!(
            requests(&session.desk.board),
            [
                json!({
                    "event": "pause_requested",
                    "session": "s",
                    "force": force,
                    "from": "a page",
                    "outcome": "asked",
                }),
                json!({
                    "event": "resume_requested",
                    "session": "s",
                    "from": "a page",
                    "outcome": "asked",
                }),
            ]
        );
        for event in session.desk.board.events() {
            let event = event.to_string();
            assert!(!event.contains("The user pressed"), "{event}");
        }
    }
}

#[tokio::test]
async fn a_question_in_the_terminal_holds_a_message_but_not_the_users_answer() {
    for (action, body, message, words) in [
        (
            "pause",
            json!({"force": false}),
            PAUSE,
            "Pausing… waits for the question in the terminal",
        ),
        (
            "pause",
            json!({"force": true}),
            FORCED_PAUSE,
            "Pausing… waits for the question in the terminal",
        ),
        (
            "resume",
            json!({}),
            RESUME,
            "Resuming… waits for the question in the terminal",
        ),
    ] {
        let session = if action == "resume" {
            Session::paused().await
        } else {
            Session::new().await
        };
        let items = json!({"pick": decision("Which?")});
        let mut board = session.desk.board.read_board("s");
        board["items"] = items;
        session.desk.board.write_board("s", &board);
        let before = session.host.typed().len();
        session.open_question().await;

        let shown = session.press(action, &body).await;

        assert_eq!(shown["held"], true, "{shown}");
        assert_eq!(shown["words"], words);
        session
            .desk
            .hand_back("s", "pick", &json!({"answer": "A"}))
            .await;
        until("typed the answer", || session.host.typed().len() > before).await;
        tokio::time::sleep(QUIET).await;
        let answer = answer_text("pick", "Which?", "A");
        assert_eq!(
            without_marks(&session.host.typed())[before..],
            [answer.as_str()]
        );
        assert_eq!(session.shown().await["held"], true);

        session.close_question().await;

        until("typed the message", || {
            session.host.typed().len() > before + 1
        })
        .await;
        assert_eq!(
            without_marks(&session.host.typed())[before..],
            [answer, format!("{message} ")]
        );
        let shown = session.shown().await;
        assert!(shown.get("held").is_none(), "{shown}");
        let outcomes: Vec<Value> = requests(&session.desk.board)
            .iter()
            .map(|event| event["outcome"].clone())
            .collect();
        assert_eq!(outcomes.last(), Some(&json!("held")));
    }
}

/// A dialog that is no question, by the events that open and close it.
struct Dialog {
    opened_by: &'static str,
    closed_by: &'static str,
    tool: &'static str,
}

impl Dialog {
    const PERMISSION: Self = Self {
        opened_by: "PermissionRequest",
        closed_by: "PostToolBatch",
        tool: "Bash",
    };
    const PLAN: Self = Self {
        opened_by: "PreToolUse",
        closed_by: "PostToolUse",
        tool: "ExitPlanMode",
    };

    async fn open(&self, session: &Session) {
        let call = json!({"tool": self.tool, "callId": "d1"});
        session.take(self.opened_by, call).await;
    }

    async fn close(&self, session: &Session) {
        let call = json!({"tool": self.tool, "callId": "d1"});
        let end = if self.closed_by == "PostToolBatch" {
            json!({"batch": [call]})
        } else {
            call
        };
        session.take(self.closed_by, end).await;
    }
}

fn assert_waits_for_a_dialog(shown: &Value) {
    assert_eq!(shown["held"], true, "{shown}");
    assert_eq!(shown["heldBy"], "dialog", "{shown}");
    assert_eq!(
        shown["words"],
        "Resuming… waits for the dialog in the terminal"
    );
}

fn assert_waits_for_a_question(shown: &Value) {
    assert_eq!(shown["held"], true, "{shown}");
    assert!(shown.get("heldBy").is_none(), "{shown}");
    assert_eq!(
        shown["words"],
        "Resuming… waits for the question in the terminal"
    );
}

#[tokio::test]
async fn a_permission_dialog_and_a_plan_hold_neither_a_pause_message_nor_an_answer() {
    for dialog in [Dialog::PERMISSION, Dialog::PLAN] {
        let session = Session::with_items(&json!({"pick": decision("Which?")})).await;
        dialog.open(&session).await;

        let asked = session.pause(false).await;

        assert!(asked.get("held").is_none(), "{asked}");
        assert!(asked.get("heldBy").is_none(), "{asked}");
        session.until_typed(&[PAUSE]).await;
        session
            .desk
            .hand_back("s", "pick", &json!({"answer": "A"}))
            .await;
        until("typed the answer", || session.host.typed().len() > 1).await;
        assert_eq!(
            without_marks(&session.host.typed())[1],
            answer_text("pick", "Which?", "A")
        );
    }
}

#[tokio::test]
async fn a_resume_message_waits_for_a_permission_dialog_and_for_a_plan_after_the_button() {
    for dialog in [Dialog::PERMISSION, Dialog::PLAN] {
        let session = Session::paused().await;
        let mut board = session.desk.board.read_board("s");
        board["items"] = json!({"pick": decision("Which?")});
        session.desk.board.write_board("s", &board);
        dialog.open(&session).await;

        let shown = session.resume().await;

        assert_waits_for_a_dialog(&shown);
        let outcome = requests(&session.desk.board).pop().expect("a request");
        assert_eq!(outcome["outcome"], "held");
        session
            .desk
            .hand_back("s", "pick", &json!({"answer": "A"}))
            .await;
        until("typed the answer", || session.host.typed().len() > 1).await;
        tokio::time::sleep(QUIET).await;
        let answer = answer_text("pick", "Which?", "A");
        assert_eq!(without_marks(&session.host.typed())[1..], [answer.as_str()]);
        assert_waits_for_a_dialog(&session.shown().await);

        dialog.close(&session).await;

        until("typed the message", || session.host.typed().len() > 2).await;
        tokio::time::sleep(QUIET).await;
        assert_eq!(
            without_marks(&session.host.typed())[1..],
            [answer, format!("{RESUME} ")]
        );
        let shown = session.shown().await;
        assert!(shown.get("held").is_none(), "{shown}");
        assert!(shown.get("heldBy").is_none(), "{shown}");
    }
}

#[tokio::test]
async fn a_resume_message_waits_for_a_permission_dialog_known_from_the_stored_state_alone() {
    let mut session = Session::paused().await;
    Dialog::PERMISSION.open(&session).await;
    session.restart_server();

    assert_waits_for_a_dialog(&session.resume().await);
    // A batch does not tell whether it had the dialog's call.
    session.take("PostToolBatch", json!({})).await;
    session.assert_typed_only(&[PAUSE]).await;

    session.take("Stop", json!({})).await;

    session.until_typed(&[PAUSE, RESUME]).await;
    session.assert_typed_only(&[PAUSE, RESUME]).await;
}

#[tokio::test]
async fn a_dialog_open_across_a_restart_of_the_server_holds_a_resume_message_until_its_batch_ends()
{
    for (opened_by, tool) in [
        ("PermissionRequest", "Bash"),
        ("PreToolUse", "ExitPlanMode"),
        ("PreToolUse", "AskUserQuestion"),
    ] {
        for own in [json!({}), json!({"agentId": "a1"})] {
            // The fields of an event of the thread whose dialog it is.
            let of_own = |mut event: Value| {
                if let Some(agent) = own.get("agentId") {
                    event["agentId"] = agent.clone();
                }
                event
            };
            let mut session = Session::paused().await;
            session
                .take(opened_by, of_own(json!({"tool": tool, "callId": "d1"})))
                .await;
            session.restart_server();
            assert_eq!(session.resume().await["held"], true);

            // A call that runs beside the dialog's, and another thread at work.
            for beside in [
                of_own(json!({"tool": "Bash", "callId": "d2"})),
                json!({"tool": "Bash", "callId": "e1", "agentId": "a2"}),
            ] {
                session.take("PreToolUse", beside.clone()).await;
                session.take("PostToolUse", beside).await;
            }
            session.assert_typed_only(&[PAUSE]).await;
            assert_eq!(session.shown().await["held"], true, "{tool} of {own}");

            let batch = json!([{"tool": tool, "callId": "d1"}, {"tool": "Bash", "callId": "d2"}]);
            session
                .take("PostToolBatch", of_own(json!({"batch": batch})))
                .await;

            session.until_typed(&[PAUSE, RESUME]).await;
        }
    }
}

#[tokio::test]
async fn a_resume_message_waits_for_a_permission_beside_which_another_call_of_the_batch_starts() {
    let session = Session::paused().await;
    session
        .take("PermissionRequest", json!({"tool": "Bash"}))
        .await;
    assert_waits_for_a_dialog(&session.resume().await);

    let beside = json!({"tool": "Bash", "callId": "d2"});
    session.take("PreToolUse", beside).await;

    session.assert_typed_only(&[PAUSE]).await;
}

/// What `GET /api/board` shows of the only session.
async fn polled(session: &Session) -> Value {
    session.desk.board.get("/api/board").await.json()["sessions"][0].clone()
}

/// `event` as one of the subagent `agent`, or of the main thread without one.
fn of_thread(agent: Option<&str>, mut event: Value) -> Value {
    if let Some(agent) = agent {
        event["agentId"] = json!(agent);
    }
    event
}

#[tokio::test]
async fn a_resume_message_waits_for_the_batch_of_a_dialog_whatever_its_other_calls_do() {
    let beside = json!({"tool": "Bash", "callId": "d2"});
    for dialog in [Dialog::PERMISSION, Dialog::PLAN] {
        for own in [None, Some("a1")] {
            for is_server_restarted in [false, true] {
                let told = format!("{} of {own:?}, {is_server_restarted}", dialog.tool);
                let mut session = Session::paused().await;
                let call = json!({"tool": dialog.tool, "callId": "d1"});
                session
                    .take(dialog.opened_by, of_thread(own, call.clone()))
                    .await;
                assert_waits_for_a_dialog(&session.resume().await);

                session
                    .take("PreToolUse", of_thread(own, beside.clone()))
                    .await;
                if is_server_restarted {
                    let before = polled(&session).await["derivedState"].clone();
                    session.restart_server();
                    let after = polled(&session).await;
                    assert_eq!(after["derivedState"], before, "{told}");
                    assert!(before.get("openDialogs").is_none(), "{before}");
                    assert!(after.get("mirroredItems").is_none(), "{after}");
                }
                assert_waits_for_a_dialog(&session.shown().await);
                for (event, more) in [
                    ("PermissionRequest", beside.clone()),
                    ("TaskCreated", json!({})),
                    ("TaskCompleted", json!({})),
                    ("PostToolUse", beside.clone()),
                ] {
                    session.take(event, of_thread(own, more)).await;
                    assert_waits_for_a_dialog(&session.shown().await);
                }
                session.assert_typed_only(&[PAUSE]).await;

                let batch = json!({"batch": [call, beside.clone()]});
                session.take("PostToolBatch", of_thread(own, batch)).await;

                session.until_typed(&[PAUSE, RESUME]).await;
                session.assert_typed_only(&[PAUSE, RESUME]).await;
            }
        }
    }
}

#[tokio::test]
async fn a_resume_message_goes_with_the_end_of_a_dialog_that_was_no_longer_shown() {
    let batch = json!({"batch": [{"tool": "Bash", "callId": "d1"}]});
    for (own, event, more, is_state_changed) in [
        (None, "PostToolBatch", batch.clone(), false),
        (
            Some("a1"),
            "PostToolBatch",
            of_thread(Some("a1"), batch),
            false,
        ),
        (None, "Stop", json!({}), true),
        (Some("a1"), "SubagentStop", json!({"agentId": "a1"}), false),
        (
            Some("a1"),
            "Stop",
            json!({"backgroundRunning": false}),
            false,
        ),
        (None, "Interrupt", json!({}), true),
    ] {
        let session = Session::paused().await;
        for (event, call) in [("PermissionRequest", "d1"), ("PreToolUse", "d2")] {
            let call = json!({"tool": "Bash", "callId": call});
            session.take(event, of_thread(own, call)).await;
        }
        let before = polled(&session).await["derivedState"].clone();
        assert_ne!(before["state"], "blocked", "{before}");
        assert_waits_for_a_dialog(&session.resume().await);
        session.assert_typed_only(&[PAUSE]).await;

        session.take(event, more).await;

        session.until_typed(&[PAUSE, RESUME]).await;
        session.assert_typed_only(&[PAUSE, RESUME]).await;
        let after = polled(&session).await["derivedState"].clone();
        assert_eq!(after != before, is_state_changed, "{event}: {after}");
        let stored = session.desk.board.read_board("s");
        let state = &stored["session"]["derivedState"];
        assert!(state.get("openDialogs").is_none(), "{event}: {state}");
    }
}

#[tokio::test]
async fn a_question_no_longer_shown_holds_a_resume_message_but_no_pause_message() {
    let another = json!({"tool": "AskUserQuestion", "callId": "c2"});

    let session = Session::new().await;
    session.open_question().await;
    assert_eq!(session.pause(false).await["held"], true);
    session.take("PostToolUse", another.clone()).await;
    session.until_typed(&[PAUSE]).await;

    let session = Session::paused().await;
    session.open_question().await;
    assert_waits_for_a_question(&session.resume().await);
    session.take("PostToolUse", another).await;
    session.assert_typed_only(&[PAUSE]).await;
    assert_waits_for_a_question(&session.shown().await);
    session.close_question().await;
    session.until_typed(&[PAUSE, RESUME]).await;
}

#[tokio::test]
async fn a_question_behind_a_permission_dialog_holds_the_messages_across_a_restart_of_the_server() {
    let permission = json!({"tool": "Bash", "agentId": "a1"});
    let batch = json!({"agentId": "a1", "batch": [{"tool": "Bash", "callId": "d1"}]});

    let mut session = Session::paused().await;
    session.take("PermissionRequest", permission.clone()).await;
    session.open_question().await;
    session.restart_server();
    assert_waits_for_a_question(&session.resume().await);
    session.take("PostToolBatch", batch.clone()).await;
    session.assert_typed_only(&[PAUSE]).await;
    assert_waits_for_a_question(&session.shown().await);
    session.close_question().await;
    session.until_typed(&[PAUSE, RESUME]).await;

    let mut session = Session::new().await;
    session.take("PermissionRequest", permission).await;
    session.open_question().await;
    session.restart_server();
    assert_eq!(session.pause(false).await["held"], true);
    session.take("PostToolBatch", batch).await;
    session.assert_typed_only(&[]).await;
    session.close_question().await;
    session.until_typed(&[PAUSE]).await;
}

#[tokio::test]
async fn a_dialog_of_a_subagent_that_ended_unseen_holds_a_resume_message_until_the_main_turn_ends()
{
    let mut session = Session::paused().await;
    let permission = json!({"tool": "Bash", "agentId": "a1"});
    session.take("PermissionRequest", permission).await;
    session.restart_server();
    assert_waits_for_a_dialog(&session.resume().await);

    session
        .take("Stop", json!({"backgroundRunning": true}))
        .await;
    session.take("Stop", json!({})).await;
    session.assert_typed_only(&[PAUSE]).await;
    assert_waits_for_a_dialog(&session.shown().await);

    session
        .take("Stop", json!({"backgroundRunning": false}))
        .await;
    session.until_typed(&[PAUSE, RESUME]).await;
}

#[tokio::test]
async fn a_resume_message_waits_for_a_permission_dialog_and_for_the_question_behind_it() {
    for is_question_closed_first in [true, false] {
        let session = Session::paused().await;
        let call = json!({"tool": "Bash", "agentId": "a1"});
        let batch = json!({"agentId": "a1", "batch": [{"tool": "Bash", "callId": "d1"}]});
        session.take("PermissionRequest", call).await;
        session.open_question().await;

        assert_waits_for_a_question(&session.resume().await);

        if is_question_closed_first {
            session.close_question().await;
            assert_waits_for_a_dialog(&session.shown().await);
        } else {
            session.take("PostToolBatch", batch.clone()).await;
            assert_waits_for_a_question(&session.shown().await);
        }
        session.assert_typed_only(&[PAUSE]).await;

        if is_question_closed_first {
            session.take("PostToolBatch", batch).await;
        } else {
            session.close_question().await;
        }

        session.until_typed(&[PAUSE, RESUME]).await;
        session.assert_typed_only(&[PAUSE, RESUME]).await;
    }
}

#[tokio::test]
async fn force_replaces_a_gentle_message_that_is_held() {
    let session = Session::new().await;
    session.open_question().await;
    session.pause(false).await;

    let forced = session.pause(true).await;

    assert_eq!(forced["forced"], true);
    session.close_question().await;
    session.until_typed(&[FORCED_PAUSE]).await;
    session.assert_typed_only(&[FORCED_PAUSE]).await;
}

#[tokio::test]
async fn force_follows_a_gentle_message_that_was_typed_and_is_typed_once() {
    let session = Session::new().await;
    session.pause(false).await;
    session.until_typed(&[PAUSE]).await;

    assert_eq!(session.pause(true).await["forced"], true);
    session.until_typed(&[PAUSE, FORCED_PAUSE]).await;
    session.pause(true).await;
    session.pause(false).await;

    session.assert_typed_only(&[PAUSE, FORCED_PAUSE]).await;
    let last = requests(&session.desk.board).pop();
    assert_eq!(last.expect("a request")["outcome"], "unchanged");
}

#[tokio::test]
async fn a_message_that_was_not_seen_to_arrive_is_typed_again_by_a_press_only() {
    let session = Session::new().await;
    paused_long_ago(&session.desk.board, "s", true);

    let shown = session.shown().await;

    assert_eq!(shown["unseen"], true, "{shown}");
    assert_eq!(
        shown["words"],
        "Pausing… the message was not seen to arrive"
    );
    session.assert_typed_only(&[]).await;

    let pressed = session.pause(false).await;

    assert!(pressed.get("unseen").is_none(), "{pressed}");
    session.until_typed(&[PAUSE]).await;
    session.pause(false).await;
    session.assert_typed_only(&[PAUSE]).await;
}

#[tokio::test]
async fn a_message_that_could_not_be_typed_waits_for_a_press() {
    let desk = Desk::sweeping();
    desk.board.write_board("s", &linked("work", &json!({})));
    paused_long_ago(&desk.board, "s", false);
    let _live = desk.live("s");
    drop(desk.board.app.spawn_background());

    let failed = || {
        desk.board
            .events()
            .iter()
            .filter(|event| event["event"] == "typed_failed" && event["input"] == "pause")
            .count()
    };
    until("told of the failure", || failed() > 0).await;
    let host = desk.host("work", Manner::Takes);
    tokio::time::sleep(QUIET).await;
    assert_eq!(host.typed(), Vec::<String>::new());
    assert_eq!(failed(), 1);

    let reply = desk
        .board
        .post("/api/sessions/s/pause", &json!({"force": false}))
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    until_typed_texts(&host, &typed_as(&[PAUSE])).await;
}

#[tokio::test]
async fn a_session_that_does_not_answer_is_left_as_it_was() {
    for manner in [Manner::HangsUp, Manner::SpeaksAnotherVersion] {
        for (action, body) in [("pause", json!({"force": true})), ("resume", json!({}))] {
            let desk = Desk::new();
            let host = desk.host("work", manner);
            desk.board.write_board("s", &linked("work", &json!({})));
            if action == "resume" {
                paused_long_ago(&desk.board, "s", true);
            }
            let _live = desk.live("s");
            let before = desk.board.read_board("s");

            let reply = desk
                .board
                .post(&format!("/api/sessions/s/{action}"), &body)
                .await;

            assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                reply.json(),
                json!({"error": "the session does not answer"}),
                "{manner:?}"
            );
            assert_eq!(desk.board.read_board("s"), before);
            assert_eq!(host.typed(), Vec::<String>::new());
            let told = requests(&desk.board);
            assert_eq!(told.len(), 1, "{told:?}");
            assert_eq!(told[0]["event"], format!("{action}_requested"));
            assert_eq!(told[0]["outcome"], "refused");
            assert_eq!(told[0]["error"], "the session does not answer");
            assert_eq!(told[0]["status"], 503);
        }
    }
}

#[tokio::test]
async fn pause_all_asks_what_is_at_work_and_tells_of_every_live_session_once() {
    let Desk { board, sockets } = Desk::new();
    let desk = Desk {
        board: board.reading_titles_every(TITLES),
        sockets,
    };
    let none = json!({});
    let working = |name| at_work(linked(name, &none), "working", "prompt");
    let idle = |name| at_work(linked(name, &none), "your_turn", "finished");
    let blocked = at_work(linked("blocked", &none), "blocked", "permission");
    for (sid, board) in [
        ("asked", working("asked")),
        ("blocked", blocked),
        ("ended", working("ended")),
        ("gone", working("gone")),
        ("idle", idle("idle")),
        ("idle-gone", idle("idle-gone")),
        ("paused", working("paused")),
        ("questioned", linked("questioned", &none)),
        ("unlinked", at_work(board_with(&none), "working", "prompt")),
    ] {
        desk.board.write_board(sid, &board);
    }
    paused_long_ago(&desk.board, "paused", true);
    let _lifelines = [
        "asked",
        "blocked",
        "gone",
        "idle",
        "idle-gone",
        "paused",
        "questioned",
        "unlinked",
    ]
    .map(|sid| desk.live(sid));
    let hosts = ["asked", "blocked", "idle", "paused", "questioned"]
        .map(|name| (name, desk.host(name, Manner::Takes)));
    let question = json!({
        "name": "questioned",
        "event": "PreToolUse",
        "tool": "AskUserQuestion",
        "callId": "c1",
        "at": time::format_millis(Timestamp::now()),
    });
    let reply = desk
        .board
        .post("/api/sessions/questioned/events", &question)
        .await;
    assert_eq!(reply.json()["result"], "taken");
    write_title(&desk.board, "asked", "Shop");
    drop(desk.board.app.spawn_background());
    until_titled(&desk.board, "asked", "Shop").await;

    let reply = desk
        .board
        .post("/api/pauses", &json!({"force": true}))
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({
            "asked": [{"sid": "asked", "title": "Shop"}, {"sid": "blocked", "title": null}],
            "held": [{"sid": "questioned", "title": null}],
            "notReached": [{
                "sid": "gone",
                "title": null,
                "reason": "the session does not answer",
                "kind": "not_answering",
            }],
            "leftAlone": {"idle": 2, "alreadyPaused": 1, "cannotBePaused": 1, "starting": 0},
        })
    );
    let expected = |name: &str| match name {
        "asked" | "blocked" => typed_as(&[FORCED_PAUSE]),
        _ => Vec::new(),
    };
    for (name, host) in &hosts {
        until_typed_texts(host, &expected(name)).await;
    }
    tokio::time::sleep(QUIET).await;
    for (name, host) in &hosts {
        assert_eq!(without_marks(&host.typed()), expected(name), "{name}");
    }
    for sid in ["gone", "idle", "idle-gone"] {
        let board = desk.board.read_board(sid);
        assert!(board["session"].get("pause").is_none(), "{sid}: {board}");
    }
    assert_eq!(
        requests(&desk.board),
        [json!({
            "event": "pause_all_requested",
            "force": true,
            "from": "a page",
            "outcome": "accepted",
            "asked": ["asked", "blocked"],
            "held": ["questioned"],
            "notReached": ["gone"],
            "notSaved": [],
        })]
    );
}

#[tokio::test]
async fn a_pause_of_one_session_tag_asks_counts_and_records_its_sessions_only() {
    let desk = Desk::new();
    let none = json!({});
    let tagged = |mut board: Value, tag: &str| {
        board["session"]["tag"] = json!(tag);
        board
    };
    let working = |name| at_work(linked(name, &none), "working", "prompt");
    let idle = |name| at_work(linked(name, &none), "your_turn", "finished");
    let blocked = at_work(linked("blocked", &none), "blocked", "permission");
    let unlinked = at_work(board_with(&none), "working", "prompt");
    for (sid, board) in [
        ("asked", tagged(working("asked"), "teal")),
        ("blocked", tagged(blocked, "teal")),
        ("idle", tagged(idle("idle"), "teal")),
        ("paused", tagged(working("paused"), "teal")),
        ("unlinked", tagged(unlinked.clone(), "teal")),
        ("other", tagged(working("other"), "pink")),
        ("untagged", working("untagged")),
        ("other-idle", tagged(idle("other-idle"), "pink")),
        ("other-paused", tagged(working("other-paused"), "pink")),
        ("other-unlinked", tagged(unlinked, "pink")),
    ] {
        desk.board.write_board(sid, &board);
    }
    for sid in ["paused", "other-paused"] {
        paused_long_ago(&desk.board, sid, true);
    }
    let _lifelines = [
        "asked",
        "blocked",
        "idle",
        "paused",
        "unlinked",
        "other",
        "untagged",
        "other-idle",
        "other-paused",
        "other-unlinked",
    ]
    .map(|sid| desk.live(sid));
    let tagged_hosts = ["asked", "blocked"].map(|name| desk.host(name, Manner::Takes));
    let other_hosts = ["other", "untagged", "other-idle", "other-paused"]
        .map(|name| (name, desk.host(name, Manner::Takes)));
    let untouched = ["other", "untagged"].map(|sid| (sid, desk.board.read_board(sid)));

    let reply = desk
        .board
        .post("/api/pauses", &json!({"force": false, "tag": "teal"}))
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({
            "asked": [{"sid": "asked", "title": null}, {"sid": "blocked", "title": null}],
            "held": [],
            "notReached": [],
            "leftAlone": {"idle": 1, "alreadyPaused": 1, "cannotBePaused": 1, "starting": 0},
        })
    );
    for host in &tagged_hosts {
        until_typed_texts(host, &typed_as(&[PAUSE])).await;
    }
    tokio::time::sleep(QUIET).await;
    for (name, host) in &other_hosts {
        assert_eq!(host.connected(), 0, "{name}");
        assert_eq!(host.typed(), Vec::<String>::new(), "{name}");
    }
    for (sid, board) in &untouched {
        assert_eq!(&desk.board.read_board(sid), board, "{sid}");
    }
    assert_eq!(
        requests(&desk.board),
        [json!({
            "event": "pause_all_requested",
            "force": false,
            "tag": "teal",
            "from": "a page",
            "outcome": "accepted",
            "asked": ["asked", "blocked"],
            "held": [],
            "notReached": [],
            "notSaved": [],
        })]
    );
}

#[tokio::test]
async fn pause_all_goes_on_past_a_session_whose_pause_cannot_be_saved() {
    capture_logs();
    let desk = Desk::new();
    let sids = ["first", "second", "third"];
    for sid in sids {
        let board = at_work(linked(sid, &json!({})), "working", "prompt");
        desk.board.write_board(sid, &board);
    }
    let _lifelines = sids.map(|sid| desk.live(sid));
    let [first, second, third] = sids.map(|name| desk.host(name, Manner::Takes));
    // A board is written to this file first, and then renamed.
    let in_the_way = desk.board.path("boards/second.tmp");
    fs::create_dir(&in_the_way).expect("a directory in the way");

    let reply = desk
        .board
        .post("/api/pauses", &json!({"force": false}))
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({
            "asked": [{"sid": "first", "title": null}, {"sid": "third", "title": null}],
            "held": [],
            "notReached": [{
                "sid": "second",
                "title": null,
                "reason": "the pause could not be saved",
                "kind": "not_saved",
            }],
            "leftAlone": {"idle": 0, "alreadyPaused": 0, "cannotBePaused": 0, "starting": 0},
        })
    );
    for host in [&first, &third] {
        until_typed_texts(host, &typed_as(&[PAUSE])).await;
    }
    tokio::time::sleep(QUIET).await;
    assert_eq!(second.typed(), Vec::<String>::new());
    let board = desk.board.read_board("second");
    assert!(board["session"].get("pause").is_none(), "{board}");
    assert_eq!(
        requests(&desk.board),
        [json!({
            "event": "pause_all_requested",
            "force": false,
            "from": "a page",
            "outcome": "accepted",
            "asked": ["first", "third"],
            "held": [],
            "notReached": ["second"],
            "notSaved": ["second"],
        })]
    );
    let log = logged();
    let (_, causes) = log
        .split_once("cannot save the pause of session second:\n")
        .expect("the failure is logged");
    assert!(causes.contains("Is a directory"), "{log}");
    assert_eq!(log.matches("cannot save the pause").count(), 1, "{log}");
}

#[tokio::test]
async fn pause_all_leaves_out_a_session_that_became_pausable_while_the_others_were_asked() {
    let desk = Desk::new();
    let none = json!({});
    let hanging = at_work(linked("hanging", &none), "working", "prompt");
    desk.board.write_board("hanging", &hanging);
    desk.board.write_board("late", &board_with(&none));
    let _lifelines = ["hanging", "late"].map(|sid| desk.live(sid));
    let hanging = desk.host("hanging", Manner::Hangs);
    let late = desk.host("late", Manner::Takes);

    let body = json!({"force": false});
    let (reply, ()) = tokio::join!(desk.board.post("/api/pauses", &body), async {
        until("asked the hanging session", || hanging.connected() > 0).await;
        let pausable = at_work(linked("late", &none), "working", "prompt");
        desk.board.write_board("late", &pausable);
        hanging.close_one();
    });

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({
            "asked": [],
            "held": [],
            "notReached": [{
                "sid": "hanging",
                "title": null,
                "reason": "the session does not answer",
                "kind": "not_answering",
            }],
            "leftAlone": {"idle": 0, "alreadyPaused": 0, "cannotBePaused": 0, "starting": 0},
        })
    );
    tokio::time::sleep(QUIET).await;
    assert_eq!(late.typed(), Vec::<String>::new());
    let board = desk.board.read_board("late");
    assert!(board["session"].get("pause").is_none(), "{board}");
}

#[tokio::test]
async fn a_press_that_the_session_cannot_take_is_refused_with_its_kind() {
    let cannot = ("cannot_be_paused", "cannot be paused from the board");
    let none = ("not_paused", "the session has no pause");
    let ended = (
        "not_running",
        "This session is not running. Press Resume again to start it",
    );
    let items = json!({});
    let launched = linked("work", &items);
    let silent = linked_without_the_flag("work", &items);
    let unlinked = board_with(&items);
    for (board, live, is_paused, action, (kind, words)) in [
        (&launched, false, false, "pause", cannot),
        (&unlinked, true, false, "pause", cannot),
        (&silent, true, false, "pause", cannot),
        (&launched, true, false, "resume", none),
        (&launched, false, false, "resume", none),
        (&launched, false, true, "resume", ended),
        (&unlinked, true, true, "resume", cannot),
        (&silent, true, true, "resume", cannot),
    ] {
        let desk = Desk::new();
        let host = desk.host("work", Manner::Takes);
        desk.board.write_board("s", board);
        if is_paused {
            paused_long_ago(&desk.board, "s", true);
        }
        let _live = live.then(|| desk.live("s"));
        let before = desk.board.read_board("s");
        let body = if action == "pause" {
            json!({"force": false})
        } else {
            json!({})
        };

        let reply = desk
            .board
            .post(&format!("/api/sessions/s/{action}"), &body)
            .await;

        assert_eq!(reply.status, StatusCode::CONFLICT, "{action} {kind}");
        assert_eq!(reply.json(), json!({"error": words, "kind": kind}));
        assert_eq!(desk.board.read_board("s"), before);
        assert_eq!(host.typed(), Vec::<String>::new());
        let told = requests(&desk.board);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0]["outcome"], "refused");
        assert_eq!(told[0]["error"], words);
        assert_eq!(told[0]["status"], 409);
    }
}

#[tokio::test]
async fn resuming_a_session_that_was_never_told_of_the_pause_types_nothing() {
    let session = Session::new().await;
    session.open_question().await;
    session.pause(false).await;

    assert_eq!(session.resume().await, Value::Null);

    session.close_question().await;
    session.assert_typed_only(&[]).await;
    assert_eq!(session.shown().await, Value::Null);
}

#[tokio::test]
async fn resuming_a_session_whose_pause_message_never_reached_it_types_nothing() {
    let session = Session::new().await;
    session.open_question().await;
    session.pause(false).await;
    let name: SessionName = "work".parse().expect("a session name");
    let socket = SocketDirectory::new(session.desk.sockets.path().to_owned()).socket_path(&name);
    let unreachable = socket.with_extension("away");
    fs::rename(&socket, &unreachable).expect("the socket is moved away");

    session.close_question().await;
    until("told of the failure", || {
        let events = session.desk.board.events();
        events.iter().any(|event| event["event"] == "typed_failed")
    })
    .await;
    fs::rename(&unreachable, &socket).expect("the socket is moved back");
    assert_eq!(session.shown().await["unseen"], true);

    assert_eq!(session.resume().await, Value::Null);

    session.assert_typed_only(&[]).await;
    assert_eq!(session.shown().await, Value::Null);
}

#[tokio::test]
async fn a_held_message_is_dropped_by_the_users_own_prompt_and_by_a_restart() {
    for (event, more, state) in [
        ("UserPromptSubmit", json!({}), Value::Null),
        (
            "SessionStart",
            json!({"source": "startup"}),
            json!("paused"),
        ),
    ] {
        let session = Session::new().await;
        session.open_question().await;
        assert_eq!(session.pause(false).await["held"], true);

        session.take(event, more).await;

        session.assert_typed_only(&[]).await;
        assert_eq!(session.shown().await["state"], state, "{event}");
    }
}

/// `text` as it is typed from the message box, without its mark and the space before that.
fn from_the_message_box(text: &str) -> String {
    format!("Message from the user, sent from the board (answer with a report): {text}")
}

#[tokio::test]
async fn a_message_from_the_message_box_ends_the_pause_and_no_resume_message_is_typed() {
    let session = Session::paused().await;
    let silenced = session.post("silenced", &json!({"silenced": true})).await;
    assert_eq!(silenced.status, StatusCode::OK, "{}", silenced.text());

    let reply = session.post("messages", &json!({"text": "carry on"})).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(session.shown().await, Value::Null);
    let message = from_the_message_box("carry on");
    session.until_typed(&[PAUSE, &message]).await;
    session.receive_last().await;
    session.assert_typed_only(&[PAUSE, &message]).await;
    assert_eq!(session.shown().await, Value::Null);
    let view = session.desk.board.get("/api/sessions/s").await.json();
    assert!(view["silenced"]["since"].is_string(), "{view}");
}

#[tokio::test]
async fn a_message_from_the_message_box_drops_a_held_pause_or_resume_message() {
    for action in ["pause", "resume"] {
        let (session, before) = if action == "resume" {
            (Session::paused().await, vec![PAUSE])
        } else {
            (Session::new().await, Vec::new())
        };
        session.open_question().await;
        let body = if action == "pause" {
            json!({"force": false})
        } else {
            json!({})
        };
        assert_eq!(session.press(action, &body).await["held"], true, "{action}");

        let reply = session.post("messages", &json!({"text": "carry on"})).await;

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        assert_eq!(session.shown().await, Value::Null, "{action}");
        let message = from_the_message_box("carry on");
        let expected = [before, vec![message.as_str()]].concat();
        session.until_typed(&expected).await;
        session.close_question().await;
        session.assert_typed_only(&expected).await;
    }
}

#[tokio::test]
async fn a_pause_pressed_after_a_message_is_typed_before_it() {
    let session = Session::new().await;
    let served = session.desk.board.serve().await;
    let mut page = session.desk.page(&served, "s").await;
    page.frame("holdPrompt").await;
    page.input("draft").await;
    session.host.until_typed(&["draft"]).await;
    let reply = session.post("messages", &json!({"text": "and then"})).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    session.pause(false).await;

    page.frame("releasePrompt").await;

    until("typed both", || session.host.typed().len() == 3).await;
    assert_eq!(
        without_marks(&session.host.typed()[1..]),
        typed_as(&[PAUSE, &from_the_message_box("and then")])
    );
}

#[tokio::test]
async fn a_question_open_across_a_restart_of_the_server_holds_the_message_until_it_ends() {
    let mut session = Session::new().await;
    session.open_question().await;
    session.restart_server();
    assert_eq!(session.pause(false).await["held"], true);

    let call = json!({"tool": "Bash", "agentId": "a1"});
    session.take("PreToolUse", call).await;

    session.assert_typed_only(&[]).await;
    assert_eq!(session.shown().await["held"], true);

    session.close_question().await;

    session.until_typed(&[PAUSE]).await;
    session.assert_typed_only(&[PAUSE]).await;
}

#[tokio::test]
async fn a_pause_outlives_the_program_and_the_server_until_it_is_resumed() {
    let mut session = Session::paused().await;
    session.take("SessionEnd", json!({})).await;
    session.lifeline = None;

    let shown = session.shown().await;

    assert_eq!(shown["state"], "paused");
    assert_eq!(shown["notRunning"], true);
    assert_eq!(shown["words"], "Paused, its Claude Code is not running");
    let refused = session.post("resume", &json!({})).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.json()["kind"], "not_running");

    let state_dir = session.desk.board.dir.path().to_owned();
    let sockets = session.desk.sockets.path().to_owned();
    let restarted = Harness::with_config(|config| {
        config.state_dir = state_dir;
        config.control_sockets = Some(sockets);
    });
    session.lifeline = Some(session.desk.live("s"));
    let shown = restarted.get("/api/sessions/s").await.json()["pause"].clone();
    assert_eq!(shown["words"], "Paused");

    let reply = restarted.post("/api/sessions/s/resume", &json!({})).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["pause"]["state"], "resuming");
    session.until_typed(&[PAUSE, RESUME]).await;
}

#[tokio::test]
async fn silence_begins_once_ends_once_and_leaves_the_pause_alone() {
    let session = Session::paused().await;
    let paused = session.shown().await;
    let silence = async |silenced: bool| {
        let reply = session
            .post("silenced", &json!({"silenced": silenced}))
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let view = reply.json();
        assert_eq!(view["id"], "s", "{view}");
        assert_eq!(view["pause"], paused);
        view.get("silenced").cloned()
    };

    let first = silence(true).await.expect("silenced");
    assert!(first["since"].is_string(), "{first}");
    assert_eq!(silence(true).await, Some(first));
    assert_eq!(silence(false).await, None);
    assert_eq!(silence(false).await, None);

    session.assert_typed_only(&[PAUSE]).await;
    let changes: Vec<Value> = requests(&session.desk.board)
        .into_iter()
        .filter(|event| event["event"] == "silence_changed")
        .collect();
    assert_eq!(
        changes,
        ["silenced", "ended"].map(|outcome| json!({
            "event": "silence_changed",
            "session": "s",
            "from": "a page",
            "outcome": outcome,
        }))
    );
}

#[tokio::test]
async fn the_session_controls_say_why_a_session_cannot_be_paused_and_write_nothing() {
    let desk = Desk::new();
    let items = json!({});
    let boards = [
        ("ended", board_with(&items)),
        ("launched", linked("launched", &items)),
        ("silent", linked_without_the_flag("silent", &items)),
        ("unlinked", board_with(&items)),
    ];
    for (sid, board) in &boards {
        desk.board.write_board(sid, board);
    }
    let _lifelines = ["launched", "silent", "unlinked"].map(|sid| desk.live(sid));

    let reply = desk.board.get("/api/session-controls").await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({"sessions": {
            "ended": {
                "pausable": false,
                "why": "not_live",
                "resumable": false,
                "whyNotResumable": "no_record",
                "locations": [],
            },
            "launched": {"pausable": true},
            "silent": {"pausable": false, "why": "takes_no_messages"},
            "unlinked": {"pausable": false, "why": "not_launched"},
        }})
    );
    for (sid, board) in &boards {
        assert_eq!(&desk.board.read_board(sid), board, "{sid}");
    }
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_body_with_a_word_for_the_session_or_without_its_flag_is_refused() {
    let desk = Desk::new();
    let host = desk.host("work", Manner::Takes);
    let mut board = at_work(linked("work", &json!({})), "working", "prompt");
    board["session"]["tag"] = json!("teal");
    desk.board.write_board("s", &board);
    let _live = desk.live("s");
    for (path, body) in [
        (
            "/api/sessions/s/pause",
            json!({"force": true, "text": "and stop"}),
        ),
        ("/api/sessions/s/pause", json!({"force": "now"})),
        ("/api/sessions/s/pause", json!({})),
        ("/api/sessions/s/resume", json!({"text": "go on"})),
        ("/api/pauses", json!({"force": false, "text": "and stop"})),
        ("/api/pauses", json!({})),
        ("/api/pauses", json!({"force": "now", "tag": "teal"})),
        ("/api/pauses", json!({"tag": "teal"})),
        ("/api/pauses", json!({"force": false, "tag": "red"})),
        ("/api/pauses", json!({"force": false, "tag": null})),
        ("/api/pauses", json!({"force": false, "tag": ["teal"]})),
        (
            "/api/pauses",
            json!({"force": false, "tag": "teal", "text": "and stop"}),
        ),
        (
            "/api/sessions/s/silenced",
            json!({"silenced": true, "text": "hush"}),
        ),
        ("/api/sessions/s/silenced", json!({"silenced": "yes"})),
    ] {
        let reply = desk.board.post(path, &body).await;

        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{path} {body}");
        assert!(reply.json().get("kind").is_none(), "{path} {body}");
    }
    let unknown = desk
        .board
        .post("/api/sessions/unknown/pause", &json!({"force": false}))
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(desk.board.read_board("s"), board);
    assert_eq!(host.typed(), Vec::<String>::new());
    assert_eq!(desk.board.events(), Vec::<Value>::new());
}
