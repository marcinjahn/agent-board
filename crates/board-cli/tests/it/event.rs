//! The `event` hook: what it posts, when it repairs a lost registration, and that whatever the
//! board server and the hook input are, it prints nothing, exits successfully, ends in time and
//! never starts the board server.
//!
//! Every run is a process below a stand-in `claude`, which is the nearest one above it, so no run
//! and no lifeline ever takes a real Claude Code for its session.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::common::*;
use board_core::config::SESSION_KEY_VARIABLE;
use board_core::lifeline::is_live;
use board_core::time;
use jiff::Timestamp;
use serde_json::{Value, json};
use tempfile::TempDir;

const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
const CWD: &str = "/home/user/code/api";
const NAME: &str = "api";
const EVENTS: &str = "/api/sessions/7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f/events";
const REGISTRATION: &str = "/api/sessions/7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f/registration";
const PROGRAM_PID: &str = "CLAUDE_AGENT_BOARD_PROGRAM_PID";
const IN_A_CAGE: [(&str, &str); 3] = [
    ("AGENT_CAGE", "1"),
    ("AGENT_CAGE_HOST_PID", "4242"),
    (PROGRAM_PID, "4242"),
];
/// The program's own deadline for an interrupt: how long after its start it waits for the server.
const INTERRUPT_DEADLINE: Duration = Duration::from_millis(900);
/// What the start and the end of the process, which that deadline does not cover, may take on a
/// loaded machine.
const PROCESS_ALLOWANCE: Duration = Duration::from_millis(1100);
/// What the run of any event but a session's start may take in all, whatever the server does.
/// Claude Code ends the hook of an interrupt after 3 seconds.
const IN_TIME: Duration = INTERRUPT_DEADLINE.saturating_add(PROCESS_ALLOWANCE);
/// What the run of a session's start may take, whose registration has a longer limit of its own.
/// Claude Code gives up on it after 10 seconds.
const START_IN_TIME: Duration = Duration::from_secs(8);

