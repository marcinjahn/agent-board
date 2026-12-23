//! The `instruction` hook: it prints the board instruction for a valid session whose run is the
//! program a session host started (`session-board launch`) and not a headless run, and otherwise
//! prints nothing, exits successfully and never starts the board server. The test board hands the
//! binary no environment of the test run, so a `CLAUDE_CODE_ENTRYPOINT` or a program pid of the
//! run that runs the tests never reaches it, and each run is detached from the test run's
//! processes, so a `claude` running the tests is not above it.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use common::*;
use serde_json::{Value, json};
use tempfile::TempDir;

const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";
const PROGRAM_PID: &str = "CLAUDE_SESSION_BOARD_PROGRAM_PID";
/// What a cage that `session-board launch` started gives the session: the wrapper's process id on
/// the host, which is also the program's.
const IN_A_CAGE: [(&str, &str); 3] = [
    ("AGENT_CAGE", "1"),
    ("AGENT_CAGE_HOST_PID", "4242"),
    (PROGRAM_PID, "4242"),
];
const HEADLESS: (&str, &str) = ("CLAUDE_CODE_ENTRYPOINT", "sdk-cli");
const START_REASONS: [&str; 4] = ["startup", "resume", "clear", "compact"];
/// A `claude` a session host started: it runs the rest of its arguments with its own process id as
/// the program's, and exits with their status.
const LAUNCHED_CLAUDE: &str = "#!/bin/sh\nCLAUDE_SESSION_BOARD_PROGRAM_PID=$$ \"$@\"\nexit $?\n";
/// Any other `claude`: it runs the rest of its arguments and exits with their status.
const PLAIN_CLAUDE: &str = "#!/bin/sh\n\"$@\"\nexit $?\n";

/// The instruction with `{sid}` and `{sb}` in place of the session id and the launcher.
const INSTRUCTION: &str = r#"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.

- At this session's first task, before other work, create its tab with `sb session {sid}`: a JSON object on stdin, in a quoted heredoc, with `title` (short name of the work), `goal` (one sentence: what this session delivers), `state` (`working`) and `now` (what it is doing right now, one short line). Example:
  {sb} session {sid} <<'JSON'
  {"title": "...", "goal": "...", "state": "working", "now": "..."}
  JSON
  No need to mention this to the user.
- Keep `now` current at each new stage of work. Set `state` to `waiting_for_you` while blocked on the user, and to `done` (with `now` as a one-line outcome) when the work is finished; a new task sets it back to `working`.
- When the user owes this session something (a decision, an action only they can do, a PR to merge), load the `board` skill first and follow it: it adds the item and keeps a watcher for their answer on the page.
- Only this main session writes to the board. Subagents, forks included, never write to it.
- The board has no authentication: never put secrets, tokens or passwords on it."#;

/// [`INSTRUCTION`] as a session with the capability `events` is given it.
const EVENTS_INSTRUCTION: &str = r#"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.

The board tracks this session's state and activity and its pull requests by itself: do not create its tab and do not set `title`, `goal`, `state` or `now`.
- When the user owes this session something (a decision, an action only they can do), load the `board` skill first and follow it: it adds the item and keeps a watcher for their answer on the page.
- A pull request opened with `gh pr create` lists itself. List one opened another way with one call: `sb item {sid} pr-<number>` with `{"kind": "pr", "url": "<its address>"}` on stdin.
- Only this main session writes to the board. Subagents, forks included, never write to it.
- The board has no authentication: never put secrets, tokens or passwords on it."#;

/// [`INSTRUCTION`] as a session with the capabilities `events` and `pr-commands` is given it.
const PR_COMMANDS_INSTRUCTION: &str = r"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.

The board tracks this session's state and activity and its pull requests by itself: do not create its tab and do not set `title`, `goal`, `state` or `now`.
- When the user owes this session something (a decision, an action only they can do), load the `board` skill first and follow it: it adds the item and keeps a watcher for their answer on the page.
- Only this main session writes to the board. Subagents, forks included, never write to it.
- The board has no authentication: never put secrets, tokens or passwords on it.";
/// [`INSTRUCTION`] as a session with the capabilities `events` and `typing` is given it.
const TYPING_INSTRUCTION: &str = r#"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.

