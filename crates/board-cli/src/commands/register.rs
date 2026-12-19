//! The `register` command: the `SessionStart` hook that reports a session to the board server.

use std::env;
use std::io::{self, Read};
use std::process::ExitCode;
use std::time::Duration;

use board_core::id::is_valid_id;
use serde_json::{Map, Value, json};

use crate::cage;
use crate::client::Client;
use crate::context::Context;
use crate::liveness;

/// What a hook may send before its input counts as bad.
const INPUT_LIMIT: u64 = 1024 * 1024;
/// A session start waits for its hooks, so a server that does not answer soon is given up on.
const REPORT_TIMEOUT: Duration = Duration::from_secs(5);
/// The variable agent-cage sets to the pid, on the host, of the wrapper that started the cage.
const CAGE_HOST_PID: &str = "AGENT_CAGE_HOST_PID";

/// What the hook input says about the session.
#[derive(Debug, PartialEq, Eq)]
struct Session {
    sid: String,
    cwd: String,
}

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

/// The session the hook input is about: its `session_id`, which must be a valid id, and its
/// `cwd`, or else the directory `current_dir` gives. `None` for input that is too long, is not a
/// JSON object or lacks either.
fn read_session(stdin: impl Read, current_dir: impl FnOnce() -> Option<String>) -> Option<Session> {
    let mut input = Vec::new();
    let mut limited = stdin.take(INPUT_LIMIT + 1);
    limited.read_to_end(&mut input).ok()?;
    if limited.limit() == 0 {
        return None;
    }
    let Value::Object(mut fields) = serde_json::from_slice(&input).ok()? else {
        return None;
    };
    let sid = text(&mut fields, "session_id").filter(|sid| is_valid_id(sid))?;
    let cwd = text(&mut fields, "cwd")
        .filter(|cwd| !cwd.is_empty())
        .or_else(current_dir)?;
    Some(Session { sid, cwd })
}

fn text(fields: &mut Map<String, Value>, name: &str) -> Option<String> {
    match fields.remove(name)? {
        Value::String(text) => Some(text),
        _ => None,
    }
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

    const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";

    fn session(input: &str) -> Option<Session> {
        read_session(input.as_bytes(), || Some("/here".to_owned()))
    }

    fn session_of(cwd: &str) -> Session {
        Session {
            sid: SID.to_owned(),
            cwd: cwd.to_owned(),
        }
    }

    #[test]
    fn the_session_id_and_the_working_directory_are_read() {
        let input = format!(r#"{{"session_id": "{SID}", "cwd": "/work/api", "other": 1}}"#);

        assert_eq!(session(&input), Some(session_of("/work/api")));
    }

    #[test]
    fn the_current_directory_stands_in_for_a_working_directory_that_is_not_text() {
        for cwd in [
            String::new(),
            r#""cwd": "","#.to_owned(),
            r#""cwd": null,"#.to_owned(),
            r#""cwd": 7,"#.to_owned(),
            r#""cwd": ["/a"],"#.to_owned(),
        ] {
            let input = format!(r#"{{{cwd} "session_id": "{SID}"}}"#);

            assert_eq!(session(&input), Some(session_of("/here")), "{input}");
        }
    }

    #[test]
    fn a_session_without_any_working_directory_is_given_up() {
        let input = format!(r#"{{"session_id": "{SID}"}}"#);

        assert_eq!(read_session(input.as_bytes(), || None), None);
    }

    #[test]
    fn input_that_is_not_a_json_object_is_given_up() {
        for input in [
            "",
            " \n",
            "nope",
            "{",
            "null",
            "[]",
            r#"[{"session_id": "s1"}]"#,
            r#""s1""#,
            "7",
            r#"{"session_id": "s1"} x"#,
        ] {
            assert_eq!(session(input), None, "{input}");
        }
    }

    #[test]
    fn a_session_id_that_is_not_a_valid_id_is_given_up() {
        for id in [
            r#""""#,
            r#"".hidden""#,
            r#""a/b""#,
            r#""a b""#,
            r#""../x""#,
            "null",
            "42",
            "true",
            r#"["s1"]"#,
        ] {
            let input = format!(r#"{{"session_id": {id}, "cwd": "/work"}}"#);

            assert_eq!(session(&input), None, "{input}");
        }
        assert_eq!(session(r#"{"cwd": "/work"}"#), None);
    }

    #[test]
    fn input_over_the_limit_is_given_up_and_input_at_it_is_not() {
        let head = format!(r#"{{"session_id": "{SID}", "cwd": "/work", "pad": ""#);
        let tail = r#""}"#;
        let padding = |length: usize| {
            let fill = length - head.len() - tail.len();
            format!("{head}{}{tail}", "x".repeat(fill))
        };
        let limit = usize::try_from(INPUT_LIMIT).expect("a size");

        assert_eq!(session(&padding(limit)), Some(session_of("/work")));
        assert_eq!(session(&padding(limit + 1)), None);
    }

    #[test]
    fn input_that_cannot_be_read_is_given_up() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("closed"))
            }
        }

        assert_eq!(read_session(Broken, || Some("/here".to_owned())), None);
    }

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
