//! The paths of session events on which something is missed or arrives late: a restarted or
//! absent server, `/clear`, a foreign name and events that must not register. The sessions are
//! those of `session_events.rs`, from the real launcher against a real board server.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::common::{Board, Listening, wait_until};
use crate::pty::{HookedSession, LinkedWorld, Location, by_agent, hook_sample, hooked_world};
use board_core::lifeline::is_live;
use board_core::store::Store;
use board_core::time::format_millis;
use jiff::Timestamp;
use serde_json::{Value, json};

const AGENT: &str = "a9ed25fbb53bda512";
/// The session id a `/clear` gives the session.
const CLEARED_SID: &str = "7c1f4e2a-5b8d-4f30-9a6e-1d2c3b4a5f60";
/// Ends every text of a hook input that a test fires, so that any of them can be found wherever
/// it was written.
const PRIVATE: &str = "zq-private-text";
/// The members of a hook input that hold somebody's own words.
const PRIVATE_MEMBERS: [&str; 9] = [
    "command",
    "description",
    "last_assistant_message",
    "message",
    "plan",
    "prompt",
    "question",
    "task_description",
    "task_subject",
];
const PATIENCE: Duration = Duration::from_secs(10);
/// How long the hook of an interrupt may hold up the terminal.
const INTERRUPT_LIMIT: Duration = Duration::from_millis(1500);
const NOT_FOUND: &str = "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";

/// The recorded hook input called `name`, with its texts marked as private.
fn sample(name: &str) -> Value {
    let mut input = hook_sample(name);
    mark(&mut input);
    input
}

fn mark(value: &mut Value) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                match member {
                    Value::String(text) if PRIVATE_MEMBERS.contains(&name.as_str()) => {
                        *text = format!("{text} {PRIVATE}");
                    }
                    _ => mark(member),
                }
            }
        }
        Value::Array(elements) => elements.iter_mut().for_each(mark),
        _ => {}
    }
}

/// Asserts that neither the event log nor a stored board holds a text of a hook input.
fn assert_nothing_private(world: &LinkedWorld) {
    let mut files = vec![world.board.state_file("events.jsonl")];
    files.extend(
        board_names(world)
            .iter()
            .map(|sid| world.board.board_file(sid)),
    );
    for file in files {
        // A test may end with no event ever taken, and so with no log.
        let written = fs::read_to_string(&file).unwrap_or_default();
        assert!(!written.contains(PRIVATE), "{}: {written}", file.display());
    }
}

