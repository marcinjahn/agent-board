//! What becomes of the board of a session whose resumed start registers, and what is typed into it
//! then. The program of the stand-in session host is the test itself, so a registration with the
//! test's process id comes from under it.

use std::sync::Mutex;
use std::time::Instant;

use board_core::{pause, paused_and_silenced, time};
use board_session_host::Size;
use board_session_host::protocol::{
    self, Hello, Message, Role, SessionInfo, SessionKind, SessionLocation,
};
use board_session_host::socket_dir::SessionName;
use jiff::{SignedDuration, Timestamp};
use tokio::net::{UnixListener, UnixStream};

use super::*;
use crate::common::{capture_logs, logged};

/// The id a resumed start registers under when it does not keep its own.
const OTHER: &str = "8b1f4c07-2a6d-4e35-b9c8-5d70e3a1f264";
const SWEEP: Duration = Duration::from_millis(20);
/// How long a test waits to see that nothing is typed: many sweeps.
const QUIET: Duration = Duration::from_millis(300);
/// Longer than any test runs.
const LONG: Duration = Duration::from_secs(60);

/// A session host that takes deliveries.
struct Typing {
    typed: Arc<Mutex<Vec<String>>>,
    host: Listed,
}

impl Typing {
    fn typed(&self) -> Vec<String> {
        self.typed.lock().expect("what was typed").clone()
    }

    async fn assert_nothing_typed(&self, case: &str) {
        tokio::time::sleep(QUIET).await;
        assert_eq!(self.typed(), Vec::<String>::new(), "{case}");
    }

    /// The mark of the resume message, which is all that is typed.
    async fn mark_of_the_only_resume_message(&self, case: &str) -> String {
        for _ in 0..500 {
            if !self.typed().is_empty() {
                break;
            }
            tokio::time::sleep(POLL).await;
        }
        tokio::time::sleep(QUIET).await;
        let typed = self.typed();
        assert_eq!(typed.len(), 1, "{case}: {typed:?}");
        typed[0]
            .strip_prefix(pause::RESUME_MESSAGE)
            .unwrap_or_else(|| panic!("{case}: {typed:?}"))
            .trim()
            .to_owned()
    }
}

async fn answer(mut stream: UnixStream, info: SessionInfo, typed: Arc<Mutex<Vec<String>>>) {
    let hello = Hello::new(Role::SessionHost);
    if protocol::accept(&mut stream, &hello).await.is_err()
        || protocol::write_message(&mut stream, &Message::SessionInfo(info))
            .await
            .is_err()
    {
        return;
    }
    while let Ok(Some(message)) = protocol::read_message(&mut stream).await {
        match message {
            Message::Deliver { text } => typed.lock().expect("what was typed").push(text),
            Message::ConfirmHandled => {
                let confirmed = protocol::write_message(&mut stream, &Message::Handled).await;
                if confirmed.is_err() {
                    return;
                }
            }
            _ => {}
        }
    }
}

/// How the pause of a session stands when its program ends.
#[derive(Debug, Clone, Copy)]
enum Paused {
    NeverTyped,
    Typed,
    /// Its message was held by a question in the terminal.
    HeldByAQuestion,
}

impl Bench {
    /// A bench whose server looks for something to type all the time, and lets a start that does
    /// not get on go after `unwatched`.
    fn sweeping(unwatched: Duration) -> Self {
        Self::sweeping_every(SWEEP, unwatched)
    }

    fn sweeping_every(interval: Duration, unwatched: Duration) -> Self {
        let Self { mut desk, started } = Self::waiting(unwatched);
        desk.board = desk.board.sweeping_every(interval);
        drop(desk.board.app.spawn_background());
        let bench = Self { desk, started };
        bench.write_ended(SID, "host");
        bench.write_conversation(SID);
        bench
    }

