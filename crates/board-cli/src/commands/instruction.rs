//! The `instruction` command: the `SessionStart` hook that tells a session how to use the board.

use std::io::{self, Write};
use std::process::ExitCode;

use board_session_host::pty::{CAPABILITIES_VARIABLE, PROGRAM_PID_VARIABLE};
use serde_json::json;

use crate::checkout::Checkout;
use crate::hook_input::read_valid_session_id;
use crate::hook_set::{EVENTS_CAPABILITY, PR_COMMANDS_CAPABILITY, TYPING_CAPABILITY};
use crate::liveness;

/// The first paragraph of the board instruction. In it and in the lines below it, `{sid}` stands
/// for the session's id and `{sb}` for the launcher's path.
const OPENING: &str = r"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.";

const CREATE_THE_TAB: &str = r#"- At this session's first task, before other work, create its tab with `sb session {sid}`: a JSON object on stdin, in a quoted heredoc, with `title` (short name of the work), `goal` (one sentence: what this session delivers), `state` (`working`) and `now` (what it is doing right now, one short line). Example:
  {sb} session {sid} <<'JSON'
  {"title": "...", "goal": "...", "state": "working", "now": "..."}
  JSON
  No need to mention this to the user."#;

const KEEP_THE_TAB_CURRENT: &str = "- Keep `now` current at each new stage of work. Set `state` to `waiting_for_you` while blocked on the user, and to `done` (with `now` as a one-line outcome) when the work is finished; a new task sets it back to `working`.";

const TRACKED_BY_THE_BOARD: &str = "The board tracks this session's state and activity and its pull requests by itself: do not create its tab and do not set `title`, `goal`, `state` or `now`.";

const WHEN_THE_USER_OWES: &str = "- When the user owes this session something (a decision, an action only they can do, a PR to merge), load the `board` skill first and follow it: it adds the item and keeps a watcher for their answer on the page.";

const WHEN_THE_USER_OWES_BESIDES_PULL_REQUESTS: &str = "- When the user owes this session something (a decision, an action only they can do), load the `board` skill first and follow it: it adds the item and keeps a watcher for their answer on the page.";

const HOW_PULL_REQUESTS_GET_LISTED: &str = r#"- A pull request opened with `gh pr create` lists itself. List one opened another way with one call: `sb item {sid} pr-<number>` with `{"kind": "pr", "url": "<its address>"}` on stdin."#;

const RECORD_A_DECISION: &str = r#"- A decision you need from the user: record it with one call, then ask in plain text, not with a question dialog:
  {sb} item {sid} <id> <<'JSON'
  {"kind": "decision", "title": "...", "options": [{"label": "..."}]}
  JSON
  `<id>` is a new short slug; leave out `options` if there are none."#;

const RECORD_AN_ACTION: &str = r#"- Something only the user can do: the same call with `kind` `action`. Commands they must run go in the item's `commands` (`[{"text": "..."}]`), not in prose, for a decision too."#;

const THE_ANSWER_ARRIVES_AS_A_MESSAGE: &str = "- Their answer or tick arrives as a message from them that begins `Board:` and ends with a `[[...]]` mark needing no reply; the item closes by itself. If an action turns out not done, set its `status` to `open` again with a `note`. For all this, start no watcher and do not load the `board` skill.";

const GET_A_PULL_REQUEST_MERGED: &str = "- A pull request for the user to merge: load the `board` skill first and follow it, but start no watcher.";

/// What takes the place of the line on what the user owes when the board can type their answer
/// into the session.
const WHEN_ANSWERS_ARE_TYPED: [&str; 4] = [
    RECORD_A_DECISION,
    RECORD_AN_ACTION,
    THE_ANSWER_ARRIVES_AS_A_MESSAGE,
    GET_A_PULL_REQUEST_MERGED,
];

const ONLY_THE_MAIN_SESSION: &str =
    "- Only this main session writes to the board. Subagents, forks included, never write to it.";

const NO_SECRETS: &str =
    "- The board has no authentication: never put secrets, tokens or passwords on it.";

