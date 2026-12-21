//! The `register` command: the `SessionStart` hook that reports a session to the board server.

use std::env;
use std::io;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::Client;
use crate::context::Context;
use crate::hook_input::read_session;
use crate::liveness;

/// A session start waits for its hooks, so a server that does not answer soon is given up on.
const REPORT_TIMEOUT: Duration = Duration::from_secs(5);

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
    let host_pid = liveness::session_pid_on_host()?;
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