The board tracks this session's state and activity and its pull requests by itself: do not create its tab and do not set `title`, `goal`, `state` or `now`.
- A decision you need from the user: record it with one call, then ask in plain text, not with a question dialog:
  {sb} item {sid} <id> <<'JSON'
  {"kind": "decision", "title": "...", "options": [{"label": "..."}]}
  JSON
  `<id>` is a new short slug; leave out `options` if there are none.
- Something only the user can do: the same call with `kind` `action`. Commands they must run go in the item's `commands` (`[{"text": "..."}]`), not in prose, for a decision too.
- Their answer or tick arrives as a message from them that begins `Board:` and ends with a `[[...]]` mark needing no reply; the item closes by itself. If an action turns out not done, set its `status` to `open` again with a `note`. For all this, start no watcher and do not load the `board` skill.
- A pull request for the user to merge: load the `board` skill first and follow it, but start no watcher.
- A pull request opened with `gh pr create` lists itself. List one opened another way with one call: `sb item {sid} pr-<number>` with `{"kind": "pr", "url": "<its address>"}` on stdin.
- Only this main session writes to the board. Subagents, forks included, never write to it.
- The board has no authentication: never put secrets, tokens or passwords on it."#;

/// [`INSTRUCTION`] as a session with the capabilities `events`, `pr-commands` and `typing` is given
/// it.
const TYPING_PR_COMMANDS_INSTRUCTION: &str = r#"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.

The board tracks this session's state and activity and its pull requests by itself: do not create its tab and do not set `title`, `goal`, `state` or `now`.
- A decision you need from the user: record it with one call, then ask in plain text, not with a question dialog:
  {sb} item {sid} <id> <<'JSON'
  {"kind": "decision", "title": "...", "options": [{"label": "..."}]}
  JSON
  `<id>` is a new short slug; leave out `options` if there are none.
- Something only the user can do: the same call with `kind` `action`. Commands they must run go in the item's `commands` (`[{"text": "..."}]`), not in prose, for a decision too.
- Their answer or tick arrives as a message from them that begins `Board:` and ends with a `[[...]]` mark needing no reply; the item closes by itself. If an action turns out not done, set its `status` to `open` again with a `note`. For all this, start no watcher and do not load the `board` skill.
- Only this main session writes to the board. Subagents, forks included, never write to it.
- The board has no authentication: never put secrets, tokens or passwords on it."#;

/// [`INSTRUCTION`] as a session with the capability `typing` alone would be given it.
const TYPING_ALONE_INSTRUCTION: &str = r#"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.

- At this session's first task, before other work, create its tab with `sb session {sid}`: a JSON object on stdin, in a quoted heredoc, with `title` (short name of the work), `goal` (one sentence: what this session delivers), `state` (`working`) and `now` (what it is doing right now, one short line). Example:
  {sb} session {sid} <<'JSON'
  {"title": "...", "goal": "...", "state": "working", "now": "..."}
  JSON
  No need to mention this to the user.
- Keep `now` current at each new stage of work. Set `state` to `waiting_for_you` while blocked on the user, and to `done` (with `now` as a one-line outcome) when the work is finished; a new task sets it back to `working`.
- A decision you need from the user: record it with one call, then ask in plain text, not with a question dialog:
  {sb} item {sid} <id> <<'JSON'
  {"kind": "decision", "title": "...", "options": [{"label": "..."}]}
  JSON
  `<id>` is a new short slug; leave out `options` if there are none.
- Something only the user can do: the same call with `kind` `action`. Commands they must run go in the item's `commands` (`[{"text": "..."}]`), not in prose, for a decision too.
- Their answer or tick arrives as a message from them that begins `Board:` and ends with a `[[...]]` mark needing no reply; the item closes by itself. If an action turns out not done, set its `status` to `open` again with a `note`. For all this, start no watcher and do not load the `board` skill.
- A pull request for the user to merge: load the `board` skill first and follow it, but start no watcher.
- Only this main session writes to the board. Subagents, forks included, never write to it.
- The board has no authentication: never put secrets, tokens or passwords on it."#;
const CAPABILITIES: &str = "CLAUDE_SESSION_BOARD_CAPABILITIES";

