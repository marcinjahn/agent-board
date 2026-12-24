//! Mirrored items and excerpts along the whole path: a real board server, sessions from the real
//! launcher, and a stand-in program that runs the hook commands it was given, which run the real
//! `event` command with recorded hook inputs.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;
mod pty;

use std::fs;
use std::path::Path;

use board_core::time;
use jiff::Timestamp;
use pty::{HookedSession, LinkedWorld, Location, by_agent, hook_sample, hooked_world};
use serde_json::{Value, json};

const AGENT: &str = "a9ed25fbb53bda512";
/// The name the sessions are launched under.
const NAME: &str = "api";
/// What the recorded `Bash` permission request says its call is for.
const PROMPT_PURPOSE: &str = "Sleep 8 seconds then create run-allowed.txt";
/// The excerpt of the last message of `Stop--multi-paragraph`.
const EXCERPT: &str = "No. None of those words appear in this conversation, so there is nothing \
    to quote.\nThe `sleep 20` call from your last request was stopped before it ran to \
    completion, and I haven't retried it. Let me know if you want it run again.";

/// A linked session in the middle of a turn.
fn working_session(world: &LinkedWorld) -> HookedSession<'_> {
    let session = HookedSession::launch(world, NAME, Location::Host);
    session.start();
    session.fire(hook_sample("UserPromptSubmit--plain"));
    session
}

fn ask(session: &HookedSession<'_>) {
    session.fire(hook_sample("PreToolUse--ask-user-question"));
    session.fire(hook_sample("PermissionRequest--ask-user-question"));
}

fn prompt_for_bash(session: &HookedSession<'_>) {
    session.fire(hook_sample("PreToolUse--bash-description"));
    session.fire(hook_sample("PermissionRequest--bash"));
}

/// The session as the page gets it.
fn shown(world: &LinkedWorld, session: &HookedSession<'_>) -> Value {
    world.board.page_session(&session.sid)
}

/// The mirrored items of the session as the page gets them, which leaves the field out without
/// any.
fn mirrored(world: &LinkedWorld, session: &HookedSession<'_>) -> Vec<Value> {
    match shown(world, session).get("mirroredItems") {
        None => Vec::new(),
        Some(items) => {
            let items = items.as_array().expect("a list").clone();
            assert!(!items.is_empty(), "an empty list is left out");
            items
        }
    }
}

#[track_caller]
fn only_item(world: &LinkedWorld, session: &HookedSession<'_>) -> Value {
    let items = mirrored(world, session);
    assert_eq!(items.len(), 1, "{items:?}");
    items[0].clone()
}

#[track_caller]
fn latest_item(world: &LinkedWorld, session: &HookedSession<'_>) -> Value {
    mirrored(world, session).pop().expect("a mirrored item")
}

/// Asserts that `item` has exactly the fields of `expected` beside its id and opening time.
#[track_caller]
fn assert_open_item(item: &Value, expected: &Value) {
    let mut rest = item.as_object().expect("an item").clone();
    let id = rest.remove("id").expect("an id");
    assert!(
        id.as_str().is_some_and(|id| id.starts_with("dialog:")),
        "{item}"
    );
    let opened_at = rest.remove("openedAt").expect("an opening time");
    assert!(opened_at.is_string(), "{item}");
    assert_eq!(&Value::Object(rest), expected, "{item}");
}

/// Asserts that the latest item is `open` ended as `how` with `answers`, and is otherwise as it
/// was.
#[track_caller]
fn assert_ended(
    world: &LinkedWorld,
    session: &HookedSession<'_>,
    open: &Value,
    how: &str,
    answers: Option<&Value>,
) {
    let mut item = latest_item(world, session);
    let ended = item
        .as_object_mut()
        .expect("an item")
        .remove("ended")
        .expect("an ended item");
    assert_eq!(&item, open);
    assert_eq!(ended["how"], how, "{ended}");
    assert!(ended["at"].is_string(), "{ended}");
    assert_eq!(ended.get("answers"), answers, "{ended}");
}

#[track_caller]
fn assert_state(world: &LinkedWorld, session: &HookedSession<'_>, state: &str, reason: &str) {
    let derived = shown(world, session)["derivedState"].clone();
    assert_eq!(
        (derived["state"].as_str(), derived["reason"].as_str()),
        (Some(state), Some(reason)),
        "{derived}"
    );
}

#[track_caller]
fn assert_excerpt(world: &LinkedWorld, session: &HookedSession<'_>, excerpt: Option<&str>) {
    let session = shown(world, session);
    assert_eq!(
        session.get("excerpt").map(|excerpt| excerpt.as_str()),
        excerpt.map(Some),
        "{session}"
    );
}

/// All that `GET /api/board` answers, as text.
fn payload(world: &LinkedWorld) -> String {
    world.board.api("GET", "board", None).to_string()
}

