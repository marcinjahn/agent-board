//! The `event` command: the hook that reports a session event of a launched session to the board
//! server.

use std::env;
use std::ffi::OsStr;
use std::io;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use board_core::session_event::{EventResult, HookEvent, SessionEvent, SessionEventReply};
use board_session_host::pty::PROGRAM_PID_VARIABLE;
use board_session_host::socket_dir::SessionName;
use jiff::Timestamp;

use super::register::{REPORT_TIMEOUT, send_registration};
use crate::client::Client;
use crate::context::Context;
use crate::hook_event;
use crate::hook_input::current_dir;
use crate::liveness;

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
/// board server. `further_command` is the command of a hook entry that names one. A server that has no link for the session is sent the registration report and
/// then the event once more.
///
/// A hook must not disturb its session: this prints nothing, never starts the board server and
/// exits successfully whatever goes wrong.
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
        current_dir,
    )?;
    let program_pid = env::var(PROGRAM_PID_VARIABLE).ok();
    let host_pid =
        liveness::own_session_pid(program_pid.as_deref(), liveness::session_pid_on_host)?;
    let ctx = Context::from_env().ok()?;

    let event = &report.event;
    let deadline = Deadline::of(event, started);
    if post(&ctx, &report.sid, event, deadline)? != EventResult::NoLink {
        return Some(());
    }
    // The end of a session must not link it, and a subagent's event says nothing about a session
    // that the server does not know.
    if event.kind() == Some(HookEvent::SessionEnd) || event.agent_id.is_some() {
        return Some(());
    }
    send_registration(
        &ctx,
        &report.sid,
        host_pid,
        report.cwd.as_deref()?,
        deadline.limit(REPORT_TIMEOUT)?,
    )?;
    post(&ctx, &report.sid, event, deadline)?;
    Some(())
}

fn post(ctx: &Context, sid: &str, event: &SessionEvent, deadline: Deadline) -> Option<EventResult> {
    let body = serde_json::to_string(event).ok()?;
    let reply = Client::new(ctx)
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