fn input(source: &str) -> String {
    json!({"session_id": SID, "source": source, "cwd": "/tmp/x", "hook_event_name": "SessionStart"})
        .to_string()
}

fn expected_context(board: &Board, instruction: &str) -> String {
    instruction
        .replace("{sid}", SID)
        .replace("{sb}", &board.entry().display().to_string())
}

/// Two programs named `claude`, each of which runs the rest of its arguments as a process below its
/// own: one as a session host starts it, and one started any other way.
struct Claudes {
    _dir: TempDir,
    launched: PathBuf,
    plain: PathBuf,
}

impl Claudes {
    fn new() -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        let write = |name: &str, script: &str| {
            let path = dir.path().join(name).join("claude");
            fs::create_dir(dir.path().join(name)).expect("a directory of its own");
            fs::write(&path, script).expect("the stand-in is written");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                .expect("it is executable");
            path
        };
        let launched = write("launched", LAUNCHED_CLAUDE);
        let plain = write("plain", PLAIN_CLAUDE);
        Self {
            _dir: dir,
            launched,
            plain,
        }
    }
}

/// Runs `instruction` under `claudes`, outermost first, and checks what no run starts: the board
/// server or its service.
fn instruction_under(
    board: &Board,
    claudes: &[&Path],
    stdin: &str,
    env: &[(&str, &str)],
) -> Output {
    let output = board.sb_detached_under(claudes, &["instruction"], stdin, env);
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
    assert!(!board.answers());
    output
}

/// Runs `instruction` as a hook of the session's own program: on the host the `claude` a session
/// host started, in a cage (`env` holds [`IN_A_CAGE`]) the cage's `claude`.
fn launched(board: &Board, claudes: &Claudes, stdin: &str, env: &[(&str, &str)]) -> Output {
    let program = if env.contains(&("AGENT_CAGE", "1")) {
        &claudes.plain
    } else {
        &claudes.launched
    };
    instruction_under(board, &[program], stdin, env)
}

/// `env` with `more` added.
fn with(
    env: &[(&'static str, &'static str)],
    more: (&'static str, &'static str),
) -> Vec<(&'static str, &'static str)> {
    env.iter().copied().chain([more]).collect()
}

fn assert_instructed(board: &Board, output: &Output) {
    assert_instructed_with(board, output, INSTRUCTION);
}

fn assert_instructed_with(board: &Board, output: &Output, instruction: &str) {
    assert!(output.success(), "{output:?}");
    assert_eq!(output.stderr, "");
    assert!(output.stdout.ends_with("}\n"), "{:?}", output.stdout);
    let printed: Value = serde_json::from_str(&output.stdout).expect("JSON on stdout");
    assert_eq!(
        printed,
        json!({"hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": expected_context(board, instruction),
        }})
    );
}

#[test]
fn the_program_of_a_session_host_is_given_the_instruction_whatever_the_start_reason() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for source in START_REASONS {
        let output = launched(&board, &claudes, &input(source), &[]);

        assert_instructed(&board, &output);
    }
}

#[test]
fn the_instruction_is_the_same_in_a_launched_cage() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    let on_the_host = launched(&board, &claudes, &input("startup"), &[]);
    let in_a_cage = launched(&board, &claudes, &input("startup"), &IN_A_CAGE);

    assert_instructed(&board, &in_a_cage);
    assert_eq!(in_a_cage, on_the_host);
}

#[test]
fn a_session_not_started_by_a_session_host_is_given_nothing() {
    let board = Board::without_service();
    let claudes = Claudes::new();
    let cage_without_it = &IN_A_CAGE[..2];

    for source in START_REASONS {
        for output in [
            instruction_under(&board, &[&claudes.plain], &input(source), &[]),
            instruction_under(
                &board,
                &[&claudes.plain],
                &input(source),
                &[("CLAUDE_CODE_ENTRYPOINT", "cli")],
            ),
            instruction_under(&board, &[&claudes.plain], &input(source), cage_without_it),
        ] {
            assert_eq!(output, Output::of(0, ""), "{source}");
        }
    }
}

