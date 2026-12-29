//! The registration report, which tells the board server the processes a session runs in.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::{Client, RequestError};
use crate::context::Context;
use crate::liveness;

/// A session start waits for its hooks, so a server that does not answer soon is given up on.
pub(crate) const REPORT_TIMEOUT: Duration = Duration::from_secs(5);

/// The statuses the server answers a report with that it refuses for its session key: the key gives
/// no right to the link, or it could not be checked.
const REFUSED: [u16; 2] = [403, 503];

/// What became of a registration report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Report {
    /// The server took it. `lifeline` is the file of the session's lifeline, unless it gets none.
    Taken { lifeline: Option<PathBuf> },
    /// The server refused it for its session key, for the reason in this sentence.
    Refused(String),
    /// No server took it, for any other reason.
    NotTaken,
}

/// Whether a registration report is a repeated one, which the server asked for. The server takes
/// no link from another session's board for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Repeated {
    No,
    Yes,
}

/// Sends the registration report of session `sid`, giving the server `timeout` to answer, and
/// starts the session's lifeline when the reply says the session is controllable.
pub(crate) fn send_registration(
    ctx: &Context,
    sid: &str,
    host_pid: u32,
    cwd: &str,
    repeated: Repeated,
    timeout: Duration,
) -> Report {
    let mut body = json!({"hostPid": host_pid, "cwd": cwd});
    if repeated == Repeated::Yes {
        body["again"] = Value::Bool(true);
    }
    let path = format!("sessions/{sid}/registration");
    match Client::of_session(ctx).post_without_starting(&path, &body.to_string(), timeout) {
        Ok(reply) => Report::Taken {
            lifeline: is_controllable(&reply)
                .then(|| liveness::keep_alive(ctx, sid))
                .flatten(),
        },
        Err(error) => not_taken(error, ctx.authorization.is_some()),
    }
}

/// What a report that failed with `error` came to, which carried a session key or did not.
fn not_taken(error: RequestError, with_key: bool) -> Report {
    match error {
        RequestError::Rejected { status, message } if with_key && REFUSED.contains(&status) => {
            Report::Refused(message)
        }
        _ => Report::NotTaken,
    }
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
    fn only_a_403_or_a_503_to_a_report_with_a_session_key_is_a_refusal() {
        let rejected = |status| RequestError::Rejected {
            status,
            message: "not yours".to_owned(),
        };

        for status in [403, 503] {
            assert_eq!(
                not_taken(rejected(status), true),
                Report::Refused("not yours".to_owned())
            );
            assert_eq!(not_taken(rejected(status), false), Report::NotTaken);
        }
        for status in [400, 404, 500, 502] {
            assert_eq!(not_taken(rejected(status), true), Report::NotTaken);
        }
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