    /// Serves the session host `name`, which reports the processes `pids` of itself and the id of a
    /// resumed start as `tells` says.
    fn serve_typing_as(&self, name: &SessionName, pids: Vec<u32>, tells: Tells) -> Typing {
        let directory = self.desk.sockets();
        directory.ensure().expect("a control-socket directory");
        let listener = UnixListener::bind(directory.socket_path(name)).expect("a control socket");
        let info = SessionInfo {
            name: name.to_string(),
            kind: SessionKind::Claude,
            location: SessionLocation::Host,
            directory: "/work".to_owned(),
            program_pid: std::process::id(),
            session_host_pids: pids,
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: true,
            resumed_start: None,
        };
        let told = self.told(tells);
        let typed = Arc::<Mutex<Vec<String>>>::default();
        let answered = Arc::<AtomicUsize>::default();
        let serving = tokio::spawn({
            let (typed, answered) = (Arc::clone(&typed), Arc::clone(&answered));
            async move {
                while let Ok((stream, _)) = listener.accept().await {
                    answered.fetch_add(1, Ordering::SeqCst);
                    let info = SessionInfo {
                        resumed_start: told(),
                        ..info.clone()
                    };
                    tokio::spawn(answer(stream, info, Arc::clone(&typed)));
                }
            }
        });
        Typing {
            typed,
            host: Listed { serving, answered },
        }
    }

    /// Serves the session host of the next start.
    fn serve_typing(&self) -> Typing {
        self.serve_typing_as(&self.desk.name(), vec![4240, 1], Tells::ItsOwn)
    }

    async fn start_again(&self) {
        let reply = self.resume(SID, &json!({})).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    }

    /// The hook of the program registers it as the session `sid`.
    async fn register(&self, sid: &str) {
        self.register_saying(sid, false).await;
    }

    /// The hook reports the session `sid` again, as the server asked for it.
    async fn register_again(&self, sid: &str) {
        self.register_saying(sid, true).await;
    }

    async fn register_saying(&self, sid: &str, again: bool) {
        let path = format!("/api/sessions/{sid}/registration");
        let body = json!({
            "hostPid": std::process::id(),
            "cwd": self.desk.directory(),
            "again": again,
        });
        let reply = self.desk.board.post(&path, &body).await;
        assert_eq!(reply.json(), json!({"controllable": true}), "{sid}");
    }

    /// The session `sid`, which runs in session host `name`, reports `event`.
    async fn report(&self, sid: &str, name: &str, event: &str, at: Timestamp, more: Value) {
        let mut body = more;
        body["name"] = json!(name);
        body["event"] = json!(event);
        body["at"] = json!(time::format_millis(at));
        let path = format!("/api/sessions/{sid}/events");
        let reply = self.desk.board.post(&path, &body).await;
        assert_eq!(reply.json()["result"], "taken", "{body}");
    }

    /// Has the session paused and its program ended, the pause standing as `paused` says.
    async fn pause_and_end(&self, paused: Paused) {
        let long_ago = time::parse("2025-12-15T07:00:00.000Z").expect("a time");
        match paused {
            Paused::NeverTyped | Paused::Typed => self.desk.board.change_board(SID, |board| {
                assert!(pause::press(board, SID, false, long_ago).changed);
                if matches!(paused, Paused::Typed) {
                    let mark = "[[board:s-1]]";
                    let taken = pause::take_message(board, SID, mark, false, long_ago);
                    assert!(taken.value.is_some());
                }
            }),
            Paused::HeldByAQuestion => {
                let mut link = self.link(EARLIER_NAME, "host");
                link["takesDeliveries"] = json!(true);
                link["programPid"] = json!(std::process::id());
                self.write_linked(SID, &link);
                let name = earlier_name();
                let earlier = self.serve_typing_as(&name, vec![4239, 1], Tells::Nothing);
                let lifeline = self.live(SID);
                let question = json!({"tool": "AskUserQuestion", "callId": "c1"});
                self.report(SID, EARLIER_NAME, "PreToolUse", Timestamp::now(), question)
                    .await;
                let path = format!("/api/sessions/{SID}/pause");
                let reply = self.desk.board.post(&path, &json!({"force": false})).await;
                assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
                earlier.assert_nothing_typed("held").await;
                self.end_host_named(&name, earlier.host).await;
                drop(lifeline);
            }
        }
        self.session_once("paused", |session| session["pause"]["state"] == "paused")
            .await;
    }

    /// The ids of the sessions on the board, and where the others went.
    async fn sessions_and_moves(&self) -> (Vec<String>, Value) {
        let board = self.desk.board.get("/api/board").await.json();
        let ids = board["sessions"]
            .as_array()
            .expect("the sessions")
            .iter()
            .map(|session| session["id"].as_str().expect("an id").to_owned())
            .collect();
        (ids, board["moved"].clone())
    }