/// The session ids that have a board, in order.
fn board_names(world: &LinkedWorld) -> Vec<String> {
    let Ok(boards) = fs::read_dir(world.board.state().join("boards")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = boards
        .filter_map(|entry| {
            let name = entry.expect("a board").file_name();
            name.to_str()?.strip_suffix(".json").map(str::to_owned)
        })
        .collect();
    names.sort();
    names
}

fn board_json(world: &LinkedWorld, sid: &str) -> Value {
    let text = fs::read(world.board.board_file(sid)).expect("the board file");
    serde_json::from_slice(&text).expect("a JSON board")
}

/// The derived state the page shows for `sid`.
fn derived(world: &LinkedWorld, sid: &str) -> Value {
    world.board.page_session(sid)["derivedState"].clone()
}

#[track_caller]
fn assert_state(world: &LinkedWorld, sid: &str, state: &str, reason: &str) {
    let derived = derived(world, sid);
    assert_eq!(
        (derived["state"].as_str(), derived["reason"].as_str()),
        (Some(state), Some(reason)),
        "{derived}"
    );
}

/// Asserts that the page shows `sid` linked to its session host and running.
#[track_caller]
fn assert_linked_and_live(world: &LinkedWorld, sid: &str) {
    let shown = world.board.page_session(sid);
    assert_eq!(
        (&shown["controllable"], &shown["live"]),
        (&json!(true), &json!(true)),
        "{shown}"
    );
}

fn holds_lifeline(world: &LinkedWorld, sid: &str) -> bool {
    let file = Store::new(world.board.state()).lifeline_file(sid);
    is_live(&file).expect("the lifeline is probed")
}

/// How many lifeline processes of `sid` run for this board.
fn lifelines(world: &LinkedWorld, sid: &str) -> usize {
    world.board.lifeline_processes(sid).len()
}

/// Waits until exactly one process holds the lifeline of `sid`; one started beside it gives up.
fn assert_one_lifeline(world: &LinkedWorld, sid: &str) {
    assert!(
        wait_until(PATIENCE, || holds_lifeline(world, sid)
            && lifelines(world, sid) == 1),
        "{} lifelines of {sid}",
        lifelines(world, sid)
    );
}

fn assert_lifeline_ends(world: &LinkedWorld, sid: &str) {
    assert!(
        wait_until(PATIENCE, || !holds_lifeline(world, sid)
            && lifelines(world, sid) == 0),
        "{sid} still has a lifeline"
    );
}

fn restart(board: &Board) {
    board.stop_serving();
    board.start_serving();
}

/// Restarts the server and asserts that it shows the stored state at once, without the "now"
/// that it only held in memory.
#[track_caller]
fn assert_state_survives_a_restart(world: &LinkedWorld, sid: &str) {
    let before = derived(world, sid);
    assert!(before.is_object(), "{before}");

    restart(&world.board);

    assert_eq!(derived(world, sid), before);
    let mut stored = board_json(world, sid)["session"]["derivedState"].clone();
    let dialogs = stored
        .as_object_mut()
        .expect("a stored state")
        .remove("openDialogs");
    assert_eq!(dialogs.is_some(), before["state"] == "blocked");
    assert_eq!(stored, before);
    let shown = world.board.page_session(sid);
    assert!(shown.get("derivedNow").is_none(), "{shown}");
}

#[test]
fn a_restarted_server_shows_the_stored_state_and_goes_on_from_it() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    let sid = session.sid.clone();
    session.start();

    session.fire(sample("UserPromptSubmit--plain"));
    session.fire(sample("PreToolUse--bash-description"));
    let turn_started_at = derived(&world, &sid)["turnStartedAt"].clone();
    assert_state_survives_a_restart(&world, &sid);
    session.fire(sample("Stop--plain"));
    assert_state(&world, &sid, "your_turn", "finished");
    assert_eq!(derived(&world, &sid)["turnStartedAt"], turn_started_at);

    assert_state_survives_a_restart(&world, &sid);
    session.fire(sample("UserPromptSubmit--plain"));
    assert_state(&world, &sid, "working", "prompt");

    session.fire(sample("PreToolUse--ask-user-question"));
    session.fire(sample("PermissionRequest--ask-user-question"));
    assert_state(&world, &sid, "blocked", "question");
    assert_state_survives_a_restart(&world, &sid);
    // It may be a call that runs beside the question's.
    session.fire(sample("PreToolUse--bash-description"));
    assert_state(&world, &sid, "blocked", "question");
    session.fire(sample("PostToolUse--ask-user-question-answered"));
    assert_state(&world, &sid, "working", "call");

    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn a_session_launched_with_the_server_down_is_linked_by_its_first_event() {
    let world = hooked_world();
    world.board.stop_serving();
    let session = HookedSession::launch(&world, "api", Location::Host);
    let sid = session.sid.clone();

    session.fire(sample("SessionStart--startup"));
    assert!(!world.board.answers(), "a hook started a server");
    world.board.start_serving();
    assert_eq!(board_names(&world), Vec::<String>::new());

    session.fire(sample("UserPromptSubmit--plain"));

    assert_state(&world, &sid, "working", "prompt");
    assert_eq!(board_json(&world, &sid)["link"]["name"], "api");
    assert_one_lifeline(&world, &sid);
    assert_linked_and_live(&world, &sid);
    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn two_first_events_at_once_leave_one_link_and_one_lifeline() {
    let world = hooked_world();
    world.board.stop_serving();
    let session = HookedSession::launch(&world, "api", Location::Host);
    let sid = session.sid.clone();
    world.board.start_serving();

    session.fire_at_once(vec![
        sample("UserPromptSubmit--plain"),
        sample("PreToolUse--bash-description"),
    ]);

    assert_eq!(board_names(&world), [sid.as_str()]);
    assert_eq!(board_json(&world, &sid)["link"]["name"], "api");
    let mut taken: Vec<String> = world
        .board
        .events(Some("session_event"))
        .iter()
        .filter_map(|entry| entry["hook_event"].as_str().map(str::to_owned))
        .collect();
    taken.sort();
    assert_eq!(taken, ["PreToolUse", "UserPromptSubmit"]);
    let shown = world.board.page_session(&sid);
    assert_eq!(shown["derivedState"]["state"], "working", "{shown}");
    assert!(shown["derivedNow"]["text"].is_string(), "{shown}");
    assert_one_lifeline(&world, &sid);
    assert_linked_and_live(&world, &sid);
    assert_nothing_private(&world);
    session.quit();
}

/// Takes a session through a turn and a `/clear`, and gives the id it had before.
fn clear(world: &LinkedWorld, session: &mut HookedSession<'_>) -> String {
    session.fire(sample("SessionEnd--clear"));
    let old = std::mem::replace(&mut session.sid, CLEARED_SID.to_owned());
    session.fire(sample("SessionStart--clear"));

    assert_state(world, CLEARED_SID, "your_turn", "started");
    assert_eq!(board_json(world, CLEARED_SID)["link"]["name"], "api");
    assert_one_lifeline(world, CLEARED_SID);
    assert_linked_and_live(world, CLEARED_SID);
    assert_lifeline_ends(world, &old);
    old
}

/// What a link move took from the boards of other session ids, as the event log has it.
fn released(world: &LinkedWorld) -> Vec<Value> {
    world
        .board
        .events(Some("registration"))
        .into_iter()
        .filter_map(|mut entry| entry.get_mut("released").map(Value::take))
        .collect()
}

/// Fires events of the old id of a cleared session and asserts that they change nothing.
fn assert_late_events_are_dropped(world: &LinkedWorld, session: &HookedSession<'_>, old: &str) {
    let boards = board_names(world);
    let stored = |world: &LinkedWorld| -> Vec<Value> {
        boards.iter().map(|sid| board_json(world, sid)).collect()
    };
    let before = stored(world);
    let logged = world.board.events(None);

    session.fire_for(sample("UserPromptSubmit--plain"), old);
    session.fire_for(sample("PreToolUse--bash-description"), old);
    session.fire_for(sample("Stop--plain"), old);

    assert_eq!(board_names(world), boards);
    assert_eq!(stored(world), before);
    assert_eq!(world.board.events(None), logged);
    assert_one_lifeline(world, CLEARED_SID);
    assert_linked_and_live(world, CLEARED_SID);
    assert!(!holds_lifeline(world, old), "{old} has a lifeline again");
}

#[test]
fn a_clear_moves_the_state_to_the_new_id_and_drops_late_events_of_the_old_one() {
    let world = hooked_world();
    let mut session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    session.fire(sample("Stop--plain"));

    let old = clear(&world, &mut session);

    assert_eq!(board_names(&world), [CLEARED_SID]);
    assert_eq!(
        released(&world),
        [json!([{"session": old, "board": "deleted"}])]
    );
    session.fire(sample("UserPromptSubmit--plain"));
    assert_state(&world, CLEARED_SID, "working", "prompt");
    assert_late_events_are_dropped(&world, &session, &old);
    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn a_clear_keeps_an_old_board_with_an_item_and_drops_late_events_for_it() {
    let world = hooked_world();
    let mut session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    world.board.item(
        &session.sid,
        "act",
        &json!({"kind": "action", "title": "a"}),
    );

    let old = clear(&world, &mut session);

    let kept = board_json(&world, &old);
    assert!(kept["items"]["act"].is_object(), "{kept}");
    assert!(kept.get("link").is_none(), "{kept}");
    assert!(kept["session"].get("derivedState").is_none(), "{kept}");
    assert_eq!(
        released(&world),
        [json!([{"session": old, "board": "kept"}])]
    );
    assert_late_events_are_dropped(&world, &session, &old);
    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn a_clear_that_was_not_reported_is_made_up_for_by_the_next_event() {
    let world = hooked_world();
    let mut session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    // Neither the end of the old id nor the start of the new one arrives, so the old board still
    // holds its derived state.
    let old = std::mem::replace(&mut session.sid, CLEARED_SID.to_owned());

    session.fire(sample("UserPromptSubmit--plain"));

    assert_eq!(board_names(&world), [CLEARED_SID]);
    assert_state(&world, CLEARED_SID, "working", "prompt");
    assert_one_lifeline(&world, CLEARED_SID);
    assert_linked_and_live(&world, CLEARED_SID);
    assert_lifeline_ends(&world, &old);
    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn the_end_of_a_session_and_a_subagents_event_never_register() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);

    session.fire(sample("SessionEnd--exit"));
    for name in [
        "SessionStart--startup",
        "SessionEnd--exit",
        "PreToolUse--bash--subagent",
        "PermissionRequest--bash--subagent",
        "SubagentStop--general-purpose--subagent",
    ] {
        session.fire(by_agent(sample(name), AGENT));
    }

    assert_eq!(board_names(&world), Vec::<String>::new());
    assert_eq!(world.board.events(None), Vec::<Value>::new());
    // The session could have registered: an event of its own does.
    session.fire(sample("UserPromptSubmit--plain"));
    assert_eq!(board_names(&world), [session.sid.as_str()]);
    assert_one_lifeline(&world, &session.sid);
    assert_nothing_private(&world);
    session.quit();
}

/// Launches another session as `name` that resumes `old`, the id a `/clear` left behind.
fn resume<'a>(world: &'a LinkedWorld, name: &str, old: &str) -> HookedSession<'a> {
    let mut resumed = HookedSession::launch(world, name, Location::Host);
    old.clone_into(&mut resumed.sid);
    resumed.fire(sample("SessionStart--resume"));
    resumed
}

/// The old session ids the page is told to leave, each with the id to go to.
fn moved(world: &LinkedWorld) -> Value {
    world.board.api("GET", "board", None)["moved"].take()
}

/// Asserts that the events of a resumed id are taken and that the page is not sent away from it.
fn assert_events_are_taken_again(world: &LinkedWorld, resumed: &HookedSession<'_>) {
    resumed.fire(sample("UserPromptSubmit--plain"));

    assert_state(world, &resumed.sid, "working", "prompt");
    assert_eq!(moved(world).get(&resumed.sid), None);
    assert_one_lifeline(world, &resumed.sid);
    assert_linked_and_live(world, &resumed.sid);
}

#[test]
fn an_id_left_by_a_clear_and_resumed_beside_it_is_heard_again() {
    let world = hooked_world();
    let mut session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    let old = clear(&world, &mut session);
    assert_eq!(moved(&world)[&old], CLEARED_SID);

    let resumed = resume(&world, "api2", &old);

    assert_events_are_taken_again(&world, &resumed);
    assert_linked_and_live(&world, CLEARED_SID);
    assert_nothing_private(&world);
    resumed.quit();
    session.quit();
}

#[test]
fn an_id_left_by_a_clear_and_resumed_after_the_session_quit_is_heard_again() {
    let world = hooked_world();
    let mut session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    let old = clear(&world, &mut session);
    session.quit();
    assert_lifeline_ends(&world, CLEARED_SID);
    assert_eq!(moved(&world)[&old], CLEARED_SID);

    let resumed = resume(&world, "api", &old);

    assert_events_are_taken_again(&world, &resumed);
    assert_nothing_private(&world);
    resumed.quit();
}

/// The name of the session host that the board has session `sid` linked to.
fn linked_name(world: &LinkedWorld, sid: &str) -> Value {
    board_json(world, sid)["link"]["name"].clone()
}

#[test]
fn a_session_with_a_board_that_ended_and_is_started_again_is_live_under_its_new_host() {
    for name in ["api", "api2"] {
        let world = hooked_world();
        let session = HookedSession::launch(&world, "api", Location::Host);
        let sid = session.sid.clone();
        session.start();
        session.fire(sample("UserPromptSubmit--plain"));
        world
            .board
            .item(&sid, "act", &json!({"kind": "action", "title": "a"}));

        session.fire(sample("SessionEnd--exit"));
        assert_eq!(world.board.page_session(&sid)["live"], false);
        session.quit();

        let resumed = resume(&world, name, &sid);
        resumed.wait_for_lifeline();

        assert_linked_and_live(&world, &sid);
        assert_eq!(linked_name(&world, &sid), name);
        assert_events_are_taken_again(&world, &resumed);
        assert!(board_json(&world, &sid)["items"]["act"].is_object());
        assert_nothing_private(&world);
        resumed.quit();
    }
}

#[test]
fn the_end_of_a_session_is_recorded_with_the_server_not_running() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    world.board.stop_serving();

    session.fire(sample("SessionEnd--exit"));

    assert!(!holds_lifeline(&world, &session.sid));
    world.board.start_serving();
    assert_eq!(world.board.page_session(&session.sid)["live"], false);
    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn the_start_and_the_end_of_a_subagent_or_a_nested_claude_change_neither_link_nor_lifeline() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    let link = board_json(&world, &session.sid)["link"].clone();
    let registrations = world.board.events(Some("registration"));

    for name in ["SessionStart--startup", "SessionEnd--exit"] {
        session.fire(by_agent(sample(name), AGENT));
        session.fire_nested(sample(name), &session.sid);
        session.fire_nested(sample(name), CLEARED_SID);
    }

    assert_eq!(board_names(&world), [session.sid.as_str()]);
    assert_eq!(board_json(&world, &session.sid)["link"], link);
    assert_eq!(world.board.events(Some("registration")), registrations);
    assert_one_lifeline(&world, &session.sid);
    assert_linked_and_live(&world, &session.sid);
    assert_nothing_private(&world);
    session.quit();
}

