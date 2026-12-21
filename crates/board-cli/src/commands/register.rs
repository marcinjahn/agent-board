//! The `register` command: the `SessionStart` hook that reports a session to the board server.

use std::env;
use std::io;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{Value, json};

use crate::cage;
use crate::client::Client;
use crate::context::Context;
use crate::hook_input::read_session;
use crate::liveness;

/// A session start waits for its hooks, so a server that does not answer soon is given up on.
const REPORT_TIMEOUT: Duration = Duration::from_secs(5);
/// The variable agent-cage sets to the pid, on the host, of the wrapper that started the cage.
const CAGE_HOST_PID: &str = "AGENT_CAGE_HOST_PID";

/// Reports the session to a running board server, which links it to the session host it runs
/// under, if any, and starts the session's lifeline when it does.
///
/// A hook must not disturb its session: this prints nothing, never starts the board server and
/// exits successfully whatever goes wrong.
pub fn run() -> ExitCode {
    report();
    ExitCode::SUCCESS
}

/// The steps of [`run`], each of which gives up silently by returning `None`.
fn report() -> Option<()> {
    let session = read_session(io::stdin().lock(), current_dir)?;
    let host_pid = host_pid(
        cage::in_this_cage(),
        env::var(CAGE_HOST_PID).ok(),
        liveness::is_nested_run,
        liveness::claude_pid,
    )?;
    let ctx = Context::from_env().ok()?;
    let body = json!({"hostPid": host_pid, "cwd": session.cwd}).to_string();
    let reply = Client::new(&ctx)
        .post_without_starting(
            &format!("sessions/{}/registration", session.sid),
            &body,
            REPORT_TIMEOUT,
        )
        .ok()?;
    if is_controllable(&reply) {
        liveness::keep_alive(&ctx, &session.sid);
    }
    Some(())
}

fn current_dir() -> Option<String> {
    env::current_dir().ok()?.into_os_string().into_string().ok()
}

/// The session's process id on the host: in a cage the one agent-cage reports, which is the
/// wrapper's, or `None` for a nested run, which is not reported; else the one of the Claude Code
/// process. Only a positive number fitting `u32` is a pid.
fn host_pid(
    in_cage: bool,
    cage_host_pid: Option<String>,
    is_nested_run: impl FnOnce() -> bool,
    claude_pid: impl FnOnce() -> Option<String>,
) -> Option<u32> {
    let pid = if in_cage {
        cage_host_pid.filter(|_| !is_nested_run())
    } else {
        claude_pid()
    };
    pid?.parse().ok().filter(|&pid| pid > 0)
}

/// Whether the server's reply says the session runs under a session host it linked the report to.
fn is_controllable(reply: &str) -> bool {
    serde_json::from_str::<Value>(reply)
        .ok()
        .and_then(|reply| reply.get("controllable")?.as_bool())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pid(in_cage: bool, cage: Option<&str>, nested: bool, claude: Option<&str>) -> Option<u32> {
        host_pid(
            in_cage,
            cage.map(str::to_owned),
            || nested,
            || claude.map(str::to_owned),
        )
    }

    #[test]
    fn in_a_cage_the_pid_is_the_one_agent_cage_reports() {
        assert_eq!(pid(true, Some("48230"), false, Some("7")), Some(48230));
        assert_eq!(pid(true, None, false, Some("7")), None);
    }

    #[test]
    fn on_the_host_the_pid_is_the_one_of_claude() {
        assert_eq!(pid(false, Some("48230"), false, Some("7")), Some(7));
        assert_eq!(pid(false, Some("48230"), false, None), None);
    }

    #[test]
    fn in_a_cage_a_nested_run_is_not_reported() {
        assert_eq!(pid(true, Some("48230"), true, Some("7")), None);
    }

    #[test]
    fn on_the_host_the_process_tree_is_not_consulted() {
        let pid = host_pid(
            false,
            Some("48230".to_owned()),
            || panic!("the host does not look for a nested run"),
            || Some("7".to_owned()),
        );

        assert_eq!(pid, Some(7));
    }

    #[test]
    fn a_pid_must_be_a_positive_number_that_fits_u32() {
        for text in ["", "0", "-5", "12x", "x", " 7", "4.2", "4294967296"] {
            assert_eq!(pid(true, Some(text), false, None), None, "{text:?}");
            assert_eq!(pid(false, None, false, Some(text)), None, "{text:?}");
        }
        assert_eq!(pid(true, Some("4294967295"), false, None), Some(u32::MAX));
        assert_eq!(pid(false, None, false, Some("1")), Some(1));
    }

    #[test]
    fn only_a_reply_that_says_controllable_true_starts_a_lifeline() {
        assert!(is_controllable(r#"{"controllable": true}"#));
        assert!(is_controllable(r#"{"controllable": true, "more": 1}"#));
        for reply in [
            r#"{"controllable": false}"#,
            r#"{"controllable": "true"}"#,
            r#"{"controllable": 1}"#,
            r#"{"controllable": null}"#,
            "{}",
            "[true]",
            "true",
            "controllable",
            "",
        ] {
            assert!(!is_controllable(reply), "{reply}");
        }
    }
}