    /// The session that `host` runs as `sid` got no board but its own, and `SID` is paused still.
    async fn assert_as_started_by_hand(&self, host: &Typing, sid: &str, case: &str) {
        host.assert_nothing_typed(case).await;
        let (mut sessions, moved) = self.sessions_and_moves().await;
        sessions.sort();
        let expected = if sid == SID {
            vec![SID]
        } else {
            vec![SID, OTHER]
        };
        assert_eq!(sessions, expected, "{case}");
        assert_eq!(moved, json!({}), "{case}");
        assert_eq!(self.session().await["pause"]["state"], "paused", "{case}");
    }

    async fn shown(&self, sid: &str) -> Value {
        self.desk
            .board
            .get(&format!("/api/sessions/{sid}"))
            .await
            .json()
    }
}

/// The stored board without what a registration writes to it.
fn kept_part(mut board: Value) -> Value {
    let fields = board.as_object_mut().expect("a board");
    fields.remove("seq");
    fields.remove("link");
    let session = board["session"].as_object_mut().expect("a session");
    session.remove("updatedAt");
    session.remove("pause");
    board
}

#[tokio::test]
async fn a_session_started_again_keeps_its_whole_board_under_the_id_it_registers_with() {
    for sid in [SID, OTHER] {
        let bench = Bench::sweeping(LONG);
        let mut full = bench.desk.board.read_board(SID);
        full["session"]["initiativeDir"] = json!("/work/initiatives/sample");
        full["session"]["views"] = json!(["deployments"]);
        full["items"] = json!({
            "pick": {
                "kind": "decision", "status": "open", "title": "Which one?", "seq": 1,
            },
            "result": {
                "kind": "report", "status": "open", "title": "Done", "body": "All of it.",
                "seq": 1,
            },
        });
        bench.desk.board.write_board(SID, &full);
        bench.desk.board.change_board(SID, |board| {
            let silenced =
                paused_and_silenced::set_silenced(board, SID, true, Timestamp::UNIX_EPOCH);
            assert!(silenced.changed);
        });
        bench.pause_and_end(Paused::Typed).await;
        let before = bench.desk.board.read_board(SID);
        let host = bench.serve_typing();
        bench.start_again().await;

        bench.register(sid).await;

        let (sessions, moved) = bench.sessions_and_moves().await;
        assert_eq!(sessions, [sid]);
        let expected = if sid == SID {
            json!({})
        } else {
            json!({SID: sid})
        };
        assert_eq!(moved, expected);
        let after = bench.desk.board.read_board(sid);
        assert_eq!(kept_part(after.clone()), kept_part(before));
        assert_eq!(after["link"]["name"], bench.desk.name().as_str());
        assert!(after["session"]["pause"].is_object(), "{after}");
        assert!(bench.shown(sid).await["resuming"].is_object());

        let _lifeline = bench.live(sid);
        host.mark_of_the_only_resume_message(sid).await;
        let shown = bench.shown(sid).await;
        assert_eq!(shown["live"], true);
        assert_eq!(shown.get("resuming"), None);
        assert_eq!(shown.get("resumeFailed"), None);
    }
}

#[tokio::test]
async fn a_repeated_report_of_a_registered_resumed_start_changes_nothing() {
    for sid in [SID, OTHER] {
        let bench = Bench::sweeping(LONG);
        bench.pause_and_end(Paused::Typed).await;
        let host = bench.serve_typing();
        bench.start_again().await;
        bench.register(sid).await;
        let stored = bench.desk.board.read_board(sid);
        let on_board = bench.sessions_and_moves().await;

        bench.register_again(sid).await;

        assert_eq!(bench.desk.board.read_board(sid), stored, "{sid}");
        assert_eq!(bench.sessions_and_moves().await, on_board, "{sid}");
        let lifeline = bench.live(sid);
        host.mark_of_the_only_resume_message(sid).await;
        // The start is over once the session was seen live, and only another one would show again
        // when it is not.
        assert_eq!(bench.shown(sid).await["live"], true);

        bench.register_again(sid).await;
        drop(lifeline);

        let shown = bench.shown(sid).await;
        assert_eq!(shown["live"], false, "{shown}");
        assert_eq!(shown.get("resuming"), None, "{shown}");
        host.mark_of_the_only_resume_message(sid).await;
        let resumed = bench.desk.board.events();
        let resumed = resumed
            .iter()
            .filter(|entry| entry["event"] == "registration")
            .map(|entry| entry["outcome"].as_str().expect("an outcome"));
        assert_eq!(resumed.collect::<Vec<_>>(), ["linked"; 3], "{sid}");
    }
}

