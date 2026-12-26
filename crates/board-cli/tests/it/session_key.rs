//! The session key of a launched session, end to end: what the launcher gives its program, what
//! the hooks do with it, and what the user is told when the board refuses it.
//!
//! No assertion message holds a key: a failed test must not print one.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;

use board_core::config::SESSION_KEY_VARIABLE;
use board_session_host::secret::SessionKey;
use serde_json::{Value, json};

use crate::common::Output;
use crate::pty::{
    HookedSession, LAUNCH_SIZE, LinkedWorld, Location, PATIENCE, Running, Terminal, hook_sample,
    hooked_world, path_arg, report_dir, wait_until,
};

const PLACES: [Location; 2] = [Location::Host, Location::Cage];

const NOT_ITS_TERMINAL: &str = "this Claude does not run under the terminal its session key was \
                                made for, so its tab gets no link to a terminal: start it with \
                                `agent-board launch`";
const LINKED_ELSEWHERE: &str = "the board's tab of this session belongs to another terminal that \
                                still runs: end that one, then resume this session again";
const KEY_NOT_CHECKED: &str = "the board could not check this session's key just now, so its tab \
                               was left as it is: if the tab does not show this terminal after \
                               your next prompt, resume this session again";

/// What a `SessionStart` hook leaves that shows the user `sentence`.
fn shown(sentence: &str) -> Output {
    let message = json!({"systemMessage": format!("agent-board: {sentence}")});
    Output::of(0, &format!("{message}\n"))
}

fn session_key(session: &HookedSession<'_>) -> String {
    session.variable(SESSION_KEY_VARIABLE)
}

/// Whether `text` is `abs_` and 32 bytes in base64url without padding.
fn has_the_form_of_a_key(text: &str) -> bool {
    text.strip_prefix("abs_").is_some_and(|encoded| {
        encoded.len() == 43
            && encoded
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    })
}

/// What the hook that reports the recorded start `sample` of `session` leaves.
fn report_start(session: &HookedSession<'_>, sample: &str) -> Output {
    let commands = session.waited_for_commands("SessionStart");
    let command = commands
        .iter()
        .find(|command| command.contains(" event "))
        .expect("the hook that reports the start");
    session.observe(command, &start_input(sample, &session.sid))
}

fn start_input(sample: &str, sid: &str) -> String {
    let mut input = hook_sample(sample);
    input["session_id"] = json!(sid);
    input.to_string()
}

fn link(world: &LinkedWorld, sid: &str) -> Value {
    let text = fs::read_to_string(world.board.board_file(sid)).expect("the board file");
    let mut board: Value = serde_json::from_str(&text).expect("a JSON board file");
    board["link"].take()
}

/// The outcome of the last registration report and its reason, `null` without one.
fn last_outcome(world: &LinkedWorld) -> (Value, Value) {
    let mut events = world.board.events(Some("registration"));
    let mut last = events.pop().expect("a registration report");
    (last["outcome"].take(), last["reason"].take())
}

#[test]
fn each_launch_gives_its_program_a_session_key_of_its_own() {
    for location in PLACES {
        let world = hooked_world();
        let one = HookedSession::launch(&world, "one", location);
        let other = HookedSession::launch(&world, "other", location);

        let keys = [session_key(&one), session_key(&other)];

        assert!(keys.iter().all(|key| has_the_form_of_a_key(key)));
        assert!(keys[0] != keys[1], "two launches have one key");
        other.quit();
        one.quit();
    }
}

#[test]
fn a_launch_from_within_a_session_replaces_the_session_key_it_inherits() {
    let world = hooked_world();
    let outer = HookedSession::launch(&world, "outer", Location::Host);
    let inherited = session_key(&outer);
    let reports = report_dir();
    world.sandbox.stand_in(
        "claude",
        "#!/bin/sh\n\
         printenv \"$2\" >\"$1/key.part\"\n\
         mv \"$1/key.part\" \"$1/key\"\n",
    );
    let terminal = Terminal::new(LAUNCH_SIZE);
    let mut launch = world.sandbox.session_command(
        &terminal,
        [
            "launch",
            "--name",
            "inner",
            "--host",
            "--",
            path_arg(reports.path()),
            SESSION_KEY_VARIABLE,
        ],
    );
    launch.env(SESSION_KEY_VARIABLE, &inherited);

    let mut inner = Running::spawn(launch);

    let file = reports.path().join("key");
    wait_until(|| file.exists(), PATIENCE, "the inner program to start");
    let key = fs::read_to_string(file).expect("the key of the inner program");
    assert!(has_the_form_of_a_key(key.trim_end()));
    assert!(key.trim_end() != inherited, "the inherited key was kept");
    inner.wait();
    outer.quit();
}

#[test]
fn a_session_resumed_under_a_second_terminal_is_told_that_the_first_still_has_it() {
    for location in PLACES {
        let world = hooked_world();
        let first = HookedSession::launch(&world, "first", Location::Host);
        first.start();
        let second = HookedSession::launch(&world, "second", location);
        let sid = second.sid.clone();
        assert_eq!(first.sid, sid);
        let before = link(&world, &sid);
        assert_eq!(before["name"], "first");

        let refused = report_start(&second, "SessionStart--resume");

        assert_eq!(refused, shown(LINKED_ELSEWHERE));
        assert!(!refused.stdout.contains(&sid));
        assert_eq!(link(&world, &sid), before);
        assert_eq!(
            last_outcome(&world),
            (json!("refused"), json!("linked_elsewhere"))
        );
        // Any other event of the session stays silent, which `fire` checks.
        second.fire(hook_sample("UserPromptSubmit--plain"));
        assert_eq!(link(&world, &sid), before);

        first.quit();
        let accepted = report_start(&second, "SessionStart--resume");

        assert_eq!(accepted, Output::of(0, ""));
        assert_eq!(link(&world, &sid)["name"], "second");
        second.wait_for_lifeline();
        assert!(world.is_controllable_and_live(&sid));
        second.quit();
    }
}