/// The lines below the opening paragraph for a session without capabilities, in order.
const LINES: [&str; 5] = [
    CREATE_THE_TAB,
    KEEP_THE_TAB_CURRENT,
    WHEN_THE_USER_OWES,
    ONLY_THE_MAIN_SESSION,
    NO_SECRETS,
];

/// A change a capability makes to the lines: `line` gives way to the lines of `with`, none of
/// which drops it and several of which add to it.
struct Change {
    line: &'static str,
    with: &'static [&'static str],
}

/// What each capability that matters to the instruction changes in it. The changes are applied in
/// this order, whatever the order of the session's names, so a later one sees what an earlier one
/// left.
const CHANGES: [(&str, &[Change]); 3] = [
    (
        EVENTS_CAPABILITY,
        &[
            Change {
                line: CREATE_THE_TAB,
                with: &[TRACKED_BY_THE_BOARD],
            },
            Change {
                line: KEEP_THE_TAB_CURRENT,
                with: &[],
            },
            Change {
                line: WHEN_THE_USER_OWES,
                with: &[
                    WHEN_THE_USER_OWES_BESIDES_PULL_REQUESTS,
                    HOW_PULL_REQUESTS_GET_LISTED,
                ],
            },
        ],
    ),
    (
        TYPING_CAPABILITY,
        &[
            Change {
                line: WHEN_THE_USER_OWES,
                with: &WHEN_ANSWERS_ARE_TYPED,
            },
            Change {
                line: WHEN_THE_USER_OWES_BESIDES_PULL_REQUESTS,
                with: &WHEN_ANSWERS_ARE_TYPED,
            },
        ],
    ),
    // The further commands are the ones that open pull requests another way, so with them
    // reported the board lists every pull request by itself.
    (
        PR_COMMANDS_CAPABILITY,
        &[
            Change {
                line: HOW_PULL_REQUESTS_GET_LISTED,
                with: &[],
            },
            Change {
                line: GET_A_PULL_REQUEST_MERGED,
                with: &[],
            },
        ],
    ),
];

/// The environment variable in which Claude Code names how it was started.
const ENTRYPOINT_VAR: &str = "CLAUDE_CODE_ENTRYPOINT";

/// The value of [`ENTRYPOINT_VAR`] under `claude -p`, which is a headless run.
const HEADLESS_ENTRYPOINT: &str = "sdk-cli";

/// Prints the board instruction for the session the hook input is about, in the form a
/// `SessionStart` hook adds to the session's context, when the session was started by
/// `session-board launch`.
///
/// A hook must not disturb its session: this prints nothing, never contacts the board server or
/// its service and exits successfully whatever goes wrong.
pub fn run() -> ExitCode {
    let entrypoint = std::env::var(ENTRYPOINT_VAR).ok();
    let program_pid = std::env::var(PROGRAM_PID_VARIABLE).ok();
    let capabilities = std::env::var(CAPABILITIES_VARIABLE).unwrap_or_default();
    if let Some(output) = output(entrypoint.as_deref(), program_pid.as_deref(), &capabilities) {
        // A closed standard output leaves the session without the note, nothing more.
        let _ = io::stdout().lock().write_all(output.as_bytes());
    }
    ExitCode::SUCCESS
}

/// The steps of [`run`] for a run started as `entrypoint`, given `program_pid` as the program of a
/// session host whose capability names are `capabilities`, each of which gives up silently by
/// returning `None`.
fn output(
    entrypoint: Option<&str>,
    program_pid: Option<&str>,
    capabilities: &str,
) -> Option<String> {
    let sid = read_valid_session_id(io::stdin().lock())?;
    if !gets_instruction(entrypoint, program_pid, liveness::session_pid_on_host) {
        return None;
    }
    let launcher = Checkout::from_current_exe()
        .ok()?
        .session_board()
        .into_os_string()
        .into_string()
        .ok()?;
    Some(hook_output(&filled(
        &composed(capabilities),
        &sid,
        &launcher,
    )))
}

