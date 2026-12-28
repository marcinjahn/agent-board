//! The `event` command: the hook that reports a session event of a launched session to the board
//! server.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use board_core::session_event::{EventResult, HookEvent, SessionEvent, SessionEventReply};
use board_core::store::Store;
use board_session_host::socket_dir::SessionName;
use jiff::Timestamp;
use serde_json::json;

use crate::client::Client;
use crate::context::Context;
use crate::hook_event;
use crate::hook_input::{current_dir, real_home_dir};
use crate::liveness;
use crate::registration::{REPORT_TIMEOUT, Report, send_registration};

/// What one post of an event may take.
const POST_TIMEOUT: Duration = Duration::from_millis(800);
/// Claude Code waits for an `Interrupt` hook, so everything it does has to be over this long after
/// its start.
const INTERRUPT_DEADLINE: Duration = Duration::from_millis(900);

/// When the hook's process started.
#[derive(Debug, Clone, Copy)]
pub struct Stamp {
    at: Timestamp,
    instant: Instant,
}

impl Stamp {
    #[must_use]
    pub fn now() -> Self {
        Self {
            at: Timestamp::now(),
            instant: Instant::now(),
        }
    }
}

/// Posts the event the hook input is about, as one of the session called `name`, to a running
/// board server. `further_command` is the command of a hook entry that names one.
///
/// The start of a session is preceded by its registration report, because a session that is
/// started again may run under another session host than the one the server knows. For any other
/// event the report is only sent to a server that has no link for the session, followed by the
/// event once more. The end of a session also ends its lifeline, whether or not a server runs.
///
/// A hook must not disturb its session: this never starts the board server and exits successfully
/// whatever goes wrong. It prints nothing but the reason when the server refuses the report of a
/// session's start, in the form that Claude Code shows to the user.
pub fn run(name: Option<&OsStr>, further_command: Option<&OsStr>, started: Stamp) -> ExitCode {
    report(name, further_command, started);
    ExitCode::SUCCESS
}

/// The steps of [`run`], each of which gives up silently by returning `None`.
fn report(name: Option<&OsStr>, further_command: Option<&OsStr>, started: Stamp) -> Option<()> {
    let name: SessionName = name?.to_str()?.parse().ok()?;
    // One that is not UTF-8 stays a command, which no call holds, rather than becoming none.
    let further_command = further_command.map(OsStr::to_string_lossy);
    let report = hook_event::read(
        io::stdin().lock(),
        name.as_str(),
        further_command.as_deref(),
        started.at,
        real_home_dir().as_deref(),
        current_dir,
    )?;
    let program_pid = liveness::program_pid();
    let host_pid =
        liveness::own_session_pid(program_pid.as_deref(), liveness::session_pid_on_host)?;
    let ctx = Context::from_env().ok()?;

    let event = &report.event;
    let deadline = Deadline::of(event, started);
    let register = || {
        let cwd = report.cwd.as_deref()?;
        let timeout = deadline.limit(REPORT_TIMEOUT)?;
        Some(send_registration(&ctx, &report.sid, host_pid, cwd, timeout))
    };
    let post = || post(&ctx, &report.sid, event, deadline);

    // A subagent's event says nothing about the processes the session runs in, and an input that
    // could not be read to its end may be a subagent's.
    if event.agent_id.is_some() || event.unreadable {
        post()?;
        return Some(());
    }
    match event.kind() {
        Some(HookEvent::SessionStart) => {
            // The server may know the session already, so the event is worth posting either way.
            if let Some(Report::Refused(reason)) = register() {
                // A closed standard output leaves the user without the reason, nothing more.
                let _ = writeln!(io::stdout().lock(), "{}", shown_to_the_user(&reason));
            }
            post()?;
        }
        Some(HookEvent::SessionEnd) => {
            let _ = Store::new(&ctx.endpoint.state_dir).end_lifeline(&report.sid);
            post()?;
        }
        _ => {
            if post()? == EventResult::NoLink {
                if register()? != Report::Taken {
                    return None;
                }
                post()?;
            }
        }
    }
    Some(())
}

/// What a hook prints to have Claude Code show `reason` in the session, as one line.
fn shown_to_the_user(reason: &str) -> String {
    json!({"systemMessage": format!("agent-board: {reason}")}).to_string()
}

fn post(ctx: &Context, sid: &str, event: &SessionEvent, deadline: Deadline) -> Option<EventResult> {
    let body = serde_json::to_string(event).ok()?;
    let reply = Client::of_session(ctx)
        .post_without_starting(
            &format!("sessions/{sid}/events"),
            &body,
            deadline.limit(POST_TIMEOUT)?,
        )
        .ok()?;
    let reply: SessionEventReply = serde_json::from_str(&reply).ok()?;
    Some(reply.result)
}

/// When everything a run does for its event has to be over, if it has to at all: an event that
/// runs in the background is only limited request by request.
#[derive(Debug, Clone, Copy)]
struct Deadline(Option<Instant>);

impl Deadline {
    fn of(event: &SessionEvent, started: Stamp) -> Self {
        Self(
            (event.kind() == Some(HookEvent::Interrupt))
                .then(|| started.instant + INTERRUPT_DEADLINE),
        )
    }

    /// How long a request that may take `timeout` by itself may take now, or `None` when there
    /// is no time left for it.
    fn limit(self, timeout: Duration) -> Option<Duration> {
        let Some(end) = self.0 else {
            return Some(timeout);
        };
        let left = end.saturating_duration_since(Instant::now());
        (!left.is_zero()).then(|| timeout.min(left))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_shown_as_one_line_of_json() {
        assert_eq!(
            shown_to_the_user("say `launch`,\nor \"quit\""),
            r#"{"systemMessage":"agent-board: say `launch`,\nor \"quit\""}"#
        );
    }
}
