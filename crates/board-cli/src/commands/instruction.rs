//! The `instruction` command: the `SessionStart` hook that tells a session how to use the board.

use std::io::{self, Write};
use std::process::ExitCode;

use board_session_host::pty::PROGRAM_PID_VARIABLE;

use crate::checkout::Checkout;
use crate::hook_input::read_valid_session_id;
use crate::liveness;
use crate::session_start::{adding_context, entrypoint, is_headless};

/// The first paragraph of the board instruction. In it and in the lines below it, `{sid}` stands
/// for the session's id and `{sb}` for the launcher's path.
const OPENING: &str = r"Session board: the user keeps a board for every Claude Code session they run, a local web page showing what each session is doing and what the user owes it. This session's id is `{sid}`; the board helper is `{sb}` (`sb` below). The `board` skill is the full guide.";

const CREATE_THE_TAB: &str = r#"- At this session's first task, before other work, create its tab with `sb session {sid}`: a JSON object on stdin, in a quoted heredoc, with `title` (short name of the work), `goal` (one sentence: what this session delivers), `state` (`working`) and `now` (what it is doing right now, one short line). Example:
  {sb} session {sid} <<'JSON'
  {"title": "...", "goal": "...", "state": "working", "now": "..."}
  JSON
  No need to mention this to the user."#;

const KEEP_THE_TAB_CURRENT: &str = "- Keep `now` current at each new stage of work. Set `state` to `waiting_for_you` while blocked on the user, and to `done` (with `now` as a one-line outcome) when the work is finished; a new task sets it back to `working`.";

const WHEN_THE_USER_OWES: &str = "- When the user owes this session something (a decision, an action only they can do, a PR to merge), load the `board` skill first and follow it: it adds the item and keeps a watcher for their answer on the page.";

const ONLY_THE_MAIN_SESSION: &str =
    "- Only this main session writes to the board. Subagents, forks included, never write to it.";

const NO_SECRETS: &str =
    "- The board has no authentication: never put secrets, tokens or passwords on it.";

/// The lines below the opening paragraph, in order.
const LINES: [&str; 5] = [
    CREATE_THE_TAB,
    KEEP_THE_TAB_CURRENT,
    WHEN_THE_USER_OWES,
    ONLY_THE_MAIN_SESSION,
    NO_SECRETS,
];

/// Prints the board instruction for the session the hook input is about, in the form a
/// `SessionStart` hook adds to the session's context, when the session was started by
/// `session-board launch`.
///
/// A hook must not disturb its session: this prints nothing, never contacts the board server or
/// its service and exits successfully whatever goes wrong.
pub fn run() -> ExitCode {
    let program_pid = std::env::var(PROGRAM_PID_VARIABLE).ok();
    if let Some(output) = output(entrypoint().as_deref(), program_pid.as_deref()) {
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
    Some(adding_context(&filled(&composed(), &sid, &launcher)))
}

/// Whether a run of Claude Code started as `entrypoint` is given the instruction: only the main
/// run of a session started by `session-board launch` is ([`liveness::own_session_pid`]). A
/// headless run (`claude -p`) has no user to owe anything to.
fn gets_instruction(
    entrypoint: Option<&str>,
    program_pid: Option<&str>,
    session_pid: impl FnOnce() -> Option<u32>,
) -> bool {
    !is_headless(entrypoint) && liveness::own_session_pid(program_pid, session_pid).is_some()
}

/// The instruction, not yet filled in.
fn composed() -> String {
    format!("{OPENING}\n\n{}", LINES.join("\n"))
}

/// `instruction` for session `sid`, which tells it to call `launcher`. The launcher is filled
/// in last, so that nothing in it is read as a placeholder.
fn filled(instruction: &str, sid: &str, launcher: &str) -> String {
    instruction.replace("{sid}", sid).replace("{sb}", launcher)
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
        let text = filled(&composed(), "s1", "/{sid}/bin/{sb}");

        assert!(text.contains("the board helper is `/{sid}/bin/{sb}`"));
        assert!(text.contains("\n  /{sid}/bin/{sb} session s1 <<'JSON'\n"));
    }
}