#[test]
fn a_program_pid_that_is_not_of_the_session_gives_nothing() {
    let board = Board::without_service();
    let claudes = Claudes::new();
    let another_cage = [IN_A_CAGE[0], IN_A_CAGE[1], (PROGRAM_PID, "5151")];

    for output in [
        instruction_under(
            &board,
            &[&claudes.plain],
            &input("startup"),
            &[(PROGRAM_PID, "4242")],
        ),
        instruction_under(
            &board,
            &[&claudes.plain],
            &input("startup"),
            &[(PROGRAM_PID, "")],
        ),
        instruction_under(
            &board,
            &[&claudes.plain],
            &input("startup"),
            &[(PROGRAM_PID, "x")],
        ),
        instruction_under(&board, &[&claudes.plain], &input("startup"), &another_cage),
    ] {
        assert_eq!(output, Output::of(0, ""));
    }
}

#[test]
fn a_nested_run_in_a_launched_session_is_given_nothing() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    let on_the_host = instruction_under(
        &board,
        &[&claudes.launched, &claudes.plain],
        &input("startup"),
        &[],
    );
    let in_a_cage = instruction_under(
        &board,
        &[&claudes.plain, &claudes.plain],
        &input("startup"),
        &IN_A_CAGE,
    );

    assert_eq!(on_the_host, Output::of(0, ""));
    assert_eq!(in_a_cage, Output::of(0, ""));
}

#[test]
fn a_hook_input_without_a_start_reason_or_directory_is_enough() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    let output = launched(
        &board,
        &claudes,
        &json!({"session_id": SID}).to_string(),
        &[],
    );

    assert_instructed(&board, &output);
}

#[test]
fn bad_input_prints_nothing() {
    let board = Board::without_service();
    let claudes = Claudes::new();
    let too_long = json!({"session_id": SID, "pad": "x".repeat(1 << 20)}).to_string();
    let invalid_ids = ["a/b", "a b", ".hidden", "../etc", ""]
        .map(|sid| json!({"session_id": sid, "source": "startup"}).to_string());
    let not_text = [json!(42), json!(null), json!(["s1"]), json!(true)]
        .map(|sid| json!({"session_id": sid, "source": "startup"}).to_string());

    for stdin in [
        "",
        " \n",
        "not json",
        "{",
        "[]",
        r#"[{"session_id": "s1"}"#,
        r#""s1""#,
        "null",
        r#"{"source": "startup", "cwd": "/tmp/x"}"#,
        &too_long,
    ]
    .into_iter()
    .chain(invalid_ids.iter().map(String::as_str))
    .chain(not_text.iter().map(String::as_str))
    {
        for env in [&[][..], &IN_A_CAGE] {
            let output = launched(&board, &claudes, stdin, env);

            assert_eq!(output, Output::of(0, ""), "{stdin:.60}");
        }
    }
}

#[test]
fn arguments_are_ignored() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    let output = board.sb_detached_under(
        &[&claudes.launched],
        &["instruction", "--help", "x"],
        &input("startup"),
        &[],
    );

    assert_instructed(&board, &output);
    assert_eq!(board.systemctl_calls(), Vec::<String>::new());
    assert!(!board.answers());
}

#[test]
fn a_headless_run_in_a_launched_session_is_given_nothing() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for env in [&[][..], &IN_A_CAGE] {
        for source in START_REASONS {
            let output = launched(&board, &claudes, &input(source), &with(env, HEADLESS));

            assert_eq!(output, Output::of(0, ""), "{env:?} {source}");
        }
    }
}

#[test]
fn an_interactive_run_in_a_launched_session_is_given_the_instruction() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for env in [&[][..], &IN_A_CAGE] {
        let output = launched(
            &board,
            &claudes,
            &input("startup"),
            &with(env, ("CLAUDE_CODE_ENTRYPOINT", "cli")),
        );

        assert_instructed(&board, &output);
    }
}

#[test]
fn a_run_of_an_unknown_kind_in_a_launched_session_is_given_the_instruction() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for entrypoint in ["", "SDK-CLI", "sdk-cli ", "sdk-ts", "mcp"] {
        let output = launched(
            &board,
            &claudes,
            &input("startup"),
            &[("CLAUDE_CODE_ENTRYPOINT", entrypoint)],
        );

        assert_instructed(&board, &output);
    }
}