/// Everything the files under `directory` hold.
fn file_texts(directory: &Path) -> String {
    let mut texts = String::new();
    for entry in fs::read_dir(directory).expect("a directory") {
        let entry = entry.expect("an entry");
        let kind = entry.file_type().expect("the kind of an entry");
        if kind.is_dir() {
            texts.push_str(&file_texts(&entry.path()));
        } else if kind.is_file() {
            let bytes = fs::read(entry.path()).expect("a file");
            texts.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    texts
}

#[track_caller]
fn assert_none_of(haystack: &str, texts: &[&str]) {
    for text in texts {
        assert!(!haystack.contains(text), "{text:?} in {haystack}");
    }
}

fn the_question() -> Value {
    json!({
        "kind": "question",
        "callId": "toolu_01Gqd1awg6e78BWTuWE85X9g",
        "questions": [{
            "question": "Red or blue?",
            "options": [
                {"label": "Red", "description": "Choose red"},
                {"label": "Blue", "description": "Choose blue"},
            ],
        }],
    })
}

#[test]
fn a_question_is_one_item_with_its_options_until_it_is_answered() {
    let world = hooked_world();
    let session = working_session(&world);

    session.fire(hook_sample("PreToolUse--ask-user-question"));
    let open = only_item(&world, &session);
    assert_open_item(&open, &the_question());

    session.fire(hook_sample("PermissionRequest--ask-user-question"));
    assert_eq!(only_item(&world, &session), open);
    session.fire(hook_sample("Notification--ask-user-question"));
    assert_eq!(only_item(&world, &session), open);

    session.fire(hook_sample("PostToolUse--ask-user-question-answered"));
    let answers = json!([{"question": "Red or blue?", "answer": "Blue"}]);
    assert_ended(&world, &session, &open, "answered", Some(&answers));
    assert_eq!(mirrored(&world, &session).len(), 1);
    session.quit();
}

#[test]
fn a_dismissed_question_ends_as_dismissed() {
    let world = hooked_world();
    let session = working_session(&world);

    // The two events of one question can arrive in either order.
    session.fire(hook_sample("PermissionRequest--ask-user-question"));
    let first = only_item(&world, &session);
    session.fire(hook_sample("PreToolUse--ask-user-question"));
    let open = only_item(&world, &session);
    assert_eq!(open["id"], first["id"]);
    assert_open_item(&open, &the_question());

    session.fire(hook_sample("Interrupt--ask-user-question-dismissed"));
    assert_ended(&world, &session, &open, "dismissed", None);
    session.quit();
}

#[test]
fn a_plan_is_one_item_without_its_text_until_it_is_approved_or_rejected() {
    const PLAN: &str = "Rewrite the importer in three steps";
    let world = hooked_world();
    let session = working_session(&world);
    let with_plan = |name: &str| {
        let mut input = hook_sample(name);
        input["tool_input"]["plan"] = json!(PLAN);
        input
    };
    let propose = || {
        session.fire(with_plan("PreToolUse--exit-plan-mode-no-write"));
        session.fire(with_plan("PermissionRequest--exit-plan-mode-no-write"));
        session.fire(hook_sample("Notification--plan-approval"));
        latest_item(&world, &session)
    };

    let approved = propose();
    assert_open_item(
        &approved,
        &json!({"kind": "plan", "callId": "toolu_01NGUohNNEbHcTebKRNGRuNX"}),
    );
    assert_eq!(mirrored(&world, &session).len(), 1);
    assert_none_of(&payload(&world), &[PLAN]);
    let mut approval = with_plan("PostToolUse--exit-plan-mode-approved-no-write");
    approval["tool_response"]["plan"] = json!(PLAN);
    session.fire(approval);
    assert_ended(&world, &session, &approved, "approved", None);
    assert_none_of(&payload(&world), &[PLAN, "woolly-wadler"]);

    let rejected = propose();
    assert_ne!(rejected["id"], approved["id"]);
    session.fire(hook_sample("Interrupt--plan-rejected-no-write"));
    assert_ended(&world, &session, &rejected, "rejected", None);
    assert_eq!(mirrored(&world, &session).len(), 2);
    session.quit();
}

#[test]
fn a_plan_rejected_with_feedback_ends_as_rejected_while_the_turn_goes_on() {
    const FEEDBACK: &str = "The feedback typed at the plan.";
    let world = hooked_world();
    let session = working_session(&world);
    session.fire(hook_sample("PreToolUse--exit-plan-mode-no-write"));
    session.fire(hook_sample("PermissionRequest--exit-plan-mode-no-write"));
    let open = only_item(&world, &session);
    assert_state(&world, &session, "blocked", "plan");

    let batch = hook_sample("PostToolBatch--plan-rejected-with-feedback");
    assert!(batch.to_string().contains(FEEDBACK));
    session.fire(batch);

    assert_ended(&world, &session, &open, "rejected", None);
    assert_state(&world, &session, "working", "prompt");
    assert_none_of(&payload(&world), &[FEEDBACK]);
    assert_none_of(&file_texts(world.board.state()), &[FEEDBACK]);
    session.fire(hook_sample("Stop--plain"));
    assert_ended(&world, &session, &open, "rejected", None);
    session.quit();
}

#[test]
fn an_allowed_command_ends_its_prompt_when_its_batch_is_over() {
    let world = hooked_world();
    let session = working_session(&world);
    prompt_for_bash(&session);
    let open = only_item(&world, &session);

    session.fire(hook_sample("PostToolBatch--bash-allowed"));

    assert_ended(&world, &session, &open, "closed", None);
    assert_state(&world, &session, "working", "prompt");
    session.quit();
}

#[test]
fn a_subagents_denied_prompt_ends_as_denied() {
    let world = hooked_world();
    let session = working_session(&world);
    session.fire(by_agent(
        hook_sample("PermissionRequest--bash--subagent"),
        AGENT,
    ));
    let open = only_item(&world, &session);

    session.fire(by_agent(
        hook_sample("PostToolBatch--bash-denied--subagent"),
        AGENT,
    ));

    assert_ended(&world, &session, &open, "denied_or_dismissed", None);
    session.quit();
}

#[test]
fn a_bash_prompt_says_what_its_call_is_for_and_ends_as_its_thread_goes_on() {
    const COMMAND: [&str; 2] = ["sleep 8 &&", "touch run-allowed.txt"];
    let world = hooked_world();
    let session = working_session(&world);
    let the_prompt = json!({"kind": "permission", "tool": "Bash", "description": PROMPT_PURPOSE});

    prompt_for_bash(&session);
    let open = only_item(&world, &session);
    assert_open_item(&open, &the_prompt);
    assert_none_of(&payload(&world), &COMMAND);

    session.fire(hook_sample("UserPromptSubmit--queued-at-permission-prompt"));
    assert_eq!(only_item(&world, &session), open);
    session.fire(hook_sample("UserPromptSubmit--background-task-report"));
    assert_eq!(only_item(&world, &session), open);
    session.fire(hook_sample("PreToolUse--bash-description"));
    assert_ended(&world, &session, &open, "closed", None);

    session.fire(hook_sample("PermissionRequest--bash"));
    let denied = latest_item(&world, &session);
    assert_open_item(&denied, &the_prompt);
    session.fire(hook_sample("Interrupt--permission-denied"));
    assert_ended(&world, &session, &denied, "denied_or_dismissed", None);

    // Allowed in the terminal, which fires nothing, and then stopped while the command runs.
    session.fire(hook_sample("UserPromptSubmit--plain"));
    prompt_for_bash(&session);
    let allowed = latest_item(&world, &session);
    assert_open_item(&allowed, &the_prompt);
    session.fire(hook_sample("Interrupt--esc-during-bash"));
    assert_ended(&world, &session, &allowed, "closed", None);
    assert_none_of(&payload(&world), &COMMAND);
    session.quit();
}

#[test]
fn a_subagents_prompt_stays_open_until_the_subagent_goes_on() {
    let world = hooked_world();
    let session = working_session(&world);

    session.fire(by_agent(hook_sample("PreToolUse--bash--subagent"), AGENT));
    session.fire(by_agent(
        hook_sample("PermissionRequest--bash--subagent"),
        AGENT,
    ));
    let open = only_item(&world, &session);
    assert_open_item(
        &open,
        &json!({
            "kind": "permission",
            "subagent": true,
            "tool": "Bash",
            "description": "Run true and print its exit code",
        }),
    );

    session.fire(hook_sample("Stop--plain"));
    assert_eq!(only_item(&world, &session), open);
    assert_state(&world, &session, "blocked", "permission");
    assert_excerpt(&world, &session, None);

    session.fire(by_agent(hook_sample("PreToolUse--bash--subagent"), AGENT));
    assert_ended(&world, &session, &open, "closed", None);
    assert_state(&world, &session, "your_turn", "finished");
    assert_excerpt(&world, &session, Some("ok"));
    session.quit();
}

#[test]
fn the_end_of_a_session_closes_its_open_item() {
    let world = hooked_world();
    let session = working_session(&world);
    ask(&session);
    let open = only_item(&world, &session);

    session.fire(hook_sample("SessionEnd--exit"));

    assert_ended(&world, &session, &open, "closed", None);
    session.quit();
}

#[test]
fn a_restarted_server_keeps_the_derived_state_and_neither_items_nor_the_excerpt() {
    let world = hooked_world();
    let session = working_session(&world);
    let restart = || {
        let derived = shown(&world, &session)["derivedState"].clone();
        world.board.stop_serving();
        world.board.start_serving();
        assert_eq!(shown(&world, &session)["derivedState"], derived);
    };

    ask(&session);
    only_item(&world, &session);
    restart();
    assert_state(&world, &session, "blocked", "question");
    assert_eq!(mirrored(&world, &session), Vec::<Value>::new());
    session.fire(hook_sample("PostToolUse--ask-user-question-answered"));
    // The turn beneath a dialog is not stored, so a restored one goes on as a call.
    assert_state(&world, &session, "working", "call");
    assert_eq!(mirrored(&world, &session), Vec::<Value>::new());

    session.fire(hook_sample("Stop--multi-paragraph"));
    assert_excerpt(&world, &session, Some(EXCERPT));
    restart();
    assert_state(&world, &session, "your_turn", "finished");
    assert_excerpt(&world, &session, None);
    session.quit();
}

#[test]
fn the_excerpt_is_shown_only_while_the_finished_turn_is() {
    let world = hooked_world();
    let session = working_session(&world);

    session.fire(hook_sample("Stop--multi-paragraph"));
    assert_excerpt(&world, &session, Some(EXCERPT));
    session.fire(hook_sample("UserPromptSubmit--plain"));
    assert_excerpt(&world, &session, None);

    session.fire(hook_sample("StopFailure--server-error"));
    assert_state(&world, &session, "your_turn", "error");
    assert_excerpt(&world, &session, None);

    session.fire(hook_sample("UserPromptSubmit--plain"));
    session.fire(hook_sample("Stop--multi-paragraph"));
    assert_excerpt(&world, &session, Some(EXCERPT));
    session.fire(hook_sample("SessionEnd--exit"));
    assert_excerpt(&world, &session, None);
    session.quit();
}

#[test]
fn dialogs_and_excerpts_are_neither_stored_nor_open_to_the_session() {
    const ANSWER: &str = "Teal, as a free answer";
    const TEXTS: [&str; 7] = [
        "Red or blue?",
        "Choose red",
        "Choose blue",
        ANSWER,
        PROMPT_PURPOSE,
        "None of those words",
        "haven't retried it",
    ];
    let world = hooked_world();
    let session = working_session(&world);
    let assert_kept_private = || {
        let shown = world.board.sb_ok(&["show", "--session", &session.sid]);
        assert_none_of(&shown, &TEXTS);
        assert_none_of(&shown, &["mirroredItems", "excerpt", "dialog:"]);
        assert_none_of(&file_texts(world.board.state()), &TEXTS);
    };

    ask(&session);
    assert_kept_private();
    let mut answered = hook_sample("PostToolUse--ask-user-question-answered");
    answered["tool_response"]["answers"]["Red or blue?"] = json!(ANSWER);
    session.fire(answered);
    assert!(payload(&world).contains(ANSWER));
    assert_kept_private();

    prompt_for_bash(&session);
    let item = latest_item(&world, &session);
    let id = item["id"].as_str().expect("an id");
    let before = shown(&world, &session);
    let written = world.board.sb(&[
        "item",
        "--session",
        &session.sid,
        id,
        &json!({"kind": "action", "title": "Allow it"}).to_string(),
    ]);
    assert!(!written.success(), "{written:?}");
    let path = format!("/api/sessions/{}/items/{id}/user", session.sid);
    let (status, reply) = world
        .board
        .http("POST", &path, Some(&json!({"done": true})))
        .expect("an answer");
    assert_eq!(status, 404, "{reply}");
    assert_eq!(shown(&world, &session), before);
    assert_kept_private();

    session.fire(hook_sample("Stop--multi-paragraph"));
    assert_excerpt(&world, &session, Some(EXCERPT));
    assert_kept_private();
    // The log did record the events whose texts it leaves out.
    assert!(file_texts(world.board.state()).contains("AskUserQuestion"));
    session.quit();
}

#[test]
fn an_event_with_a_field_the_server_does_not_know_is_taken() {
    let world = hooked_world();
    let session = working_session(&world);
    let event = json!({
        "name": NAME,
        "event": "PreToolUse",
        "at": time::format_millis(Timestamp::now()),
        "tool": "AskUserQuestion",
        "callId": "toolu_later",
        "questions": [{
            "question": "Red or blue?",
            "options": [{"label": "Red", "inventedShade": "dark"}],
            "inventedHeader": "Color",
        }],
        "inventedLater": {"values": [1, 2]},
    });

    let reply = world.board.api(
        "POST",
        &format!("sessions/{}/events", session.sid),
        Some(&event),
    );

    assert_eq!(reply, json!({"result": "taken"}));
    assert_open_item(
        &only_item(&world, &session),
        &json!({
            "kind": "question",
            "callId": "toolu_later",
            "questions": [{"question": "Red or blue?", "options": [{"label": "Red"}]}],
        }),
    );
    session.quit();
}
