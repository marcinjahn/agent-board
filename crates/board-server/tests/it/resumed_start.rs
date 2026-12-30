//! Starting an ended session again from the page, with stand-ins for the user manager,
//! `systemd-run` and the session host.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::{Method, Request, StatusCode};
use board_core::config::Config;
use board_desktop::terminal::shell_quote;
use board_server::{RegistrationWaits, StartTimings};
use board_session_host::error_file::{self, ErrorReport};
use board_session_host::socket_dir::SessionName;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::callers_record::{Host, bearer, pair};
use crate::common::{Reply, capture_logs, logged};
use crate::start_session::{Desk, LAUNCHER, serve_listings, timings};

mod registering;
mod running;

pub(crate) const SID: &str = "3f0c6a52-7d1e-4b88-9a41-c2d95e6b7f10";
/// The name of the session host the session ran in.
const EARLIER_NAME: &str = "earlier";
const POLL: Duration = Duration::from_millis(10);

/// A desk with a record of the terminal command of every session that was started.
pub(crate) struct Bench {
    pub(crate) desk: Desk,
    started: PathBuf,
}

/// A stand-in session host, and how often it told of itself.
struct Listed {
    serving: JoinHandle<()>,
    answered: Arc<AtomicUsize>,
}

/// Which id of a resumed start a stand-in session host tells.
#[derive(Debug, Clone, Copy)]
enum Tells {
    /// The one its launcher was given by the latest start since it is served.
    ItsOwn,
    /// One that no start has.
    Another,
    /// None, as that of a session started by hand or of an older program.
    Nothing,
}

fn earlier_name() -> SessionName {
    EARLIER_NAME.parse().expect("a session name")
}