#[test]
fn a_session_without_a_capability_that_matters_is_given_the_whole_instruction() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for names in [
        "",
        " ",
        ",",
        "unknown",
        "unknown,other",
        "EVENTS",
        "events2",
        "pr-commands",
        "unknown,pr-commands",
    ] {
        for env in [&[][..], &IN_A_CAGE] {
            let output = launched(
                &board,
                &claudes,
                &input("startup"),
                &with(env, (CAPABILITIES, names)),
            );

            assert_instructed(&board, &output);
        }
    }
}

#[test]
fn a_session_with_the_events_capability_is_not_asked_to_keep_its_tab() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for names in [
        "events",
        "events,unknown",
        "unknown,events",
        " events , unknown ",
        " unknown , events ",
    ] {
        for env in [&[][..], &IN_A_CAGE] {
            let output = launched(
                &board,
                &claudes,
                &input("startup"),
                &with(env, (CAPABILITIES, names)),
            );

            assert_instructed_with(&board, &output, EVENTS_INSTRUCTION);
        }
    }
}

#[test]
fn a_session_whose_further_commands_are_reported_is_not_told_how_to_list_a_pull_request() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for names in [
        "events,pr-commands",
        "pr-commands,events",
        " pr-commands , unknown , events ",
    ] {
        for env in [&[][..], &IN_A_CAGE] {
            let output = launched(
                &board,
                &claudes,
                &input("startup"),
                &with(env, (CAPABILITIES, names)),
            );

            assert_instructed_with(&board, &output, PR_COMMANDS_INSTRUCTION);
        }
    }
    let mentions: Vec<&str> = PR_COMMANDS_INSTRUCTION
        .lines()
        .filter(|line| {
            line.contains("pull request") || line.contains("PR") || line.contains("gh pr")
        })
        .collect();
    assert_eq!(mentions.len(), 1, "{mentions:?}");
    assert!(mentions[0].starts_with("The board tracks"), "{mentions:?}");
}

#[test]
fn the_call_the_instruction_gives_lists_a_pull_request() {
    let board = Board::serving();
    let claudes = Claudes::new();
    board.session(SID, &json!({"title": "work"}));
    let output = board.sb_detached_under(
        &[&claudes.launched],
        &["instruction"],
        &input("startup"),
        &[(CAPABILITIES, "events")],
    );
    let printed: Value = serde_json::from_str(&output.stdout).expect("JSON on stdout");
    let context = printed["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("the context");
    let quoted: Vec<&str> = context
        .lines()
        .find(|line| line.starts_with("- A pull request"))
        .expect("the line on pull requests")
        .split('`')
        .skip(1)
        .step_by(2)
        .collect();
    let [_, call, body] = quoted[..] else {
        panic!("a command, a call and its input: {quoted:?}");
    };
    let call = call.replace("<number>", "7");
    let arguments: Vec<&str> = call.split(' ').skip(1).collect();
    let address = "https://github.com/example-owner/example-repo/pull/7";

    let listed = board.sb_with(&arguments, &body.replace("<its address>", address), &[]);

    assert!(listed.success(), "{listed:?}");
    let item = board.board_item(SID, "pr-7");
    assert_eq!(item["kind"], "pr");
    assert_eq!(item["status"], "open");
    assert_eq!(item["url"], address);
}

#[test]
fn a_session_the_board_types_into_is_told_to_record_what_it_needs_and_to_start_no_watcher() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for (names, instruction) in [
        ("events,typing", TYPING_INSTRUCTION),
        ("typing,events", TYPING_INSTRUCTION),
        (" typing , unknown , events ", TYPING_INSTRUCTION),
        ("events,pr-commands,typing", TYPING_PR_COMMANDS_INSTRUCTION),
        ("typing,pr-commands,events", TYPING_PR_COMMANDS_INSTRUCTION),
        ("typing", TYPING_ALONE_INSTRUCTION),
        ("unknown,typing", TYPING_ALONE_INSTRUCTION),
    ] {
        for env in [&[][..], &IN_A_CAGE] {
            let output = launched(
                &board,
                &claudes,
                &input("startup"),
                &with(env, (CAPABILITIES, names)),
            );

            assert_instructed_with(&board, &output, instruction);
        }
    }
}