/// The first report of the start was lost, so only the repeated one tells of the new id.
#[tokio::test]
async fn the_board_a_resumed_start_goes_on_with_does_not_hold_back_its_repeated_report() {
    let bench = Bench::sweeping(LONG);
    let _host = bench.serve_typing();
    bench.start_again().await;
    let mut link = bench.link(bench.desk.name().as_str(), "host");
    link["programPid"] = json!(std::process::id());
    bench.write_linked(SID, &link);

    bench.register_again(OTHER).await;

    let (sessions, moved) = bench.sessions_and_moves().await;
    assert_eq!(sessions, [OTHER]);
    assert_eq!(moved, json!({SID: OTHER}));
}

#[tokio::test]
async fn a_session_is_resuming_until_it_has_registered_and_is_live() {
    let bench = Bench::sweeping(LONG);
    let host = bench.serve_typing().host;
    bench.start_again().await;

    let asked = host.answered.load(Ordering::SeqCst);
    let session = bench
        .session_once("asked for several times", |_| {
            host.answered.load(Ordering::SeqCst) > asked + 5
        })
        .await;
    assert_eq!(session["resuming"]["name"], bench.desk.name().as_str());

    bench.register(SID).await;
    let lifeline = bench.live(SID);
    assert_eq!(bench.session().await.get("resuming"), None);
    drop(lifeline);

    let session = bench.session().await;
    assert_eq!(session.get("resuming"), None);
    assert_eq!(session.get("resumeFailed"), None);
}

#[tokio::test]
async fn a_session_that_had_merely_ended_is_typed_nothing_when_it_is_started_again() {
    let bench = Bench::sweeping(LONG);
    let host = bench.serve_typing();
    bench.start_again().await;
    bench.register(SID).await;

    let _lifeline = bench.live(SID);

    host.assert_nothing_typed("live").await;
    let shown = bench.shown(SID).await;
    assert_eq!(shown["live"], true);
    assert_eq!(shown.get("pause"), None);
}

#[tokio::test]
async fn a_paused_session_is_told_once_to_carry_on_when_its_resumed_start_is_live() {
    for paused in [Paused::NeverTyped, Paused::Typed, Paused::HeldByAQuestion] {
        let case = format!("{paused:?}");
        let bench = Bench::sweeping(LONG);
        bench.pause_and_end(paused).await;
        let host = bench.serve_typing();
        bench.start_again().await;
        host.assert_nothing_typed(&case).await;

        // The hook begins, then registers, then reports its event with the time it began at.
        let began = Timestamp::now();
        bench.register(SID).await;
        let name = bench.desk.name();
        let start = json!({"source": "resume"});
        bench
            .report(SID, name.as_str(), "SessionStart", began, start)
            .await;
        // Many passes run before the lifeline is held.
        host.assert_nothing_typed(&case).await;

        let _lifeline = bench.live(SID);
        let mark = host.mark_of_the_only_resume_message(&case).await;
        assert_eq!(bench.shown(SID).await["pause"]["state"], "resuming");

        let marks = json!({"marks": [mark]});
        bench
            .report(
                SID,
                name.as_str(),
                "UserPromptSubmit",
                Timestamp::now(),
                marks,
            )
            .await;

        assert_eq!(bench.shown(SID).await.get("pause"), None, "{case}");
        assert_eq!(host.typed().len(), 1, "{case}");
    }
}