fn terminal_commands(started: &Path) -> Vec<String> {
    let text = fs::read_to_string(started).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

/// The id of the resumed start in a terminal command.
fn resumed_start_in(command: &str) -> Option<String> {
    let mut words = command.split(' ').map(|word| word.trim_matches('\''));
    words.find(|word| *word == "--resumed-start")?;
    words.next().map(str::to_owned)
}

impl Bench {
    fn new() -> Self {
        Self::waiting(Duration::from_millis(50))
    }

    /// A bench whose server takes `home` for the home directory.
    fn with_home(home: &Path) -> Self {
        let bench = Self::configured(Duration::from_millis(50), |config| {
            config.start.home = Some(home.to_owned());
        });
        bench.write_ended(SID, "host");
        bench.write_conversation(SID);
        bench
    }

    /// A bench whose server lets a start that does not get on go after `unwatched`.
    fn waiting(unwatched: Duration) -> Self {
        Self::configured(unwatched, |_| {})
    }

    fn configured(unwatched: Duration, adjust: impl FnOnce(&mut Config)) -> Self {
        let waits = RegistrationWaits {
            ask_every: Duration::from_millis(10),
            unwatched,
        };
        let timings = StartTimings {
            registration: waits,
            ..timings(Duration::from_secs(5))
        };
        let desk = Desk::configured(timings, Some(LAUNCHER), adjust);
        let started = desk.runtime.path().join("started");
        let bench = Self { desk, started };
        bench.starts_work();
        bench
    }

    /// A bench with the session `SID`, which ran in `location` and can be started again.
    pub(crate) fn with_ended(location: &str) -> Self {
        let bench = Self::new();
        bench.write_ended(SID, location);
        bench.write_conversation(SID);
        bench
    }

    fn starts_work(&self) {
        let started = shell_quote(&self.started.to_string_lossy());
        self.desk.systemd_run(&format!(
            "for command; do :; done\nprintf '%s\\n' \"$command\" >> {started}"
        ));
    }

    fn starts_fail(&self) {
        self.desk.systemd_run("echo 'no such unit' >&2\nexit 1");
    }

    fn write_ended(&self, sid: &str, location: &str) {
        let link = self.link(EARLIER_NAME, location);
        self.write_linked(sid, &link);
    }

    fn link(&self, name: &str, location: &str) -> Value {
        json!({
            "name": name,
            "programPid": 1,
            "location": location,
            "cwd": self.desk.directory(),
        })
    }

    fn write_linked(&self, sid: &str, link: &Value) {
        let mut board = json!({
            "version": 1,
            "seq": 1,
            "session": {"title": "Work", "archived": false},
            "items": {},
            "deliveries": {},
        });
        if !link.is_null() {
            board["link"] = link.clone();
        }
        self.desk.board.write_board(sid, &board);
    }

    fn conversation(&self, sid: &str) -> PathBuf {
        self.desk
            .board
            .path("projects")
            .join("-work-app")
            .join(format!("{sid}.jsonl"))
    }

    fn write_conversation(&self, sid: &str) {
        let path = self.conversation(sid);
        fs::create_dir_all(path.parent().expect("a project directory")).expect("the directory");
        let line = json!({"type": "custom-title", "customTitle": "Work", "sessionId": sid});
        fs::write(path, format!("{line}\n")).expect("a transcript");
    }

    /// Makes the session live for as long as the file is kept.
    fn live(&self, sid: &str) -> File {
        let lifelines = self.desk.board.path("lifelines");
        fs::create_dir_all(&lifelines).expect("the lifelines directory");
        let lifeline = File::create(lifelines.join(sid)).expect("a lifeline");
        lifeline.try_lock().expect("nothing else locks it");
        lifeline
    }

    /// Serves the session host of the next start, which reports the processes `pids` of itself.
    fn serve_host(&self, pids: Vec<u32>) -> Listed {
        let answered = Arc::new(AtomicUsize::new(0));
        let serving = serve_listings(
            &self.desk.sockets(),
            &self.desk.name(),
            pids,
            self.told(Tells::ItsOwn),
            Arc::clone(&answered),
        );
        Listed { serving, answered }
    }

    fn told(&self, tells: Tells) -> impl Fn() -> Option<String> + Send + Clone + 'static {
        let started = self.started.clone();
        let of_others = self.starts().len();
        move || match tells {
            Tells::ItsOwn => {
                resumed_start_in(terminal_commands(&started).get(of_others..)?.last()?)
            }
            Tells::Another => Some("0ddba11".to_owned()),
            Tells::Nothing => None,
        }
    }

    fn serve_identified_host(&self) -> Listed {
        self.serve_host(vec![4240, 1])
    }

    async fn end_host(&self, host: Listed) {
        self.end_host_named(&self.desk.name(), host).await;
    }

    async fn end_host_named(&self, name: &SessionName, host: Listed) {
        host.serving.abort();
        let _ = host.serving.await;
        fs::remove_file(self.desk.sockets().socket_path(name))
            .expect("the control socket goes away");
    }

    async fn resume(&self, sid: &str, body: &Value) -> Reply {
        let path = format!("/api/sessions/{sid}/resumed-start");
        self.desk.board.post_over_owners_channel(&path, body).await
    }

    async fn resume_with(&self, secret: &str) -> Reply {
        self.desk.board.send(self.resume_request(secret)).await
    }

    fn resume_request(&self, secret: &str) -> Request<Body> {
        self.desk
            .board
            .request(Method::POST, &format!("/api/sessions/{SID}/resumed-start"))
            .header(AUTHORIZATION, bearer(secret))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .expect("a request")
    }

    async fn end(&self) -> Reply {
        let path = format!("/api/sessions/{SID}/ending");
        self.desk
            .board
            .post_over_owners_channel(&path, &json!({}))
            .await
    }

    /// The terminal command of each start.
    pub(crate) fn starts(&self) -> Vec<String> {
        terminal_commands(&self.started)
    }

    fn assert_nothing_started(&self, case: &str) {
        assert_eq!(self.starts(), Vec::<String>::new(), "{case}");
        assert_eq!(self.desk.board.events(), Vec::<Value>::new(), "{case}");
    }

    async fn session(&self) -> Value {
        let board = self.desk.board.get("/api/board").await.json();
        board["sessions"]
            .as_array()
            .expect("the sessions")
            .iter()
            .find(|session| session["id"] == SID)
            .expect("the session is on the board")
            .clone()
    }

    /// The session's answer once it is as `is_so` asks.
    async fn session_once(&self, what: &str, is_so: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..500 {
            let session = self.session().await;
            if is_so(&session) {
                return session;
            }
            tokio::time::sleep(POLL).await;
        }
        panic!("the session is not {what}: {}", self.session().await);
    }

    async fn failure(&self) -> Value {
        let session = self
            .session_once("failed", |session| session.get("resumeFailed").is_some())
            .await;
        assert_eq!(session.get("resuming"), None);
        session["resumeFailed"].clone()
    }

    async fn controls(&self) -> Value {
        let reply = self.desk.board.get("/api/session-controls").await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        reply.json()["sessions"].clone()
    }

    /// Reads the titles in the background, and waits until the conversation of `sid` is found.
    async fn read_titles_until_resumable(self, sid: &str) -> Self {
        let Self { mut desk, started } = self;
        desk.board = desk.board.reading_titles_every(Duration::from_millis(20));
        drop(desk.board.app.spawn_background());
        let bench = Self { desk, started };
        for _ in 0..500 {
            if bench.controls().await[sid]["resumable"] == true {
                return bench;
            }
            tokio::time::sleep(POLL).await;
        }
        panic!("{sid} is not resumable: {}", bench.controls().await);
    }
}

