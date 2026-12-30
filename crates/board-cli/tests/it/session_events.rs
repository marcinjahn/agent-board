//! Session events along the whole path: a real board server, sessions from the real launcher, and
//! a stand-in program that runs the hook commands it was given, which run the real `event`
//! command with recorded hook inputs.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;

use crate::pty::{HookedSession, LinkedWorld, Location, by_agent, hook_sample, hooked_world};
use serde_json::{Value, json};

const AGENT: &str = "a9ed25fbb53bda512";
/// What `PreToolUse--bash-description` says its call is for.
const CALL: &str = "Print current date and time";

/// The session as the page gets it.
fn shown(world: &LinkedWorld, session: &HookedSession<'_>) -> Value {
    world.board.page_session(&session.sid)
}

/// Asserts the derived state and its reason, and gives the whole of it.
#[track_caller]
fn assert_state(
    world: &LinkedWorld,
    session: &HookedSession<'_>,
    state: &str,
    reason: &str,
) -> Value {
    let derived = shown(world, session)["derivedState"].clone();
    assert_eq!(
        (derived["state"].as_str(), derived["reason"].as_str()),
        (Some(state), Some(reason)),
        "{derived}"
    );
    derived
}

/// The entries of the event log that record a session event.
fn logged_events(world: &LinkedWorld) -> Vec<Value> {
    fs::read_to_string(world.board.state_file("events.jsonl"))
        .expect("the event log")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("a JSON entry"))
        .filter(|entry| entry["event"] == "session_event")
        .collect()
}

fn board_file(world: &LinkedWorld, sid: &str) -> Value {
    let path = world.board.state_file(&format!("boards/{sid}.json"));
    serde_json::from_slice(&fs::read(path).expect("the board file")).expect("a JSON board")
}

/// Start, prompt, a call, turn end and session end, with what the board shows after each.
fn run_a_turn(world: &LinkedWorld, session: &HookedSession<'_>) {
    session.start();
    let started = assert_state(world, session, "your_turn", "started");
    assert!(started.get("turnStartedAt").is_none(), "{started}");
    let linked = shown(world, session);
    assert_eq!(linked["controllable"], true, "{linked}");
    assert_eq!(linked["live"], true, "{linked}");
    assert!(linked.get("derivedNow").is_none(), "{linked}");

    session.fire(hook_sample("UserPromptSubmit--plain"));
    let prompted = assert_state(world, session, "working", "prompt");
    assert_eq!(prompted["turnStartedAt"], prompted["since"]);

    session.fire(hook_sample("PreToolUse--bash-description"));
    assert_eq!(assert_state(world, session, "working", "prompt"), prompted);
    assert_eq!(shown(world, session)["derivedNow"]["text"], CALL);

    session.fire(hook_sample("Stop--plain"));
    let finished = assert_state(world, session, "your_turn", "finished");
    assert_eq!(finished["turnStartedAt"], prompted["turnStartedAt"]);
}

fn end(world: &LinkedWorld, session: &HookedSession<'_>) {
    session.fire(hook_sample("SessionEnd--exit"));

    let ended = shown(world, session);
    assert!(ended.get("derivedState").is_none(), "{ended}");
    assert!(ended.get("derivedNow").is_none(), "{ended}");
    let stored = board_file(world, &session.sid);
    assert!(stored["session"].get("derivedState").is_none(), "{stored}");
}

#[test]
fn a_host_session_shows_its_turns_with_nothing_written_by_the_session() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);

    run_a_turn(&world, &session);

    let stored = board_file(&world, &session.sid);
    for written in ["title", "state", "now", "goal"] {
        assert!(stored["session"].get(written).is_none(), "{stored}");
    }
    assert_eq!(stored["items"], json!({}), "{stored}");
    let events: Vec<Value> = logged_events(&world)
        .into_iter()
        .map(|entry| entry["hook_event"].clone())
        .collect();
    assert_eq!(
        events,
        ["SessionStart", "UserPromptSubmit", "PreToolUse", "Stop"]
    );
    end(&world, &session);
    session.quit();
}

#[test]
fn a_cage_session_reports_with_nothing_but_the_values_on_its_hook_commands() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "caged", Location::Cage);
    assert!(!session.environment_names_the_board());

    run_a_turn(&world, &session);

    end(&world, &session);
    session.quit();
}

