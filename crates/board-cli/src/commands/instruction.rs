//! The `instruction` command: the `SessionStart` hook that tells a session how to use the board.

use std::io::{self, Write};
use std::process::ExitCode;

use board_session_host::pty::PROGRAM_PID_VARIABLE;
use serde_json::json;

use crate::checkout::Checkout;
use crate::hook_input::read_valid_session_id;
use crate::liveness;

/// The note every launched session gets, with `{sid}` standing for the session's id and `{sb}` for
/// the launcher's path.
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
    if let Some(output) = output(entrypoint.as_deref(), program_pid.as_deref()) {
        // A closed standard output leaves the session without the note, nothing more.
        let _ = io::stdout().lock().write_all(output.as_bytes());
    }
    ExitCode::SUCCESS
}

/// The steps of [`run`] for a run started as `entrypoint`, given `program_pid` as the program of a
/// session host, each of which gives up silently by returning `None`.
fn output(entrypoint: Option<&str>, program_pid: Option<&str>) -> Option<String> {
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
    Some(hook_output(&filled(&sid, &launcher)))
}

/// Whether a run of Claude Code started as `entrypoint` is given the instruction: only the main
/// run of a session started by `session-board launch` is, the one whose process on the host
/// (`session_pid`) is the program the session host gave its process id as `program_pid`.
///
/// A `claude` the session starts itself inherits `program_pid`, but is not that program: on the
/// host its own process is the nearest `claude`, and in a cage, where every run has the wrapper's
/// process id, a nested run has none. A headless run (`claude -p`) has no user to owe anything to.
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
        && program_pid
            .and_then(|pid| pid.parse::<u32>().ok())
            .is_some_and(|pid| pid > 0 && session_pid() == Some(pid))
}

/// The instruction for session `sid`, which tells it to call `launcher`. The launcher is filled
/// in last, so that nothing in it is read as a placeholder.
fn filled(sid: &str, launcher: &str) -> String {
    INSTRUCTION.replace("{sid}", sid).replace("{sb}", launcher)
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
        let text = filled("s1", "/{sid}/bin/{sb}");

        assert!(text.contains("the board helper is `/{sid}/bin/{sb}`"));
        assert!(text.contains("\n  /{sid}/bin/{sb} session s1 <<'JSON'\n"));
    }
}