/// Posts an event as the `event` command does, for one that no hook can be made to send.
fn post_event(world: &LinkedWorld, sid: &str, name: &str, event: &str, at: Timestamp) -> Value {
    world.board.api(
        "POST",
        &format!("sessions/{sid}/events"),
        Some(&json!({"name": name, "event": event, "at": format_millis(at)})),
    )["result"]
        .take()
}

#[test]
fn an_event_under_another_name_changes_nothing_and_is_not_logged() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    let sid = session.sid.clone();
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    let stored = board_json(&world, &sid);
    let shown = derived(&world, &sid);
    let logged = world.board.events(None);

    for event in ["Stop", "SessionEnd", "Interrupt"] {
        let result = post_event(&world, &sid, "other", event, Timestamp::now());
        assert_eq!(result, "dropped", "{event}");
    }

    assert_eq!(board_json(&world, &sid), stored);
    assert_eq!(derived(&world, &sid), shown);
    assert_eq!(world.board.events(None), logged);
    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn a_late_turn_end_leaves_a_question_asked_after_it_open() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    let sid = session.sid.clone();
    session.start();
    session.fire(sample("UserPromptSubmit--plain"));
    let turn_ended_at = Timestamp::now();
    // Times are sent to the millisecond, and the question has to be the later one.
    thread::sleep(Duration::from_millis(5));
    session.fire(sample("PreToolUse--ask-user-question"));
    session.fire(sample("PermissionRequest--ask-user-question"));
    let blocked = derived(&world, &sid);

    let result = post_event(&world, &sid, "api", "Stop", turn_ended_at);

    assert_eq!(result, "taken");
    assert_state(&world, &sid, "blocked", "question");
    assert_eq!(derived(&world, &sid), blocked);
    session.fire(sample("Stop--plain"));
    assert_state(&world, &sid, "your_turn", "finished");
    assert_nothing_private(&world);
    session.quit();
}