fn assert_refused(reply: &Reply, kind: &str, message: &str) {
    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.text());
    assert_eq!(reply.json(), json!({"error": message, "kind": kind}));
}

fn failed(reason: &str) -> Value {
    json!({"reason": reason, "words": format!("Could not be resumed: {reason}")})
}

fn without_time(mut event: Value) -> Value {
    event.as_object_mut().expect("an event object").remove("at");
    event
}

#[tokio::test]
async fn a_session_that_cannot_be_started_again_is_refused_with_the_first_reason() {
    let bench = Bench::new();
    let gone = bench.desk.runtime.path().join("gone");
    let mut link_to_gone = bench.link(EARLIER_NAME, "cage");
    link_to_gone["cwd"] = json!(gone);
    bench.write_linked("live", &Value::Null);
    let _lifeline = bench.live("live");
    bench.write_linked("unlinked", &Value::Null);
    bench.write_linked("elsewhere", &link_to_gone);
    bench.write_ended("silent", "host");
    bench.write_ended("-hyphen", "host");
    bench.write_conversation("-hyphen");

    for (sid, body, kind, message) in [
        ("live", json!({}), "running", "this session is running"),
        (
            "unlinked",
            json!({}),
            "no_record",
            "the board has no record of where it ran",
        ),
        (
            "elsewhere",
            json!({"location": "host"}),
            "other_location",
            "its conversation can be opened only where it ran",
        ),
        (
            "elsewhere",
            json!({}),
            "directory_gone",
            "its directory is no longer there",
        ),
        (
            "silent",
            json!({}),
            "no_conversation",
            "its conversation is no longer on this PC",
        ),
        (
            "-hyphen",
            json!({}),
            "no_conversation",
            "its conversation is no longer on this PC",
        ),
    ] {
        let reply = bench.resume(sid, &body).await;

        assert_refused(&reply, kind, message);
        bench.assert_nothing_started(kind);
    }
    let unknown = bench.resume("unknown", &json!({})).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    bench.assert_nothing_started("unknown");
}

#[tokio::test]
async fn a_body_with_more_than_a_location_a_mode_and_a_window_is_refused() {
    let bench = Bench::with_ended("host");

    for body in [
        json!({"directory": bench.desk.directory()}),
        json!({"prompt": "hello"}),
        json!({"location": "host", "arguments": ["--continue"]}),
        json!({"mode": "auto"}),
        json!({"location": "host", "mode": "auto"}),
        json!({"location": "elsewhere"}),
        json!({"window": "no"}),
    ] {
        let reply = bench.resume(SID, &body).await;

        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
        bench.assert_nothing_started(&body.to_string());
    }
    assert_eq!(
        bench.resume(SID, &json!({"prompt": "hello"})).await.error(),
        "a resumed start takes a location, a mode and a window, not prompt"
    );
}

#[tokio::test]
async fn a_resumed_start_opens_a_window_as_the_request_or_else_the_setting_says() {
    for (open_window, body, opens) in [
        (false, json!({}), false),
        (true, json!({"window": false}), false),
        (true, json!({"location": "cage", "window": false}), false),
        (false, json!({"window": true}), true),
    ] {
        let bench = Bench::configured(Duration::from_millis(50), |config| {
            config.start.open_window = open_window;
        });
        bench.write_ended(SID, "host");
        bench.write_conversation(SID);
        let host = bench.serve_identified_host();

        let reply = bench.resume(SID, &body).await;
        host.serving.abort();

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let starts = bench.starts();
        assert_eq!(starts.len(), 1, "{starts:?}");
        let id = resumed_start_in(&starts[0]).expect("the id of the resumed start");
        assert_eq!(
            starts[0].starts_with(&shell_quote(LAUNCHER)),
            !opens,
            "{starts:?}"
        );
        assert_eq!(
            starts[0].contains(&format!("'--resumed-start' '{id}' '--no-terminal' '--'")),
            !opens,
            "{starts:?}"
        );
    }
}