#[test]
fn a_session_that_starts_again_under_its_own_terminal_is_told_nothing() {
    for location in PLACES {
        let world = hooked_world();
        let session = HookedSession::launch(&world, "own", location);
        session.start();

        for sample in ["SessionStart--resume", "SessionStart--clear"] {
            assert_eq!(report_start(&session, sample), Output::of(0, ""));
            assert_eq!(link(&world, &session.sid)["name"], "own");
        }
        session.quit();
    }
}

#[test]
fn a_program_outside_its_terminal_with_an_inherited_session_key_is_told_so() {
    let world = hooked_world();
    let session = HookedSession::launch(&world, "own", Location::Host);
    // This test runs under no session host of its world.
    let outside = std::process::id().to_string();
    let key = session_key(&session);

    let output = world.board.sb_detached(
        &["event", "own"],
        &start_input("SessionStart--startup", &session.sid),
        &[
            ("AGENT_CAGE", "1"),
            ("AGENT_CAGE_HOST_PID", &outside),
            ("CLAUDE_AGENT_BOARD_PROGRAM_PID", &outside),
            (SESSION_KEY_VARIABLE, &key),
        ],
    );

    assert_eq!(output, shown(NOT_ITS_TERMINAL));
    assert!(!world.board.board_file(&session.sid).exists());
    assert_eq!(
        last_outcome(&world),
        (json!("refused"), json!("not_its_terminal"))
    );
    session.quit();
}

#[test]
fn a_new_session_whose_terminal_is_silent_is_told_and_gets_its_link_with_a_later_prompt() {
    for location in PLACES {
        let world = hooked_world();
        let session = HookedSession::launch(&world, "own", location);

        session.while_silent(|| {
            let told = report_start(&session, "SessionStart--startup");

            assert_eq!(told, shown(KEY_NOT_CHECKED));
            assert_eq!(
                last_outcome(&world),
                (json!("refused"), json!("key_not_checked"))
            );
            // Any other event of the session stays silent, which `fire` checks.
            session.fire(hook_sample("UserPromptSubmit--plain"));
            assert!(!world.board.board_file(&session.sid).exists());
        });
        session.fire(hook_sample("UserPromptSubmit--plain"));

        assert_eq!(link(&world, &session.sid)["name"], "own");
        session.wait_for_lifeline();
        session.quit();
    }
}

#[test]
fn a_resumed_session_whose_terminal_was_silent_gets_its_link_when_it_is_resumed_again() {
    let world = hooked_world();
    let first = HookedSession::launch(&world, "first", Location::Host);
    first.start();
    first.quit();
    let second = HookedSession::launch(&world, "second", Location::Host);
    let resume = || report_start(&second, "SessionStart--resume");

    second.while_silent(|| assert_eq!(resume(), shown(KEY_NOT_CHECKED)));

    second.fire(hook_sample("UserPromptSubmit--plain"));
    assert_eq!(link(&world, &second.sid)["name"], "first");
    assert_eq!(resume(), Output::of(0, ""));
    assert_eq!(link(&world, &second.sid)["name"], "second");
    second.wait_for_lifeline();
    second.quit();
}

#[test]
fn a_session_key_is_in_nothing_that_is_printed_written_or_listed() {
    let world = hooked_world();
    let first = HookedSession::launch(&world, "first", Location::Host);
    first.start();
    let second = HookedSession::launch(&world, "second", Location::Host);
    let scratch = report_dir();
    let environment_file = scratch.path().join("environment");
    let input = start_input("SessionStart--startup", &first.sid);

    let mut texts = Vec::new();
    for session in [&first, &second] {
        for command in session.waited_for_commands("SessionStart") {
            let script = format!(
                "export CLAUDE_ENV_FILE='{}'; {command}",
                path_arg(&environment_file)
            );
            let output = session.observe(&script, &input);
            texts.extend([output.stdout, output.stderr]);
        }
    }
    texts.push(fs::read_to_string(&environment_file).expect("the environment file"));
    texts.extend(texts_below(world.board.state()));
    texts.extend(texts_below(world.sandbox.state()));
    texts.extend(argument_lists());

    assert_eq!(last_outcome(&world).0, "refused");
    for session in [&first, &second] {
        let text = session_key(session);
        let key = SessionKey::shown(&text).expect("a session key");
        let digest = String::from(key.digest());
        for text in &texts {
            assert!(!text.contains(key.expose()), "a text has the key");
            assert!(!text.contains(&digest), "a text has the digest");
        }
    }
    second.quit();
    // `second` has the same session id, so its end took the lifeline of `first` along.
    first.quit();
}

/// What every file below `directory` holds.
fn texts_below(directory: &Path) -> Vec<String> {
    let mut texts = Vec::new();
    for entry in fs::read_dir(directory).expect("a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            texts.extend(texts_below(&path));
        } else if path.is_file() {
            // A file that the server replaces meanwhile is gone.
            let bytes = fs::read(&path).unwrap_or_default();
            texts.push(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    texts
}

/// The arguments of every running process.
fn argument_lists() -> Vec<String> {
    fs::read_dir("/proc")
        .expect("the processes")
        .filter_map(|process| fs::read(process.ok()?.path().join("cmdline")).ok())
        .map(|line| String::from_utf8_lossy(&line).into_owned())
        .collect()
}
