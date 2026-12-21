//! The `instruction` command: the `SessionStart` hook that tells a session how to use the board.

use std::io::{self, Write};
use std::process::ExitCode;

use serde_json::json;

use crate::checkout::Checkout;
use crate::hook_input::read_valid_session_id;

/// The note every session gets, with `{sid}` standing for the session's id and `{sb}` for the
/// launcher's path.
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
/// `SessionStart` hook adds to the session's context.
///
/// A hook must not disturb its session: this prints nothing, never contacts the board server or
/// its service and exits successfully whatever goes wrong.
pub fn run() -> ExitCode {
    let entrypoint = std::env::var(ENTRYPOINT_VAR).ok();
    if let Some(output) = output(entrypoint.as_deref()) {
        // A closed standard output leaves the session without the note, nothing more.
        let _ = io::stdout().lock().write_all(output.as_bytes());
    }
    ExitCode::SUCCESS
}

/// The steps of [`run`] for a run started as `entrypoint`, each of which gives up silently by
/// returning `None`.
fn output(entrypoint: Option<&str>) -> Option<String> {
    let sid = read_valid_session_id(io::stdin().lock())?;
    if !gets_instruction(entrypoint) {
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

/// Whether a run of Claude Code started as `entrypoint` is given the instruction: every run is
/// except a headless one (`claude -p`), which has no user to owe anything to.
///
/// The variable is not documented. Should a later Claude Code drop or rename it, headless runs
/// are given the instruction again and nothing else breaks.
fn gets_instruction(entrypoint: Option<&str>) -> bool {
    entrypoint != Some(HEADLESS_ENTRYPOINT)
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

    #[test]
    fn a_headless_run_gets_no_instruction() {
        assert!(!gets_instruction(Some("sdk-cli")));
    }

    #[test]
    fn any_other_run_gets_the_instruction() {
        assert!(gets_instruction(Some("cli")));
        assert!(gets_instruction(Some("something-new")));
        assert!(gets_instruction(Some("")));
        assert!(gets_instruction(None));
    }

    #[test]
    fn a_launcher_path_that_looks_like_a_placeholder_is_left_alone() {
        let text = filled("s1", "/{sid}/bin/{sb}");

        assert!(text.contains("the board helper is `/{sid}/bin/{sb}`"));
        assert!(text.contains("\n  /{sid}/bin/{sb} session s1 <<'JSON'\n"));
    }
}