#[tokio::test]
async fn the_launcher_resumes_the_conversation_in_the_directory_on_record() {
    let auto = vec!["--mode", "auto", "--mount-cwd", "--resume", SID];
    let plan = vec!["--mode", "plan", "--mount-cwd", "--resume", SID];
    let in_plan_mode = json!({"location": "cage", "mode": "plan"});
    for (ran_in, body, location, program_words) in [
        ("host", json!({}), "--host", vec!["--resume", SID]),
        ("host", json!({"location": "cage"}), "--cage", auto.clone()),
        ("host", in_plan_mode.clone(), "--cage", plan.clone()),
        ("cage", json!({}), "--cage", auto),
        ("cage", in_plan_mode, "--cage", plan),
    ] {
        let bench = Bench::with_ended(ran_in);
        let host = bench.serve_identified_host();
        let (name, directory) = (bench.desk.name(), bench.desk.directory());

        let reply = bench.resume(SID, &body).await;

        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        assert_eq!(reply.json(), json!({"name": name.as_str()}));
        let starts = bench.starts();
        assert_eq!(starts.len(), 1, "{starts:?}");
        let id = resumed_start_in(&starts[0]).expect("the id of the resumed start");
        let mut expected = vec![LAUNCHER, "launch", location, "--name", name.as_str()];
        expected.extend(["--cwd", directory.to_str().expect("a UTF-8 path")]);
        expected.extend(["--resumed-start", &id, "--"]);
        expected.extend(program_words);
        let quoted: Vec<String> = expected.into_iter().map(shell_quote).collect();
        let quoted = quoted.join(" ");
        assert!(starts[0].ends_with(&quoted), "{starts:?} without {quoted}");
        let answers = [bench.session().await, bench.desk.board.read_board(SID)];
        assert!(!json!(answers).to_string().contains(&id), "{answers:?}");
        host.serving.abort();
    }
}

#[tokio::test]
async fn a_resumed_start_is_one_event_and_no_recent_directory() {
    let bench = Bench::with_ended("cage");
    let host = bench.serve_identified_host();

    let reply = bench.resume(SID, &json!({"mode": "plan"})).await;
    host.serving.abort();

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    let events: Vec<Value> = bench
        .desk
        .board
        .events()
        .into_iter()
        .map(without_time)
        .collect();
    assert_eq!(
        events,
        [json!({
            "event": "session_resumed",
            "session": SID,
            "name": bench.desk.name().as_str(),
            "location": "cage",
            "mode": "plan",
            "from": "a page",
        })]
    );
    let signal = bench.desk.board.get("/api/start").await.json();
    assert_eq!(signal["recentDirectories"], json!([]));
}

#[tokio::test]
async fn a_paired_device_may_start_a_session_again_and_a_sessions_key_may_not() {
    let bench = Bench::with_ended("host");
    bench.desk.sockets().ensure().expect("a socket directory");
    let own = Host::serve(&bench.desk.sockets(), EARLIER_NAME);
    let token = pair(&bench.desk.board).await;
    let events_before = bench.desk.board.events().len();

    let on_port = bench.resume_with(own.key.expose()).await;
    let on_owners_channel = bench
        .desk
        .board
        .send_over_owners_channel(bench.resume_request(own.key.expose()))
        .await;

    for refused in [on_port, on_owners_channel] {
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text());
        assert_eq!(refused.error(), "this is not for a session");
    }
    assert_eq!(bench.starts().len(), 0);
    assert_eq!(bench.desk.board.events().len(), events_before);

    own.end(&bench.desk.sockets(), &earlier_name()).await;
    let host = bench.serve_identified_host();
    let allowed = bench.resume_with(&token).await;
    host.serving.abort();

    assert_eq!(allowed.status, StatusCode::OK, "{}", allowed.text());
    assert_eq!(bench.starts().len(), 1);
    let last = bench.desk.board.events().pop().expect("an event");
    assert_eq!(last["event"], "session_resumed");
    assert_eq!(last["remote"], "127.0.0.1");
}