#[tokio::test]
async fn a_resume_message_waits_for_a_permission_dialog_and_for_a_plan_of_a_resumed_start() {
    for (opened_by, closed_by, tool) in [
        ("PermissionRequest", "PostToolBatch", "Bash"),
        ("PreToolUse", "PostToolUse", "ExitPlanMode"),
    ] {
        let bench = Bench::sweeping(LONG);
        bench.pause_and_end(Paused::Typed).await;
        let host = bench.serve_typing();
        bench.start_again().await;
        let began = Timestamp::now();
        bench.register(SID).await;
        let name = bench.desk.name();
        let after = |millis| began + SignedDuration::from_millis(millis);
        let start = json!({"source": "resume"});
        bench
            .report(SID, name.as_str(), "SessionStart", began, start)
            .await;
        let call = json!({"tool": tool, "callId": "d1"});
        bench
            .report(SID, name.as_str(), opened_by, after(1), call.clone())
            .await;

        let _lifeline = bench.live(SID);

        host.assert_nothing_typed(tool).await;
        let pause = bench.shown(SID).await["pause"].clone();
        assert_eq!(pause["held"], true, "{pause}");
        assert_eq!(pause["heldBy"], "dialog", "{pause}");

        let end = if closed_by == "PostToolBatch" {
            json!({"batch": [call]})
        } else {
            call
        };
        bench
            .report(SID, name.as_str(), closed_by, after(2), end)
            .await;

        host.mark_of_the_only_resume_message(tool).await;
    }
}

#[tokio::test]
async fn a_dialog_the_earlier_program_left_open_holds_a_resume_message_until_the_new_one_starts() {
    for sid in [SID, OTHER] {
        let bench = Bench::sweeping(LONG);
        bench.pause_and_end(Paused::Typed).await;
        let opened = Timestamp::now() - SignedDuration::from_secs(1);
        let call = json!({"tool": "Bash"});
        bench
            .report(SID, EARLIER_NAME, "PermissionRequest", opened, call)
            .await;
        let host = bench.serve_typing();
        bench.start_again().await;
        let began = Timestamp::now();
        bench.register(sid).await;
        let _lifeline = bench.live(sid);
        host.assert_nothing_typed(sid).await;
        assert_eq!(bench.shown(sid).await["pause"]["heldBy"], "dialog");

        let name = bench.desk.name();
        let start = json!({"source": "resume"});
        bench
            .report(sid, name.as_str(), "SessionStart", began, start)
            .await;

        host.mark_of_the_only_resume_message(sid).await;
    }
}

#[tokio::test]
async fn the_resume_message_waits_for_no_sweep_once_the_session_is_live() {
    let bench = Bench::sweeping_every(LONG, LONG);
    bench.desk.board.change_board(SID, |board| {
        assert!(pause::press(board, SID, false, Timestamp::UNIX_EPOCH).changed);
        assert!(pause::program_ended(board, SID, Timestamp::UNIX_EPOCH).changed);
    });
    let host = bench.serve_typing();
    bench.start_again().await;
    let began = Timestamp::now();
    bench.register(SID).await;
    let name = bench.desk.name();
    let start = json!({"source": "resume"});
    bench
        .report(SID, name.as_str(), "SessionStart", began, start)
        .await;

    let _lifeline = bench.live(SID);

    host.mark_of_the_only_resume_message("live").await;
}

#[tokio::test]
async fn a_program_that_dies_between_its_registration_and_its_lifeline_leaves_the_session_paused() {
    let bench = Bench::sweeping(LONG);
    bench.pause_and_end(Paused::Typed).await;
    let Typing { typed, host } = bench.serve_typing();
    bench.start_again().await;
    bench.register(SID).await;

    bench.end_host(host).await;

    let session = bench
        .session_once("paused again", |session| {
            session.get("resuming").is_none() && session["pause"]["state"] == "paused"
        })
        .await;
    assert_eq!(session.get("resumeFailed"), None);
    let _lifeline = bench.live(SID);
    tokio::time::sleep(QUIET).await;
    assert_eq!(*typed.lock().expect("what was typed"), Vec::<String>::new());
}

/// How long a start that does not get on is watched where no session host can be asked.
const UNWATCHED: Duration = Duration::from_millis(50);

impl Bench {
    /// Registers the paused session `SID`, which was started again, and returns once its start was
    /// looked at many times after `UNWATCHED`, the session being neither live nor let go.
    async fn register_and_wait_past_unwatched(&self, host: &Typing) {
        self.register(SID).await;
        let registered = Instant::now();
        let pause = self.stored_pause();
        assert!(pause.is_object(), "{pause}");
        let answered = &host.host.answered;
        let asked = answered.load(Ordering::SeqCst);
        let session = self
            .session_once("asked for long after", |_| {
                registered.elapsed() > UNWATCHED * 4
                    && answered.load(Ordering::SeqCst) > asked + 20
            })
            .await;
        assert_eq!(session["live"], false, "{session}");
        assert_eq!(session["resuming"]["name"], self.desk.name().as_str());
        assert_eq!(self.stored_pause(), pause);
        assert_eq!(host.typed(), Vec::<String>::new());
    }