/// Takes the port of a stopped board and hands every connection to `serve`, on a thread of its
/// own. Gives the listener, which lets go of the port when it is dropped, and the count of the
/// connections.
fn listen_in_place_of(board: &Board, serve: fn(TcpStream)) -> (Listening, Arc<AtomicUsize>) {
    board.stop_serving();
    let mut bound = None;
    wait_until(PATIENCE, || {
        // The condition is asked once more after it held, so a bound listener is kept.
        bound = bound
            .take()
            .or_else(|| TcpListener::bind(("127.0.0.1", board.port)).ok());
        bound.is_some()
    });
    let listener = bound.expect("the port of the stopped server");
    let connections = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&connections);
    let listening = Listening::start(listener, move |stream| {
        counted.fetch_add(1, Ordering::SeqCst);
        thread::spawn(move || serve(stream));
    });
    (listening, connections)
}

/// Answers a request as a server without the route does.
fn answer_not_found(stream: TcpStream) {
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok_and(|read| read > 0) && line != "\r\n" {
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        line.clear();
    }
    // A client that has gone needs no answer.
    let _ = reader.read_exact(&mut vec![0; length]);
    let _ = reader.into_inner().write_all(NOT_FOUND.as_bytes());
}

/// Reads whatever comes and never answers, until the client gives up.
fn never_answer(mut stream: TcpStream) {
    let _ = std::io::copy(&mut stream, &mut std::io::sink());
}