/// A `claude` a session host started: it notes its process id, runs the rest of its arguments
/// with that as the program's, and notes how long they took.
const LAUNCHED_CLAUDE: &str = r#"#!/bin/sh
dir=${0%/*}
printf '%s' "$$" > "$dir/pid"
start=$(date +%s%N)
CLAUDE_AGENT_BOARD_PROGRAM_PID=$$ "$@"
status=$?
printf '%s' "$(($(date +%s%N) - start))" > "$dir/nanos"
exit $status
"#;
/// Any other `claude`: the same, but it gives no process id of its own as the program's.
const PLAIN_CLAUDE: &str = r#"#!/bin/sh
dir=${0%/*}
start=$(date +%s%N)
"$@"
status=$?
printf '%s' "$(($(date +%s%N) - start))" > "$dir/nanos"
exit $status
"#;
/// A launched `claude` that outlives the command it runs, so that a lifeline can follow it: it
/// ends when `keep` is removed. Once there is a `next`, it runs the command once more with that
/// as the input.
const LASTING_CLAUDE: &str = r#"#!/bin/sh
dir=${0%/*}
export CLAUDE_AGENT_BOARD_PROGRAM_PID=$$
"$@" <"$dir/stdin" >"$dir/stdout" 2>&1
printf '%s' "$?" > "$dir/status.part"
mv "$dir/status.part" "$dir/status"
while [ -e "$dir/keep" ] && [ ! -e "$dir/next" ]; do sleep 0.05; done
if [ -e "$dir/next" ]; then
    "$@" <"$dir/next" >"$dir/next-stdout" 2>&1
    printf '%s' "$?" > "$dir/next-status.part"
    mv "$dir/next-status.part" "$dir/next-status"
fi
while [ -e "$dir/keep" ]; do sleep 0.05; done
"#;
/// Like [`LASTING_CLAUDE`], with the hook of the session's start run next to the command.
const STARTING_CLAUDE: &str = r#"#!/bin/sh
dir=${0%/*}
export CLAUDE_AGENT_BOARD_PROGRAM_PID=$$
"$@" <"$dir/stdin" >"$dir/stdout" 2>&1 &
event=$!
"$1" event api <"$dir/start" >>"$dir/stdout" 2>&1 &
start=$!
wait "$event"
event_status=$?
wait "$start"
printf '%s' "$((event_status + $?))" > "$dir/status.part"
mv "$dir/status.part" "$dir/status"
while [ -e "$dir/keep" ]; do sleep 0.05; done
"#;

/// A stand-in program named `claude` in a directory of its own.
struct Claude {
    dir: TempDir,
}

impl Claude {
    fn new(script: &str) -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        let claude = Self { dir };
        fs::write(claude.path(), script).expect("the stand-in is written");
        fs::set_permissions(claude.path(), fs::Permissions::from_mode(0o755))
            .expect("it is executable");
        claude
    }

    fn launched() -> Self {
        Self::new(LAUNCHED_CLAUDE)
    }

    fn plain() -> Self {
        Self::new(PLAIN_CLAUDE)
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("claude")
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn number(&self, name: &str) -> u64 {
        fs::read_to_string(self.file(name))
            .expect("the stand-in noted it")
            .parse()
            .expect("a number")
    }

    /// How long the command the stand-in ran took.
    fn took(&self) -> Duration {
        Duration::from_nanos(self.number("nanos"))
    }
}

fn input(event: &str, more: &Value) -> String {
    let mut input = json!({"session_id": SID, "cwd": CWD, "hook_event_name": event});
    let fields = input.as_object_mut().expect("an object");
    fields.extend(more.as_object().expect("an object").clone());
    input.to_string()
}

fn stop_input() -> String {
    input("Stop", &json!({}))
}

fn start_input() -> String {
    input("SessionStart", &json!({"source": "resume"}))
}

fn end_input() -> String {
    input("SessionEnd", &json!({"reason": "prompt_input_exit"}))
}

/// Runs `event <args>` under `claudes`, outermost first, and checks what every run has in common:
/// it succeeds without a word and starts no service.
fn event_under(
    board: &Board,
    claudes: &[&Claude],
    args: &[&str],
    stdin: &str,
    env: &[(&str, &str)],
) {
    let paths: Vec<PathBuf> = claudes.iter().map(|claude| claude.path()).collect();
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let args: Vec<&str> = ["event"].iter().chain(args).copied().collect();
    let output = board.sb_detached_under(&paths, &args, stdin, env);
    assert_eq!(output, Output::of(0, ""));
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
}

/// Runs the event of a launched session on the host and returns its stand-in `claude`.
fn event(board: &Board, stdin: &str) -> Claude {
    let claude = Claude::launched();
    event_under(board, &[&claude], &[NAME], stdin, &[]);
    claude
}

/// What the stand-in server does with a request.
#[derive(Debug, Clone, Copy)]
enum Reply {
    Answer(u16, &'static str),
    AnswerAfter(Duration, &'static str),
    /// The connection is accepted and kept open without an answer.
    Silence,
}

const TAKEN: Reply = Reply::Answer(200, r#"{"result": "taken"}"#);
const TAKEN_AND_ASKED: Reply = Reply::Answer(200, r#"{"result": "taken", "reportWanted": true}"#);
const DROPPED: Reply = Reply::Answer(200, r#"{"result": "dropped"}"#);
const DROPPED_AND_ASKED: Reply =
    Reply::Answer(200, r#"{"result": "dropped", "reportWanted": true}"#);
const NO_LINK: Reply = Reply::Answer(200, r#"{"result": "no_link"}"#);
/// How a server that failed answers.
const FAILED: Reply = Reply::Answer(500, "oops");
/// How a server refuses a report for its session key.
const REFUSED: Reply = Reply::Answer(403, r#"{"error": "not yours"}"#);
const WITH_A_KEY: [(&str, &str); 1] = [(SESSION_KEY_VARIABLE, "a-made-up-key")];
/// An answer to a report that comes well after the hook gave up on it, which it does after about
/// 5 seconds.
const TOO_LATE: Reply = Reply::AnswerAfter(Duration::from_secs(7), r#"{"controllable": true}"#);
const CONTROLLABLE: Reply = Reply::Answer(200, r#"{"controllable": true}"#);
const NOT_CONTROLLABLE: Reply = Reply::Answer(200, r#"{"controllable": false}"#);

/// What the stand-in server was asked.
#[derive(Debug, Clone)]
struct Request {
    path: String,
    body: Value,
    /// Whether the session's lifeline was held when the request arrived.
    live: bool,
}

/// A server on the board's port that answers the events in turn with `events` and the
/// registration reports in turn with `registrations`, the last of each again and again. It serves
/// its connections beside each other, so a reply that is held holds up no other.
struct StandInServer {
    exchanges: Arc<Exchanges>,
    thread: Option<JoinHandle<()>>,
}

/// What the connections of a [`StandInServer`] share.
struct Exchanges {
    events: Vec<Reply>,
    registrations: Vec<Reply>,
    lifeline: PathBuf,
    requests: Mutex<Vec<Request>>,
    /// The paths of the requests whose answer is written.
    answered: Mutex<Vec<String>>,
    unanswered: Mutex<Vec<TcpStream>>,
    stop: AtomicBool,
}

impl Exchanges {
    fn serve(&self, stream: TcpStream) {
        stream.set_nonblocking(false).expect("a blocking stream");
        let Some(request) = read_request(&stream, &self.lifeline) else {
            return;
        };
        let path = request.path.clone();
        let reply = {
            let mut requests = lock(&self.requests);
            let is_report = path == REGISTRATION;
            let replies = if is_report {
                &self.registrations
            } else {
                &self.events
            };
            let earlier = requests
                .iter()
                .filter(|seen| (seen.path == REGISTRATION) == is_report)
                .count();
            requests.push(request);
            replies[earlier.min(replies.len() - 1)]
        };
        match reply {
            Reply::Answer(status, body) => answer(&stream, status, body),
            Reply::AnswerAfter(delay, body) => {
                thread::sleep(delay);
                answer(&stream, 200, body);
            }
            Reply::Silence => {
                lock(&self.unanswered).push(stream);
                return;
            }
        }
        lock(&self.answered).push(path);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl StandInServer {
    fn start(board: &Board, events: &[Reply], registration: Reply) -> Self {
        Self::start_with_reports(board, events, &[registration])
    }

    fn start_with_reports(board: &Board, events: &[Reply], registrations: &[Reply]) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, board.port)).expect("the port");
        listener
            .set_nonblocking(true)
            .expect("a non-blocking listener");
        let exchanges = Arc::new(Exchanges {
            events: events.to_vec(),
            registrations: registrations.to_vec(),
            lifeline: lifeline_file(board, SID),
            requests: Mutex::default(),
            answered: Mutex::default(),
            unanswered: Mutex::default(),
            stop: AtomicBool::new(false),
        });
        let shared = Arc::clone(&exchanges);
        let thread = thread::spawn(move || {
            let shared = &*shared;
            thread::scope(|connections| {
                while !shared.stop.load(Ordering::Relaxed) {
                    let Ok((stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    connections.spawn(move || shared.serve(stream));
                }
            });
        });
        Self {
            exchanges,
            thread: Some(thread),
        }
    }

    fn requests(&self) -> Vec<Request> {
        lock(&self.exchanges.requests).clone()
    }

    fn paths(&self) -> Vec<String> {
        self.requests()
            .into_iter()
            .map(|request| request.path)
            .collect()
    }

    fn has_answered(&self, path: &str) -> bool {
        lock(&self.exchanges.answered)
            .iter()
            .any(|answered| answered == path)
    }
}

impl Drop for StandInServer {
    fn drop(&mut self) {
        self.exchanges.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The request on `stream`, of the session with this `lifeline`, or `None` for a connection that
/// sends none.
fn read_request(stream: &TcpStream, lifeline: &Path) -> Option<Request> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    assert_eq!(words.next()?, "POST");
    let path = words.next()?.to_owned();
    let mut length = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().expect("a length");
        } else if name.eq_ignore_ascii_case("content-type") {
            assert_eq!(value.trim(), "application/json");
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request {
        path,
        body: serde_json::from_slice(&body).expect("a JSON body"),
        live: is_live(lifeline).unwrap_or(false),
    })
}

/// Answers on `stream`, which the client may have given up on already.
fn answer(mut stream: &TcpStream, status: u16, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status} Reason\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Takes the stamp out of an event's body, after checking that it is one of the run that just
/// ended, to the millisecond.
fn without_stamp(mut body: Value, since: Timestamp) -> Value {
    let at = body
        .as_object_mut()
        .and_then(|body| body.remove("at"))
        .expect("a stamp");
    let text = at.as_str().expect("a text");
    let at = time::parse(text).expect("a timestamp");
    assert_eq!(time::format_millis(at), text);
    assert!(at.as_millisecond() >= since.as_millisecond(), "{text}");
    assert!(at <= Timestamp::now(), "{text}");
    body
}

#[test]
fn an_event_is_posted_from_the_host_and_from_a_cage() {
    let stdin = input(
        "PreToolUse",
        &json!({"tool_name": "Bash", "tool_input": {
            "command": "cargo test",
            "description": "Run the tests",
        }}),
    );
    for (claude, env) in [
        (Claude::launched(), &[][..]),
        (Claude::plain(), &IN_A_CAGE[..]),
    ] {
        let board = Board::new();
        let server = StandInServer::start(&board, &[TAKEN], CONTROLLABLE);
        let since = Timestamp::now();

        event_under(&board, &[&claude], &[NAME], &stdin, env);

        let [request] = &server.requests()[..] else {
            panic!("one request expected, got {:?}", server.requests());
        };
        assert_eq!(request.path, EVENTS);
        assert_eq!(
            without_stamp(request.body.clone(), since),
            json!({"name": NAME, "event": "PreToolUse", "tool": "Bash",
                "description": "Run the tests", "command": {"text": "cargo test"}})
        );
    }
}

#[test]
fn every_hook_event_is_posted_known_or_not() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[TAKEN], CONTROLLABLE);
    let names = [
        "InstructionsLoaded",
        "MessageDisplay",
        "PostToolBatch",
        "PreCompact",
        "PostCompact",
        "SubagentStart",
        "PostModelSwitch",
        "Later",
    ];

    for name in names {
        event(&board, &input(name, &json!({"prompt": "private"})));
    }

    let posted: Vec<Value> = server
        .requests()
        .into_iter()
        .map(|request| request.body["event"].clone())
        .collect();
    assert_eq!(posted, names);
}

/// The stand-ins a run is under and its environment.
type Run<'a> = (&'a [&'a Claude], &'a [(&'a str, &'a str)]);

#[test]
fn only_the_sessions_own_run_posts_anything() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[NO_LINK], CONTROLLABLE);
    let (launched, plain, inner) = (Claude::launched(), Claude::plain(), Claude::plain());
    let without_marker = [("AGENT_CAGE", "1"), ("AGENT_CAGE_HOST_PID", "4242")];
    let foreign_marker = [
        ("AGENT_CAGE", "1"),
        ("AGENT_CAGE_HOST_PID", "4242"),
        (PROGRAM_PID, "5151"),
    ];
    let without_host_pid = [("AGENT_CAGE", "1"), (PROGRAM_PID, "4242")];
    let zero_host_pid = [
        ("AGENT_CAGE", "1"),
        ("AGENT_CAGE_HOST_PID", "0"),
        (PROGRAM_PID, "0"),
    ];
    let runs: [Run; 8] = [
        (&[&plain], &[]),
        (&[&plain], &[(PROGRAM_PID, "1")]),
        (&[&plain], &without_marker),
        (&[&plain], &foreign_marker),
        (&[&plain], &without_host_pid),
        (&[&plain], &zero_host_pid),
        // A nested run on the host, then one in a cage.
        (&[&launched, &plain], &[]),
        (&[&plain, &inner], &IN_A_CAGE),
    ];

    for (claudes, env) in runs {
        for stdin in [start_input(), stop_input(), end_input()] {
            event_under(&board, claudes, &[NAME], &stdin, env);
        }
    }

    assert_eq!(server.paths(), Vec::<String>::new());
}

#[test]
fn unusable_input_and_an_invalid_name_post_nothing() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[NO_LINK], CONTROLLABLE);
    let invalid_id = json!({"session_id": "../etc", "hook_event_name": "Stop"}).to_string();
    let no_id = json!({"cwd": CWD, "hook_event_name": "Stop"}).to_string();
    let no_event = json!({"session_id": SID, "cwd": CWD}).to_string();

    for stdin in ["", "not json", "[]", &invalid_id, &no_id, &no_event] {
        event(&board, stdin);
    }
    for args in [
        &[][..],
        &[""],
        &["-x"],
        &[".x"],
        &["a b"],
        &["a/b"],
        &["--help"],
    ] {
        event_under(&board, &[&Claude::launched()], args, &stop_input(), &[]);
    }

    assert_eq!(server.paths(), Vec::<String>::new());
}

#[test]
fn without_a_server_nothing_is_started() {
    let board = Board::new();

    for stdin in [start_input(), stop_input(), end_input()] {
        let claude = event(&board, &stdin);

        assert!(claude.took() < IN_TIME, "{stdin}: {:?}", claude.took());
        assert!(!board.answers());
    }
}

#[test]
fn an_invalid_service_setting_posts_nothing() {
    let board = Board::new();
    let server = StandInServer::start(&board, &[NO_LINK], CONTROLLABLE);
    let env = [("AGENT_BOARD_SERVICE", "not a service")];

    event_under(
        &board,
        &[&Claude::launched()],
        &[NAME],
        &start_input(),
        &env,
    );

    assert_eq!(server.paths(), Vec::<String>::new());
}

#[test]
fn a_real_server_that_finds_no_session_host_leaves_the_state_alone() {
    let board = Board::serving();

    for stdin in [start_input(), stop_input()] {
        event(&board, &stdin);
        event_under(&board, &[&Claude::plain()], &[NAME], &stdin, &IN_A_CAGE);
    }

    let state = board.state();
    assert!(!state.join("boards").join(format!("{SID}.json")).exists());
    for directory in ["lifelines", "sessions"] {
        let entries = fs::read_dir(state.join(directory)).map_or(0, Iterator::count);
        assert_eq!(entries, 0, "{directory}");
    }
}

#[test]
fn a_refusal_and_an_answer_that_is_no_reply_are_given_up_on() {
    for reply in [
        Reply::Answer(404, r#"{"error": "nothing at that path"}"#),
        Reply::Answer(400, r#"{"result": "no_link"}"#),
        Reply::Answer(500, "oops"),
        Reply::Answer(200, "taken"),
        Reply::Answer(200, "{}"),
        Reply::Answer(200, r#"{"result": "dropped"}"#),
    ] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, &[reply], CONTROLLABLE);

        event(&board, &stop_input());

        assert_eq!(server.paths(), [EVENTS], "{reply:?}");
    }
}

#[test]
fn a_server_that_never_answers_is_given_up_on_in_time() {
    for name in ["Interrupt", "Stop", "SessionEnd"] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, &[Reply::Silence], CONTROLLABLE);

        let claude = event(&board, &input(name, &json!({})));

        assert!(claude.took() < IN_TIME, "{name}: {:?}", claude.took());
        assert_eq!(server.paths(), [EVENTS], "{name}");
    }
}

#[test]
fn the_start_of_a_session_is_registered_first_whatever_link_the_board_has() {
    for reply in [TAKEN, NO_LINK] {
        for (claude, env, host_pid) in [
            (Claude::launched(), &[][..], None),
            (Claude::plain(), &IN_A_CAGE[..], Some(4242)),
        ] {
            let board = Board::without_service();
            let server = StandInServer::start(&board, &[reply], NOT_CONTROLLABLE);

            event_under(&board, &[&claude], &[NAME], &start_input(), env);

            assert_eq!(server.paths(), [REGISTRATION, EVENTS], "{reply:?}");
            let host_pid = host_pid.unwrap_or_else(|| claude.number("pid"));
            assert_eq!(
                server.requests()[0].body,
                json!({"hostPid": host_pid, "cwd": CWD})
            );
        }
    }
}

#[test]
fn a_start_is_posted_in_time_though_its_registration_failed() {
    for registration in [Reply::Answer(500, "oops"), Reply::Silence] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, &[Reply::Silence], registration);

        let claude = event(&board, &start_input());

        assert!(claude.took() < START_IN_TIME, "{:?}", claude.took());
        assert_eq!(server.paths(), [REGISTRATION, EVENTS], "{registration:?}");
    }
}

#[test]
fn a_lost_registration_is_repaired_and_the_event_posted_once_more() {
    for (claude, env, host_pid) in [
        (Claude::launched(), &[][..], None),
        (Claude::plain(), &IN_A_CAGE[..], Some(4242)),
    ] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, &[NO_LINK, TAKEN], CONTROLLABLE);

        event_under(&board, &[&claude], &[NAME], &stop_input(), env);

        assert_eq!(server.paths(), [EVENTS, REGISTRATION, EVENTS]);
        let requests = server.requests();
        let host_pid = host_pid.unwrap_or_else(|| claude.number("pid"));
        assert_eq!(requests[1].body, json!({"hostPid": host_pid, "cwd": CWD}));
        assert_eq!(requests[2].body, requests[0].body);
    }
}

#[test]
fn a_second_no_link_ends_the_run() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[NO_LINK], NOT_CONTROLLABLE);

    event(&board, &stop_input());

    assert_eq!(server.paths(), [EVENTS, REGISTRATION, EVENTS]);
}

#[test]
fn a_refused_registration_is_not_followed_by_the_event() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[NO_LINK], Reply::Answer(500, "oops"));

    event(&board, &stop_input());

    assert_eq!(server.paths(), [EVENTS, REGISTRATION]);
}

#[test]
fn the_end_of_a_session_and_a_subagents_event_register_nothing() {
    for stdin in [
        end_input(),
        input("Stop", &json!({"agent_id": "a1"})),
        input("SessionStart", &json!({"agent_id": "a1"})),
    ] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, &[NO_LINK], CONTROLLABLE);

        event(&board, &stdin);

        assert_eq!(server.paths(), [EVENTS], "{stdin}");
    }
}

#[test]
fn an_input_that_cannot_be_read_to_its_end_is_posted_and_does_nothing_else() {
    for name in ["SessionStart", "PreToolUse", "Stop", "SessionEnd"] {
        let whole = json!({"session_id": SID, "cwd": CWD, "hook_event_name": name}).to_string();
        let cut = format!("{}, \"tool_input\": {{", whole.trim_end_matches('}'));
        let board = Board::without_service();
        let lifeline = lifeline_in(&board, SID);
        let server = StandInServer::start(&board, &[NO_LINK], CONTROLLABLE);

        event(&board, &cut);

        let requests = server.requests();
        assert_eq!(server.paths(), [EVENTS], "{name}");
        assert_eq!(requests[0].body["event"], name);
        assert_eq!(requests[0].body["unreadable"], true, "{name}");
        assert!(lifeline.exists(), "{name}");
    }
}

#[test]
fn an_event_in_the_background_waits_for_a_slow_registration() {
    let board = Board::without_service();
    let slow = Reply::AnswerAfter(Duration::from_millis(1500), r#"{"controllable": false}"#);
    let server = StandInServer::start(&board, &[NO_LINK, TAKEN], slow);

    event(&board, &stop_input());

    assert_eq!(server.paths(), [EVENTS, REGISTRATION, EVENTS]);
}

#[test]
fn an_interrupt_has_one_deadline_for_everything() {
    let late = Duration::from_millis(500);
    for (events, registration, requests) in [
        (
            [Reply::AnswerAfter(late, r#"{"result": "no_link"}"#), TAKEN],
            Reply::Silence,
            &[EVENTS, REGISTRATION][..],
        ),
        (
            [NO_LINK, Reply::Silence],
            Reply::AnswerAfter(late, r#"{"controllable": false}"#),
            &[EVENTS, REGISTRATION, EVENTS],
        ),
    ] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, &events, registration);

        let claude = event(&board, &input("Interrupt", &json!({})));

        assert!(claude.took() < IN_TIME, "{:?}", claude.took());
        assert_eq!(server.paths(), requests);
    }
}

/// Checks that `request` is a registration report, and a repeated one.
fn assert_repeated_report(request: &Request, host_pid: u64) {
    assert_eq!(request.path, REGISTRATION);
    assert_eq!(
        request.body,
        json!({"hostPid": host_pid, "cwd": CWD, "again": true})
    );
}

#[test]
fn a_dropped_event_whose_reply_asks_for_a_report_is_posted_once_more_after_it() {
    for (stdin, before) in [
        (stop_input(), &[][..]),
        (start_input(), &[REGISTRATION][..]),
    ] {
        // The second reply asks as well, which is not followed.
        for second in [TAKEN, DROPPED_AND_ASKED, NO_LINK] {
            let board = Board::without_service();
            let registrations = if before.is_empty() {
                &[NOT_CONTROLLABLE][..]
            } else {
                &[FAILED, NOT_CONTROLLABLE]
            };
            let server = StandInServer::start_with_reports(
                &board,
                &[DROPPED_AND_ASKED, second],
                registrations,
            );

            let claude = event(&board, &stdin);

            let paths = [before, &[EVENTS, REGISTRATION, EVENTS]].concat();
            assert_eq!(server.paths(), paths, "{second:?}");
            let requests = &server.requests()[before.len()..];
            assert_repeated_report(&requests[1], claude.number("pid"));
            assert_eq!(requests[2].body, requests[0].body);
        }
    }
}

#[test]
fn a_start_without_a_link_whose_report_failed_sends_an_unmarked_one() {
    let board = Board::without_service();
    let server =
        StandInServer::start_with_reports(&board, &[NO_LINK, TAKEN], &[FAILED, NOT_CONTROLLABLE]);

    event(&board, &start_input());

    assert_eq!(server.paths(), [REGISTRATION, EVENTS, REGISTRATION, EVENTS]);
    let requests = server.requests();
    assert_eq!(requests[2].body, requests[0].body);
}

#[test]
fn a_refused_repeated_report_ends_the_run_without_a_word() {
    for reply in [TAKEN_AND_ASKED, DROPPED_AND_ASKED] {
        for (stdin, registrations, paths) in [
            (stop_input(), &[REFUSED][..], &[EVENTS, REGISTRATION][..]),
            (
                start_input(),
                &[FAILED, REFUSED],
                &[REGISTRATION, EVENTS, REGISTRATION],
            ),
        ] {
            let board = Board::without_service();
            let server = StandInServer::start_with_reports(&board, &[reply], registrations);
            let claude = Claude::launched();

            event_under(&board, &[&claude], &[NAME], &stdin, &WITH_A_KEY);

            assert_eq!(server.paths(), paths, "{reply:?}");
            let requests = server.requests();
            let last = requests.last().expect("a report");
            assert_repeated_report(last, claude.number("pid"));
        }
    }
}

#[test]
fn a_reply_that_does_not_ask_for_a_report_is_followed_by_none() {
    for reply in [TAKEN, DROPPED] {
        for (stdin, paths) in [
            (stop_input(), &[EVENTS][..]),
            (start_input(), &[REGISTRATION, EVENTS]),
        ] {
            let board = Board::without_service();
            let server = StandInServer::start(&board, &[reply], FAILED);

            event(&board, &stdin);

            assert_eq!(server.paths(), paths, "{reply:?}");
        }
    }
}

#[test]
fn a_start_whose_report_was_answered_sends_no_second_one() {
    let sentence = json!({"systemMessage": "agent-board: not yours"});
    for (registration, printed) in [
        (NOT_CONTROLLABLE, String::new()),
        (REFUSED, format!("{sentence}\n")),
    ] {
        for reply in [TAKEN_AND_ASKED, DROPPED_AND_ASKED, NO_LINK] {
            let board = Board::without_service();
            let server = StandInServer::start(&board, &[reply], registration);

            let output = board.sb_detached_under(
                &[&Claude::launched().path()],
                &["event", NAME],
                &start_input(),
                &WITH_A_KEY,
            );

            assert_eq!(output, Output::of(0, &printed), "{reply:?}");
            assert_eq!(server.paths(), [REGISTRATION, EVENTS], "{reply:?}");
        }
    }
}

#[test]
fn a_start_has_one_deadline_for_everything() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[TAKEN_AND_ASKED], Reply::Silence);

    let claude = event(&board, &start_input());

    // Claude Code gives up on the hook then.
    let limit = Duration::from_secs(10);
    assert!(claude.took() < limit, "{:?}", claude.took());
    assert_eq!(server.paths(), [REGISTRATION, EVENTS, REGISTRATION]);
}

#[test]
fn an_interrupt_ends_in_time_though_a_repeated_report_is_not_answered() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[TAKEN_AND_ASKED], Reply::Silence);

    let claude = event(&board, &input("Interrupt", &json!({})));

    assert!(claude.took() < IN_TIME, "{:?}", claude.took());
    assert_eq!(server.paths(), [EVENTS, REGISTRATION]);
}

#[test]
fn a_subagents_event_is_followed_by_no_report_the_reply_asks_for() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[DROPPED_AND_ASKED], CONTROLLABLE);

    event(&board, &input("Stop", &json!({"agent_id": "a1"})));

    assert_eq!(server.paths(), [EVENTS]);
}

#[test]
fn any_number_of_arguments_is_taken_without_a_word() {
    let board = Board::without_service();
    let _server = StandInServer::start(&board, &[TAKEN], CONTROLLABLE);
    for args in [
        &[][..],
        &[NAME],
        &[NAME, "create-pr"],
        &[NAME, "create-pr", "--help", "-V", "more"],
    ] {
        let claude = Claude::launched();
        event_under(&board, &[&claude], args, &stop_input(), &[]);
    }
}

#[test]
fn the_further_command_reaches_the_event() {
    let address = "https://github.com/example-owner/example-repo/pull/42";
    let stdin = input(
        "PostToolUse",
        &json!({
            "tool_name": "Bash",
            "tool_input": {"command": "cd sub && create-pr"},
            "tool_response": {"stdout": address},
        }),
    );
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[TAKEN], CONTROLLABLE);
    let claude = Claude::launched();

    event_under(&board, &[&claude], &[NAME, "create-pr"], &stdin, &[]);

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].body["pullRequest"]["url"], address);
}

fn lifeline_file(board: &Board, sid: &str) -> PathBuf {
    board.state().join("lifelines").join(sid)
}

/// Leaves a lifeline file of session `sid` that no process holds.
fn lifeline_in(board: &Board, sid: &str) -> PathBuf {
    let file = lifeline_file(board, sid);
    fs::create_dir_all(file.parent().expect("a directory")).expect("the lifelines directory");
    fs::write(&file, "").expect("a lifeline");
    file
}

#[test]
fn the_end_of_a_session_removes_its_lifeline_whatever_the_server_does() {
    for reply in [
        None,
        Some(TAKEN),
        Some(NO_LINK),
        Some(Reply::Answer(500, "oops")),
        Some(Reply::Silence),
    ] {
        let board = Board::without_service();
        let _server = reply.map(|reply| StandInServer::start(&board, &[reply], CONTROLLABLE));
        let ended = lifeline_in(&board, SID);
        let other = lifeline_in(&board, "s2");

        event(&board, &end_input());

        assert!(!ended.exists(), "{reply:?}");
        assert!(other.exists(), "{reply:?}");
    }
}

#[test]
fn an_end_without_a_usable_session_id_removes_no_lifeline() {
    let board = Board::without_service();
    let lifeline = lifeline_in(&board, SID);

    for stdin in [
        "",
        "{",
        "null",
        "[1]",
        r#"{"hook_event_name": "SessionEnd"}"#,
        r#"{"hook_event_name": "SessionEnd", "session_id": null}"#,
        r#"{"hook_event_name": "SessionEnd", "session_id": ""}"#,
        &json!({"hook_event_name": "SessionEnd", "session_id": format!("../lifelines/{SID}")})
            .to_string(),
        r#"{"hook_event_name": "SessionEnd", "session_id": "s3"}"#,
    ] {
        event(&board, stdin);

        assert!(lifeline.exists(), "{stdin}");
    }
}

#[test]
fn the_end_of_a_subagent_or_a_nested_run_leaves_the_lifeline() {
    let board = Board::without_service();
    let lifeline = lifeline_in(&board, SID);
    let (launched, plain, inner) = (Claude::launched(), Claude::plain(), Claude::plain());

    event(&board, &input("SessionEnd", &json!({"agent_id": "a1"})));
    event_under(&board, &[&launched, &plain], &[NAME], &end_input(), &[]);
    event_under(&board, &[&plain, &inner], &[NAME], &end_input(), &IN_A_CAGE);

    assert!(lifeline.exists());
}

#[test]
fn an_end_works_without_a_lifelines_directory() {
    let board = Board::without_service();

    event(&board, &end_input());

    assert!(!board.state().join("lifelines").exists());
}

/// A launched session on the host that stays until it is dropped.
struct LastingSession<'a> {
    board: &'a Board,
    claude: Claude,
    process: Child,
}

impl<'a> LastingSession<'a> {
    /// Runs `event` with `stdin` below the stand-in `script` and waits until the stand-in has its
    /// status.
    fn run(board: &'a Board, script: &str, stdin: &str) -> Self {
        let claude = Claude::new(script);
        fs::write(claude.file("stdin"), stdin).expect("the input is written");
        fs::write(claude.file("start"), start_input()).expect("the input is written");
        fs::write(claude.file("keep"), "").expect("the stand-in is kept");
        let command = board.command(&["event", NAME]);
        let process = Command::new(claude.path())
            .arg(command.get_program())
            .args(command.get_args())
            .env_clear()
            .envs(
                command
                    .get_envs()
                    .filter_map(|(name, value)| value.map(|value| (name, value))),
            )
            .stdin(Stdio::null())
            .spawn()
            .expect("the stand-in runs");
        let session = Self {
            board,
            claude,
            process,
        };
        session.ended_quietly("status", "stdout");
        session
    }

    /// Runs the command once more below the same [`LASTING_CLAUDE`], with `stdin`.
    fn run_again(&self, stdin: &str) {
        let part = self.claude.file("next.part");
        fs::write(&part, stdin).expect("the input is written");
        fs::rename(part, self.claude.file("next")).expect("the input is in place");
        self.ended_quietly("next-status", "next-stdout");
    }

    /// Waits for a run to note its `status`, and checks that it succeeded without a word.
    fn ended_quietly(&self, status: &str, stdout: &str) {
        assert!(
            wait_until(Duration::from_secs(20), || self
                .claude
                .file(status)
                .exists()),
            "the run did not end"
        );
        assert_eq!(self.claude.number(status), 0);
        assert_eq!(
            fs::read_to_string(self.claude.file(stdout)).expect("the output"),
            ""
        );
    }

    fn lifeline(&self) -> PathBuf {
        lifeline_file(self.board, SID)
    }

    fn lifeline_is_held(&self) -> bool {
        is_live(&self.lifeline()).unwrap_or(false)
    }

    /// How many lifeline processes this board's session has.
    fn lifelines(&self) -> usize {
        self.board.lifeline_processes(SID).len()
    }
}

impl Drop for LastingSession<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.claude.file("keep"));
        let _ = self.process.wait();
        // The lifeline follows the stand-in, which is gone, and has to end before the board is
        // removed.
        self.board.end_lifelines(SID, Duration::from_secs(10));
        wait_until(Duration::from_secs(10), || !self.lifeline_is_held());
    }
}

#[test]
fn a_repair_starts_the_lifeline_of_a_controllable_session_only() {
    for (registration, controllable) in [(CONTROLLABLE, true), (NOT_CONTROLLABLE, false)] {
        let board = Board::without_service();
        let server = StandInServer::start(&board, &[NO_LINK, TAKEN], registration);

        let session = LastingSession::run(&board, LASTING_CLAUDE, &stop_input());

        assert_eq!(server.paths(), [EVENTS, REGISTRATION, EVENTS]);
        if controllable {
            assert!(wait_until(Duration::from_secs(5), || session.lifeline_is_held()));
        } else {
            std::thread::sleep(Duration::from_secs(1));
            assert!(!session.lifeline().exists());
        }
    }
}

#[test]
fn a_start_begins_the_lifeline_of_a_session_the_board_knows_and_its_end_ends_it() {
    let board = Board::without_service();
    let _server = StandInServer::start(&board, &[TAKEN], CONTROLLABLE);

    let session = LastingSession::run(&board, LASTING_CLAUDE, &start_input());
    assert!(wait_until(Duration::from_secs(5), || session.lifeline_is_held()));

    event(&board, &end_input());

    assert!(!session.lifeline_is_held());
    assert!(wait_until(Duration::from_secs(5), || session.lifelines() == 0));
}

#[test]
fn two_registrations_at_the_same_time_leave_one_lifeline() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[NO_LINK], CONTROLLABLE);

    let session = LastingSession::run(&board, STARTING_CLAUDE, &stop_input());

    assert_eq!(
        server
            .paths()
            .iter()
            .filter(|path| *path == REGISTRATION)
            .count(),
        2
    );
    assert!(wait_until(Duration::from_secs(5), || session.lifeline_is_held()));
    assert!(wait_until(Duration::from_secs(15), || session.lifelines() == 1));
    assert!(session.lifeline_is_held());
}

/// Runs a session's start below a `claude` that stays, and once the server has written the answer
/// to its report, one more event of the session.
fn a_start_and_a_later_event<'a>(board: &'a Board, server: &StandInServer) -> LastingSession<'a> {
    let session = LastingSession::run(board, LASTING_CLAUDE, &start_input());
    assert!(
        wait_until(Duration::from_secs(20), || server
            .has_answered(REGISTRATION)),
        "the report was not answered"
    );
    session.run_again(&stop_input());

    let requests = server.requests();
    assert_eq!(
        server.paths().get(..3),
        Some(&[REGISTRATION, EVENTS, EVENTS].map(str::to_owned)[..])
    );
    assert_eq!(requests[1].body["event"], "SessionStart");
    assert_eq!(requests[2].body["event"], "Stop");
    session
}

#[test]
fn a_registration_answered_too_late_is_mended_by_the_next_event() {
    let board = Board::without_service();
    let server = StandInServer::start_with_reports(
        &board,
        &[TAKEN, TAKEN_AND_ASKED],
        &[TOO_LATE, CONTROLLABLE],
    );

    let session = a_start_and_a_later_event(&board, &server);

    let requests = server.requests();
    assert_eq!(requests.len(), 4, "{requests:?}");
    assert_repeated_report(&requests[3], session.process.id().into());
    assert!(wait_until(Duration::from_secs(5), || session.lifeline_is_held()));
}

#[test]
fn a_registration_answered_too_late_is_mended_within_the_same_start() {
    let board = Board::without_service();
    let server =
        StandInServer::start_with_reports(&board, &[TAKEN_AND_ASKED], &[TOO_LATE, CONTROLLABLE]);

    let session = LastingSession::run(&board, LASTING_CLAUDE, &start_input());

    assert_eq!(server.paths(), [REGISTRATION, EVENTS, REGISTRATION]);
    assert_repeated_report(&server.requests()[2], session.process.id().into());
    assert!(wait_until(Duration::from_secs(5), || session.lifeline_is_held()));
}

#[test]
fn the_lifeline_is_held_before_the_start_is_posted() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[TAKEN], CONTROLLABLE);

    let _session = LastingSession::run(&board, LASTING_CLAUDE, &start_input());

    assert_eq!(server.paths(), [REGISTRATION, EVENTS]);
    let live: Vec<bool> = server.requests().iter().map(|seen| seen.live).collect();
    assert_eq!(live, [false, true]);
}

#[test]
fn a_registration_answered_in_time_leaves_a_running_session_with_a_lifeline() {
    let board = Board::without_service();
    let server = StandInServer::start(&board, &[TAKEN], CONTROLLABLE);

    let session = a_start_and_a_later_event(&board, &server);

    assert_eq!(server.requests().len(), 3);
    assert!(wait_until(Duration::from_secs(5), || session.lifeline_is_held()));
}