#[tokio::test]
async fn a_conversation_or_directory_that_went_away_is_noticed_by_the_start() {
    let bench = Bench::with_ended("host")
        .read_titles_until_resumable(SID)
        .await;
    fs::remove_file(bench.conversation(SID)).expect("the transcript goes away");

    let reply = bench.resume(SID, &json!({})).await;

    assert_refused(
        &reply,
        "no_conversation",
        "its conversation is no longer on this PC",
    );

    bench.write_conversation(SID);
    fs::remove_dir(bench.desk.work.path()).expect("the directory goes away");

    let reply = bench.resume(SID, &json!({})).await;

    assert_refused(&reply, "directory_gone", "its directory is no longer there");
    bench.assert_nothing_started("files that went away");
}

#[tokio::test]
async fn two_requests_at_once_make_one_start() {
    let bench = Bench::with_ended("host");
    let host = bench.serve_identified_host();
    let body = json!({});

    let (one, other) = tokio::join!(bench.resume(SID, &body), bench.resume(SID, &body));

    let (started, refused) = if one.status == StatusCode::OK {
        (one, other)
    } else {
        (other, one)
    };
    assert_eq!(started.status, StatusCode::OK, "{}", started.text());
    assert_refused(
        &refused,
        "resuming",
        "this session is being resumed already",
    );
    assert_eq!(bench.starts().len(), 1);
    host.serving.abort();
}

#[tokio::test]
async fn a_start_that_fails_at_once_fails_the_session_until_it_is_ended_or_tried_again() {
    let bench = Bench::with_ended("host");
    let before = bench.desk.board.read_board(SID);
    let reason = "the terminal could not be started: no such unit";
    bench.starts_fail();

    let reply = bench.resume(SID, &json!({})).await;

    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.json(), json!({"error": reason}));
    assert_eq!(bench.failure().await, failed(reason));
    assert_eq!(bench.desk.board.read_board(SID), before);

    let ended = bench.end().await;

    assert_eq!(ended.status, StatusCode::OK, "{}", ended.text());
    assert_eq!(ended.json(), json!({"pauseEnded": true}));
    assert_eq!(bench.session().await.get("resumeFailed"), None);

    bench.resume(SID, &json!({})).await;
    assert_eq!(bench.failure().await, failed(reason));
    bench.starts_work();
    let host = bench.serve_identified_host();

    let again = bench.resume(SID, &json!({})).await;

    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    let session = bench.session().await;
    assert_eq!(session.get("resumeFailed"), None);
    assert_eq!(
        session["resuming"],
        json!({"name": bench.desk.name().as_str(), "words": "Resuming…"})
    );
    host.serving.abort();
}

#[tokio::test]
async fn a_session_host_that_goes_before_the_session_registered_fails_it() {
    let bench = Bench::with_ended("host");
    let host = bench.serve_identified_host();
    let started = bench.resume(SID, &json!({})).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text());

    bench.end_host(host).await;

    assert_eq!(
        bench.failure().await,
        failed("it ended before it registered")
    );
}

#[tokio::test]
async fn the_report_of_a_session_host_is_why_the_session_failed() {
    let bench = Bench::with_ended("host");
    let host = bench.serve_identified_host();
    let started = bench.resume(SID, &json!({})).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text());
    let report = ErrorReport::ended(&bench.desk.name(), 3, b"No conversation found\n");
    error_file::write(&bench.desk.sockets(), &report).expect("a report");

    bench.end_host(host).await;

    assert_eq!(
        bench.failure().await,
        failed(
            "it ended before it registered, with exit status 3; \
             its last line was \"No conversation found\""
        )
    );
}