    fn stored_pause(&self) -> Value {
        self.desk.board.read_board(SID)["session"]["pause"].clone()
    }
}

#[tokio::test]
async fn a_registered_start_is_held_for_as_long_as_its_program_runs() {
    let bench = Bench::sweeping(UNWATCHED);
    bench.pause_and_end(Paused::Typed).await;
    let host = bench.serve_typing();
    bench.start_again().await;

    bench.register_and_wait_past_unwatched(&host).await;

    let second = bench.resume(SID, &json!({})).await;
    assert_refused(
        &second,
        "resuming",
        "this session is being resumed already",
    );
    assert_eq!(bench.starts().len(), 1);

    bench.end_host(host.host).await;

    bench
        .session_once("paused again", |session| {
            session.get("resuming").is_none() && session["pause"]["state"] == "paused"
        })
        .await;
}

#[tokio::test]
async fn a_registered_start_that_is_live_only_after_long_is_told_once_to_carry_on() {
    let bench = Bench::sweeping(UNWATCHED);
    bench.pause_and_end(Paused::Typed).await;
    let host = bench.serve_typing();
    bench.start_again().await;
    bench.register_and_wait_past_unwatched(&host).await;

    let _lifeline = bench.live(SID);

    host.mark_of_the_only_resume_message("live after long")
        .await;
    assert_eq!(bench.shown(SID).await.get("resuming"), None);
}

/// As after `/clear`, where the program goes on without its first id ever being live.
#[tokio::test]
async fn the_board_a_registered_start_went_on_from_under_another_id_is_not_resuming() {
    let bench = Bench::sweeping(LONG);
    let host = bench.serve_typing();
    bench.start_again().await;
    bench.register(SID).await;
    assert!(bench.session().await["resuming"].is_object());

    bench.register(OTHER).await;

    let left = bench
        .session_once("let go", |session| session.get("resuming").is_none())
        .await;
    assert_eq!(left["live"], false, "{left}");
    assert_eq!(left.get("resumeFailed"), None, "{left}");
    assert!(!host.host.serving.is_finished(), "its program runs on");
    let other = bench.desk.board.read_board(OTHER);
    assert_eq!(other["link"]["name"], bench.desk.name().as_str());
}

#[tokio::test]
async fn a_start_that_failed_as_it_did_not_register_is_the_sessions_when_it_does() {
    for sid in [SID, OTHER] {
        let bench = Bench::sweeping(Duration::from_secs(1));
        bench.pause_and_end(Paused::Typed).await;
        let host = bench.serve_typing_as(&bench.desk.name(), Vec::new(), Tells::ItsOwn);
        bench.start_again().await;
        assert_eq!(bench.failure().await, failed("it did not register"));

        bench.register(sid).await;
        let _lifeline = bench.live(sid);

        assert_eq!(bench.sessions_and_moves().await.0, [sid]);
        assert_eq!(bench.shown(sid).await.get("resumeFailed"), None);
        host.mark_of_the_only_resume_message(sid).await;
    }
}

#[tokio::test]
async fn a_session_may_register_before_its_start_is_answered() {
    let bench = Bench::sweeping(LONG);
    bench.pause_and_end(Paused::Typed).await;
    let host = bench.serve_typing();

    let register = async {
        while bench.starts().is_empty() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        bench.register(OTHER).await;
        bench.live(OTHER)
    };
    let ((), _lifeline) = tokio::join!(bench.start_again(), register);

    host.mark_of_the_only_resume_message("registered early")
        .await;
    assert_eq!(bench.sessions_and_moves().await.0, [OTHER]);
    let shown = bench.shown(OTHER).await;
    assert_eq!(shown.get("resuming"), None);
    assert_eq!(shown.get("resumeFailed"), None);
}