#[test]
fn the_instruction_for_typed_answers_mentions_a_watcher_only_as_something_not_to_start() {
    for instruction in [
        TYPING_INSTRUCTION,
        TYPING_PR_COMMANDS_INSTRUCTION,
        TYPING_ALONE_INSTRUCTION,
    ] {
        assert_eq!(
            instruction.matches("watcher").count(),
            instruction.matches("start no watcher").count(),
        );
        for stated in [
            r#""kind": "decision""#,
            "`kind` `action`",
            "`commands`",
            "not with a question dialog",
            "`Board:`",
            "`[[...]]`",
            "`note`",
            "do not load the `board` skill",
        ] {
            assert!(instruction.contains(stated), "{stated}");
        }
        for unsaid in ["sb watch", "keeps a watcher", "answered in the terminal"] {
            assert!(!instruction.contains(unsaid), "{unsaid}");
        }
    }
    let (_, below_the_opening) = TYPING_INSTRUCTION
        .split_once("\n\n")
        .expect("an opening paragraph");
    assert!(below_the_opening.chars().count() < 1900);
    assert!(!TYPING_PR_COMMANDS_INSTRUCTION.contains("pull request for the user to merge"));
}

#[test]
fn the_call_the_instruction_gives_records_a_decision() {
    let board = Board::serving();
    let claudes = Claudes::new();
    board.session(SID, &json!({"title": "work"}));
    let output = board.sb_detached_under(
        &[&claudes.launched],
        &["instruction"],
        &input("startup"),
        &[(CAPABILITIES, "events,typing")],
    );
    let printed: Value = serde_json::from_str(&output.stdout).expect("JSON on stdout");
    let context = printed["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("the context");
    let mut lines = context
        .lines()
        .skip_while(|line| !line.ends_with("<<'JSON'") || !line.contains(" item "));
    let call = lines.next().expect("the call");
    let body = lines.next().expect("its input");
    let arguments: Vec<String> = call
        .split_whitespace()
        .skip(1)
        .take_while(|word| *word != "<<'JSON'")
        .map(|word| word.replace("<id>", "pick-one"))
        .collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();

    let recorded = board.sb_with(&arguments, body.trim(), &[]);

    assert!(recorded.success(), "{recorded:?}");
    let item = board.board_item(SID, "pick-one");
    assert_eq!(item["kind"], "decision");
    assert_eq!(item["status"], "open");
}

#[test]
fn a_session_with_a_start_note_is_given_nothing() {
    let board = Board::without_service();
    let claudes = Claudes::new();

    for env in [&[][..], &IN_A_CAGE] {
        for names in [
            "start-note",
            "events,typing,start-note",
            "start-note,events,pr-commands,typing",
            " events , start-note , unknown ",
        ] {
            let env = with(env, (CAPABILITIES, names));
            let output = launched(&board, &claudes, &input("startup"), &env);

            assert_eq!(output, Output::of(0, ""), "{names:?}");
        }
        for names in ["start-notes", "START-NOTE", "start note"] {
            let env = with(env, (CAPABILITIES, names));
            let output = launched(&board, &claudes, &input("startup"), &env);

            assert_instructed(&board, &output);
        }
    }
}

#[test]
fn capabilities_give_nothing_to_a_run_that_gets_no_instruction() {
    let board = Board::without_service();
    let claudes = Claudes::new();
    let events = (CAPABILITIES, "events");

    let headless = launched(&board, &claudes, &input("startup"), &[events, HEADLESS]);
    let foreign_marker = instruction_under(
        &board,
        &[&claudes.plain],
        &input("startup"),
        &[events, (PROGRAM_PID, "4242")],
    );
    let nested = instruction_under(
        &board,
        &[&claudes.launched, &claudes.plain],
        &input("startup"),
        &[events],
    );

    for output in [headless, foreign_marker, nested] {
        assert_eq!(output, Output::of(0, ""));
    }
}