#[tokio::test]
async fn a_start_whose_program_ended_at_once_leaves_the_session_on_the_host_to_start_again() {
    const LINE: &str = "made-up stand-in: nothing to carry on with";
    capture_logs();
    let bench = Bench::with_ended("host");
    let before = bench.desk.board.read_board(SID);
    let report = ErrorReport::ended(&bench.desk.name(), 1, format!("{LINE}\n").as_bytes());
    let end_at_once = async {
        let launched = async {
            while bench.starts().is_empty() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), launched)
            .await
            .expect("the launcher is run");
        let sockets = bench.desk.sockets();
        sockets.ensure().expect("a control-socket directory");
        error_file::write(&sockets, &report).expect("a report");
    };
    let body = json!({"location": "cage"});

    let (reply, ()) = tokio::join!(bench.resume(SID, &body), end_at_once);

    let at_once = "the session ended at once with exit status 1";
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        reply.json(),
        json!({"error": at_once, "output": format!("{LINE}\n")})
    );
    let reason = format!("{at_once}; its last line was \"{LINE}\"");
    assert_eq!(bench.failure().await, failed(&reason));
    assert_eq!(bench.session().await["live"], false);
    assert_eq!(bench.desk.board.read_board(SID), before);
    assert!(logged().contains(at_once), "{}", logged());
    assert!(!logged().contains(LINE), "{}", logged());

    let host = bench.serve_identified_host();
    let again = bench.resume(SID, &json!({})).await;
    host.serving.abort();

    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    let starts = bench.starts();
    assert!(starts[1].contains(&shell_quote("--host")), "{starts:?}");
}

#[tokio::test]
async fn a_session_host_that_cannot_be_asked_for_has_a_limited_time_to_register() {
    let bench = Bench::with_ended("host");
    let host = bench.serve_host(Vec::new());

    let started = bench.resume(SID, &json!({})).await;

    assert_eq!(started.status, StatusCode::OK, "{}", started.text());
    assert_eq!(bench.failure().await, failed("it did not register"));
    host.serving.abort();
}

#[tokio::test]
async fn the_session_controls_say_which_sessions_can_be_started_again() {
    let home = tempfile::tempdir().expect("a home directory");
    let home = fs::canonicalize(home.path()).expect("a canonical directory");
    let bench = Bench::with_home(&home);
    let directory = bench.desk.directory();
    let mut link_to_home = bench.link(EARLIER_NAME, "host");
    link_to_home["cwd"] = json!(home);
    bench.write_linked("at-home", &link_to_home);
    bench.write_conversation("at-home");
    let mut link_to_gone = bench.link(EARLIER_NAME, "cage");
    link_to_gone["cwd"] = json!("/nowhere/app");
    bench.write_linked("elsewhere", &link_to_gone);
    bench.write_linked("unlinked", &Value::Null);
    bench.write_ended("silent", "cage");
    for sid in ["-hyphen", "live", "resumed"] {
        bench.write_ended(sid, "host");
        bench.write_conversation(sid);
    }
    let _lifeline = bench.live("live");
    let host = bench.serve_identified_host();
    let bench = bench.read_titles_until_resumable(SID).await;
    let started = bench.resume("resumed", &json!({})).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.text());

    let controls = bench.controls().await;
    let in_a_cage = bench.resume("at-home", &json!({"location": "cage"})).await;
    host.serving.abort();

    assert_refused(
        &in_a_cage,
        "other_location",
        "its conversation can be opened only where it ran",
    );
    assert_eq!(bench.starts().len(), 1, "only the start of `resumed`");
    let cannot = |why: &str, location: &str, directory: &Value| {
        let locations = match location {
            "host" => json!(["host", "cage"]),
            _ => json!([location]),
        };
        json!({
            "pausable": false,
            "why": "not_live",
            "resumable": false,
            "whyNotResumable": why,
            "locations": locations,
            "location": location,
            "directory": directory,
        })
    };
    assert_eq!(
        controls,
        json!({
            SID: {
                "pausable": false,
                "why": "not_live",
                "resumable": true,
                "locations": ["host", "cage"],
                "location": "host",
                "directory": directory,
            },
            "at-home": {
                "pausable": false,
                "why": "not_live",
                "resumable": true,
                "locations": ["host"],
                "location": "host",
                "directory": home,
            },
            "resumed": cannot("resuming", "host", &json!(directory)),
            "unlinked": {
                "pausable": false,
                "why": "not_live",
                "resumable": false,
                "whyNotResumable": "no_record",
                "locations": [],
            },
            "elsewhere": cannot("directory_gone", "cage", &json!("/nowhere/app")),
            "silent": cannot("no_conversation", "cage", &json!(directory)),
            "-hyphen": cannot("no_conversation", "host", &json!(directory)),
            "live": {"pausable": false, "why": "takes_no_messages"},
        })
    );
}