/// Whether a run of Claude Code started as `entrypoint` is given the instruction: only the main
/// run of a session started by `session-board launch` is ([`liveness::own_session_pid`]). A
/// headless run (`claude -p`) has no user to owe anything to.
///
/// The entrypoint variable is not documented. Should a later Claude Code drop or rename it, a
/// headless run that is the session's own program is given the instruction again and nothing else
/// breaks.
fn gets_instruction(
    entrypoint: Option<&str>,
    program_pid: Option<&str>,
    session_pid: impl FnOnce() -> Option<u32>,
) -> bool {
    entrypoint != Some(HEADLESS_ENTRYPOINT)
        && liveness::own_session_pid(program_pid, session_pid).is_some()
}

/// The instruction, not yet filled in, for a session with the comma-separated capability names of
/// `capabilities`. A name that changes nothing is ignored.
fn composed(capabilities: &str) -> String {
    let names: Vec<&str> = capabilities.split(',').map(str::trim).collect();
    let mut lines = LINES.to_vec();
    for (_, changes) in CHANGES.iter().filter(|(name, _)| names.contains(name)) {
        for change in *changes {
            if let Some(at) = lines.iter().position(|line| *line == change.line) {
                lines.splice(at..=at, change.with.iter().copied());
            }
        }
    }
    format!("{OPENING}\n\n{}", lines.join("\n"))
}

/// `instruction` for session `sid`, which tells it to call `launcher`. The launcher is filled
/// in last, so that nothing in it is read as a placeholder.
fn filled(instruction: &str, sid: &str, launcher: &str) -> String {
    instruction.replace("{sid}", sid).replace("{sb}", launcher)
}

/// What the hook prints: the JSON that adds `text` to the session's context, ending with a newline.
fn hook_output(text: &str) -> String {
    let mut output = json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": text,
        }
    })
    .to_string();
    output.push('\n');
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gets(entrypoint: Option<&str>, program_pid: Option<&str>, session: Option<u32>) -> bool {
        gets_instruction(entrypoint, program_pid, || session)
    }

    #[test]
    fn the_program_a_session_host_started_gets_the_instruction() {
        for entrypoint in [Some("cli"), Some("something-new"), Some(""), None] {
            assert!(gets(entrypoint, Some("4242"), Some(4242)), "{entrypoint:?}");
        }
    }

    #[test]
    fn a_session_no_session_host_started_gets_no_instruction() {
        assert!(!gets(Some("cli"), None, Some(4242)));
        assert!(!gets(None, None, None));
    }

    #[test]
    fn a_run_that_is_not_the_program_of_its_session_host_gets_no_instruction() {
        assert!(!gets(Some("cli"), Some("4242"), Some(5151)));
        assert!(!gets(Some("cli"), Some("4242"), None));
    }

    #[test]
    fn a_headless_run_gets_no_instruction() {
        assert!(!gets(Some("sdk-cli"), Some("4242"), Some(4242)));
        assert!(!gets(Some("sdk-cli"), None, None));
    }

    #[test]
    fn a_program_pid_must_be_a_positive_number_that_fits_u32() {
        for text in ["", "0", "-5", "12x", "x", " 7", "4.2", "4294967296"] {
            assert!(!gets(Some("cli"), Some(text), Some(0)), "{text:?}");
            assert!(!gets(Some("cli"), Some(text), Some(7)), "{text:?}");
        }
        assert!(gets(Some("cli"), Some("4294967295"), Some(u32::MAX)));
    }

    #[test]
    fn the_processes_are_looked_at_only_for_a_run_given_a_program_pid_that_is_not_headless() {
        let not_looked_at = || panic!("no need to look at the processes");

        assert!(!gets_instruction(Some("cli"), None, not_looked_at));
        assert!(!gets_instruction(Some("cli"), Some("x"), not_looked_at));
        assert!(!gets_instruction(
            Some("sdk-cli"),
            Some("4242"),
            not_looked_at
        ));
    }

    #[test]
    fn a_launcher_path_that_looks_like_a_placeholder_is_left_alone() {
        let text = filled(&composed(""), "s1", "/{sid}/bin/{sb}");

        assert!(text.contains("the board helper is `/{sid}/bin/{sb}`"));
        assert!(text.contains("\n  /{sid}/bin/{sb} session s1 <<'JSON'\n"));
    }
}