/// A turn of a session, from its start to its end. `fire` asserts that each hook succeeds and
/// says nothing.
fn run_a_turn(session: &HookedSession<'_>) {
    for name in [
        "SessionStart--startup",
        "UserPromptSubmit--plain",
        "PreToolUse--bash-description",
        "PermissionRequest--bash",
        "Stop--plain",
        "Interrupt--esc-during-bash",
        "SessionEnd--exit",
    ] {
        session.fire(sample(name));
    }
}

#[test]
fn hooks_are_silent_against_a_server_without_the_route_and_a_stopped_one() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();

    world.board.stop_serving();
    run_a_turn(&session);
    assert!(!world.board.answers(), "a hook started a server");

    let (_listening, connections) = listen_in_place_of(&world.board, answer_not_found);
    run_a_turn(&session);
    assert!(connections.load(Ordering::SeqCst) > 0, "no event was sent");

    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn an_interrupt_is_over_in_time_against_a_server_that_never_answers() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    let (_listening, connections) = listen_in_place_of(&world.board, never_answer);

    let fired = Instant::now();
    session.fire(sample("Interrupt--esc-during-bash"));

    let took = fired.elapsed();
    assert!(took < INTERRUPT_LIMIT, "{took:?}");
    assert!(connections.load(Ordering::SeqCst) > 0, "no event was sent");
    assert_nothing_private(&world);
    session.quit();
}