/// Raises a question whose call fails, which has no event of its own.
fn ask_in_vain(session: &HookedSession<'_>, agent: Option<&str>) {
    for name in [
        "PreToolUse--ask-user-question",
        "PermissionRequest--ask-user-question",
    ] {
        let input = hook_sample(name);
        session.fire(match agent {
            Some(agent) => by_agent(input, agent),
            None => input,
        });
    }
}

#[test]
fn a_question_that_failed_blocks_until_its_own_thread_ends_its_turn() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(hook_sample("UserPromptSubmit--plain"));

    ask_in_vain(&session, None);
    assert_state(&world, &session, "blocked", "question");
    session.fire(hook_sample("Stop--plain"));
    assert_state(&world, &session, "your_turn", "finished");

    session.fire(hook_sample("UserPromptSubmit--plain"));
    ask_in_vain(&session, Some(AGENT));
    assert_state(&world, &session, "blocked", "question");
    session.fire(hook_sample("Stop--plain"));
    assert_state(&world, &session, "blocked", "question");
    session.fire(by_agent(
        hook_sample("SubagentStop--general-purpose--subagent"),
        AGENT,
    ));
    assert_state(&world, &session, "your_turn", "finished");
    session.quit();
}

#[test]
fn a_question_a_plan_and_a_permission_prompt_block_until_they_are_answered() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(hook_sample("UserPromptSubmit--plain"));

    session.fire(hook_sample("PreToolUse--ask-user-question"));
    session.fire(hook_sample("PermissionRequest--ask-user-question"));
    session.fire(hook_sample("Notification--ask-user-question"));
    assert_state(&world, &session, "blocked", "question");
    session.fire(hook_sample("PostToolUse--ask-user-question-answered"));
    assert_state(&world, &session, "working", "prompt");

    session.fire(hook_sample("PreToolUse--exit-plan-mode-no-write"));
    session.fire(hook_sample("PermissionRequest--exit-plan-mode-no-write"));
    session.fire(hook_sample("Notification--plan-approval"));
    assert_state(&world, &session, "blocked", "plan");
    session.fire(hook_sample("PostToolUse--exit-plan-mode-approved-no-write"));
    assert_state(&world, &session, "working", "prompt");

    session.fire(hook_sample("PreToolUse--bash-description"));
    session.fire(hook_sample("PermissionRequest--bash"));
    session.fire(hook_sample(
        "Notification--permission-prompt-while-hook-waits",
    ));
    let blocked = assert_state(&world, &session, "blocked", "permission");
    session.fire(hook_sample("UserPromptSubmit--queued-at-permission-prompt"));
    assert_eq!(
        assert_state(&world, &session, "blocked", "permission"),
        blocked
    );
    session.fire(hook_sample("PreToolUse--bash-description"));
    assert_state(&world, &session, "working", "prompt");
    session.quit();
}

#[test]
fn an_interrupt_and_an_error_end_the_turn_and_a_background_task_keeps_it_going() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();

    session.fire(hook_sample("UserPromptSubmit--plain"));
    session.fire(hook_sample("PreToolUse--bash-description"));
    session.fire(hook_sample("Interrupt--esc-during-bash"));
    assert_state(&world, &session, "your_turn", "interrupted");

    session.fire(hook_sample("UserPromptSubmit--plain"));
    session.fire(hook_sample("StopFailure--server-error"));
    let stopped = assert_state(&world, &session, "your_turn", "error");
    assert_eq!(stopped["errorKind"], "server_error");

    session.fire(hook_sample("UserPromptSubmit--plain"));
    let working = assert_state(&world, &session, "working", "prompt");
    assert_eq!(working.get("errorKind"), None);
    session.fire(hook_sample("Stop--background-task"));
    // Still the same work, so neither its reason nor its time changes.
    assert_eq!(assert_state(&world, &session, "working", "prompt"), working);
    session.fire(hook_sample("UserPromptSubmit--background-task-report"));
    assert_eq!(assert_state(&world, &session, "working", "prompt"), working);
    session.fire(hook_sample("Stop--plain"));
    assert_state(&world, &session, "your_turn", "finished");

    // With the turn over, the report of a task starts one of its own.
    session.fire(hook_sample("UserPromptSubmit--background-task-report"));
    assert_state(&world, &session, "working", "report");
    session.quit();
}