#[tokio::test]
async fn a_board_the_new_id_has_already_is_not_overwritten() {
    capture_logs();
    let bench = Bench::sweeping(LONG);
    bench.pause_and_end(Paused::Typed).await;
    bench.write_ended(OTHER, "host");
    let (paused, own) = (
        bench.desk.board.read_board(SID),
        kept_part(bench.desk.board.read_board(OTHER)),
    );
    let host = bench.serve_typing();
    bench.start_again().await;

    bench.register(OTHER).await;
    let _lifeline = bench.live(OTHER);

    host.assert_nothing_typed("two boards").await;
    assert_eq!(bench.desk.board.read_board(SID), paused);
    assert_eq!(kept_part(bench.desk.board.read_board(OTHER)), own);
    assert_eq!(bench.session().await.get("resuming"), None);
    let warning = format!("session {SID} was started again and registered as {OTHER}");
    assert!(logged().contains(&warning), "{}", logged());
}

#[tokio::test]
async fn a_session_started_by_hand_stays_paused_and_takes_no_other_board() {
    for sid in [SID, OTHER] {
        let bench = Bench::sweeping(LONG);
        bench.pause_and_end(Paused::Typed).await;
        let name = "by-hand".parse().expect("a session name");
        let host = bench.serve_typing_as(&name, vec![4240, 1], Tells::Nothing);

        bench.register(sid).await;
        let _lifeline = bench.live(sid);

        bench.assert_as_started_by_hand(&host, sid, sid).await;
    }
}

#[tokio::test]
async fn a_session_started_by_hand_under_the_name_of_a_resumed_start_is_not_taken_for_it() {
    for tells in [Tells::Nothing, Tells::Another] {
        for under_way in [false, true] {
            for sid in [SID, OTHER] {
                let case = format!("tells {tells:?}, under way {under_way}, as {sid}");
                let (unwatched, pids) = if under_way {
                    (LONG, vec![4240, 1])
                } else {
                    (Duration::from_millis(50), Vec::new())
                };
                let bench = Bench::sweeping(unwatched);
                bench.pause_and_end(Paused::Typed).await;
                let host = bench.serve_typing_as(&bench.desk.name(), pids, tells);
                bench.start_again().await;
                if !under_way {
                    assert_eq!(bench.failure().await, failed("it did not register"));
                }

                bench.register(sid).await;
                let _lifeline = bench.live(sid);

                bench.assert_as_started_by_hand(&host, sid, &case).await;
            }
        }
    }
}

/// A launcher that does not know the option of the id gives it to the program, which ends at once.
#[tokio::test]
async fn a_resumed_start_whose_program_refuses_its_options_fails_and_leaves_the_session_paused() {
    let bench = Bench::sweeping(LONG);
    bench.pause_and_end(Paused::Typed).await;
    let output = b"error: unknown option '--resumed-start'\n";
    let report = ErrorReport::ended(&bench.desk.name(), 1, output);
    let end_at_once = async {
        while bench.starts().is_empty() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let sockets = bench.desk.sockets();
        sockets.ensure().expect("a control-socket directory");
        error_file::write(&sockets, &report).expect("a report");
    };
    let body = json!({});

    let (reply, ()) = tokio::join!(bench.resume(SID, &body), end_at_once);

    assert_ne!(reply.status, StatusCode::OK, "{}", reply.text());
    let reason = "the session ended at once with exit status 1; \
        its last line was \"error: unknown option '--resumed-start'\"";
    assert_eq!(bench.failure().await, failed(reason));
    assert_eq!(bench.session().await["pause"]["state"], "paused");
    assert_eq!(bench.sessions_and_moves().await.0, [SID]);
}

#[tokio::test]
async fn a_resumed_start_whose_session_host_tells_no_id_ends_without_its_session() {
    let bench = Bench::sweeping(Duration::from_millis(50));
    bench.pause_and_end(Paused::Typed).await;
    let host = bench.serve_typing_as(&bench.desk.name(), vec![4240, 1], Tells::Nothing);
    bench.start_again().await;

    assert_eq!(bench.failure().await, failed("it did not register"));
    bench.register(SID).await;
    let _lifeline = bench.live(SID);

    bench.assert_as_started_by_hand(&host, SID, "no id").await;
    let shown = bench.shown(SID).await;
    assert_eq!(shown["live"], true);
    assert_eq!(shown.get("resuming"), None);
    assert_eq!(shown.get("resumeFailed"), None);
}