#[test]
fn the_texts_of_events_are_in_neither_the_event_log_nor_a_board() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    let sid = session.sid.clone();
    session.start();

    for name in [
        "UserPromptSubmit--plain",
        "PreToolUse--bash-description",
        "PermissionRequest--bash",
        "PreToolUse--ask-user-question",
        "PermissionRequest--ask-user-question",
        "Notification--ask-user-question",
        "PostToolUse--ask-user-question-answered",
        "PreToolUse--exit-plan-mode-no-write",
        "PermissionRequest--exit-plan-mode-no-write",
        "PostToolUse--exit-plan-mode-approved-no-write",
        "PreToolUse--agent-description",
        "TaskCreated--plain",
        "TaskCompleted--plain",
        "StopFailure--server-error",
        "UserPromptSubmit--background-task-report",
        "Stop--background-task",
        "Stop--multi-paragraph",
    ] {
        session.fire(sample(name));
    }

    // The marked texts did arrive: the latest of them is what the session is doing now.
    let shown = world.board.page_session(&sid);
    assert!(
        shown["derivedNow"]["text"]
            .as_str()
            .is_some_and(|text| text.ends_with(PRIVATE)),
        "{shown}"
    );
    assert_ne!(
        world.board.events(Some("session_event")),
        Vec::<Value>::new()
    );
    assert_eq!(board_names(&world), [sid]);
    assert_nothing_private(&world);
    session.quit();
}