#[test]
fn a_subagents_prompt_blocks_while_the_main_session_goes_on() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    session.fire(hook_sample("UserPromptSubmit--plain"));

    session.fire(by_agent(hook_sample("PreToolUse--bash--subagent"), AGENT));
    session.fire(by_agent(
        hook_sample("PermissionRequest--bash--subagent"),
        AGENT,
    ));
    let blocked = assert_state(&world, &session, "blocked", "permission");
    session.fire(hook_sample("PreToolUse--bash-description"));
    assert_eq!(
        assert_state(&world, &session, "blocked", "permission"),
        blocked
    );
    assert_eq!(shown(&world, &session)["derivedNow"]["text"], CALL);

    session.fire(by_agent(hook_sample("PreToolUse--bash--subagent"), AGENT));
    assert_state(&world, &session, "working", "prompt");
    session.fire(by_agent(
        hook_sample("SubagentStop--general-purpose--subagent"),
        AGENT,
    ));
    assert_state(&world, &session, "working", "prompt");
    session.quit();
}

/// Fires what tells only of the work of the main session and of a subagent, and asserts that the
/// session is shown as before and that nothing of it is logged.
#[track_caller]
fn assert_task_activity_changes_nothing(world: &LinkedWorld, session: &HookedSession<'_>) {
    let state = || {
        let shown = shown(world, session);
        (shown["derivedState"].clone(), shown["derivedNow"].clone())
    };
    let before = state();
    let logged = logged_events(world);
    let call = |event: &str, tool: &str, input: Value| {
        json!({
            "hook_event_name": event,
            "tool_name": tool,
            "tool_input": input,
            "tool_use_id": "toolu_1",
            "duration_ms": 12,
        })
    };
    let read = json!({"file_path": "/p/notes.md"});
    let command = json!({"command": "ls /p"});

    for input in [
        call("PreToolUse", "Read", read.clone()),
        call("PreToolUse", "Edit", read.clone()),
        call("PostToolUse", "Edit", read),
        call("PostToolUse", "Bash", command.clone()),
        call("PostToolUseFailure", "Bash", command),
    ] {
        session.fire(input.clone());
        session.fire(by_agent(input, AGENT));
    }
    session.fire(by_agent(json!({"hook_event_name": "SubagentStart"}), AGENT));

    assert_eq!(state(), before);
    assert_eq!(logged_events(world), logged);
}

#[test]
fn what_tells_only_of_task_activity_leaves_the_state_the_dialogs_and_the_log() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "api", Location::Host);
    session.start();
    assert_task_activity_changes_nothing(&world, &session);

    session.fire(hook_sample("UserPromptSubmit--plain"));
    session.fire(hook_sample("PreToolUse--bash-description"));
    assert_state(&world, &session, "working", "prompt");
    assert_task_activity_changes_nothing(&world, &session);

    session.fire(hook_sample("PermissionRequest--bash"));
    assert_state(&world, &session, "blocked", "permission");
    assert_task_activity_changes_nothing(&world, &session);
    session.fire(hook_sample("PreToolUse--bash-description"));

    session.fire(hook_sample("PreToolUse--ask-user-question"));
    assert_state(&world, &session, "blocked", "question");
    assert_task_activity_changes_nothing(&world, &session);
    session.fire(hook_sample("PostToolUse--ask-user-question-answered"));

    session.fire(hook_sample("Stop--plain"));
    assert_state(&world, &session, "your_turn", "finished");
    assert_task_activity_changes_nothing(&world, &session);
    session.quit();
}

#[test]
fn a_nested_run_inside_the_session_sends_nothing() {
    const OTHER_SID: &str = "00000017-0000-4000-8000-000000000017";

    for location in [Location::Host, Location::Cage] {
        let world = hooked_world();
        let session = HookedSession::launch(&world, "api", location);
        session.start();
        let before = shown(&world, &session)["derivedState"].clone();
        let logged = logged_events(&world);

        // Under the session's own id an event that got through would show; under an id of its
        // own, as a real nested run has, a board must not appear either.
        for sid in [session.sid.as_str(), OTHER_SID] {
            session.fire_nested(hook_sample("SessionStart--nested-claude-p"), sid);
            session.fire_nested(hook_sample("UserPromptSubmit--print"), sid);
            session.fire_nested(hook_sample("Stop--print"), sid);
        }

        assert_eq!(
            shown(&world, &session)["derivedState"],
            before,
            "{}",
            location.text()
        );
        assert_eq!(logged_events(&world), logged, "{}", location.text());
        let other = world.board.state_file(&format!("boards/{OTHER_SID}.json"));
        assert!(!other.exists(), "{}", location.text());
        session.quit();
    }
}
