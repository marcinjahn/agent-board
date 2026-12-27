//! Ending a controllable session.
//!
//! The ordinary ending ends the session's program, never its session host: the session host then
//! removes its control socket, tells the viewers and restores the terminals, as it does whenever
//! its program exits. A session host that cannot be asked, or does not go, is itself ended only by
//! [`end_session_by_force`].

mod by_force;
mod cage;
mod process;
pub mod program;
mod session_host;

use std::io;
use std::time::Duration;

use rustix::process::Signal;
use tokio::time::Instant;

pub use by_force::{EndedByForce, ForceError, ForceTimings, end_session_by_force};
pub use cage::Podman;
use program::Program;

use crate::client::{self, ClientError};
use crate::list::SESSION_TIMEOUT;
use crate::protocol::{self, Message, Role, SUPPORTED_VERSIONS, SessionInfo, SessionLocation};
use crate::socket_dir::{SessionName, SocketDirectory};

/// How often a session is looked at while ending waits for it to be gone.
const GONE_POLL: Duration = Duration::from_millis(50);

/// How long ending waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndTimings {
    /// From the polite stage until the forced stage.
    pub grace: Duration,
    /// After the forced stage, for the control socket to go.
    pub after_force: Duration,
}

impl Default for EndTimings {
    fn default() -> Self {
        Self {
            grace: Duration::from_secs(10),
            after_force: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// The program went within the grace period of the polite stage.
    Politely,
    /// The forced stage was needed.
    ByForce,
    /// The session was already ending (its program had gone, or another caller is ending it) and
    /// has gone.
    AlreadyEnding,
}

#[derive(Debug, thiserror::Error)]
pub enum EndError {
    #[error("there is no session named {name}")]
    UnknownName { name: SessionName },
    #[error("nothing answers on the control socket of session {name}")]
    NotAnswering { name: SessionName },
    #[error(
        "session {name} was started by an agent-board that speaks protocol version(s) \
         {theirs:?}, and this one speaks {ours:?}; it keeps running, but this agent-board \
         cannot reach it",
        ours = SUPPORTED_VERSIONS
    )]
    NoCommonVersion { name: SessionName, theirs: Vec<u16> },
    #[error("session {name} has not ended: its control socket is still there")]
    StillThere { name: SessionName },
    #[error("cannot remove the container of session {name}, so it was left running: {reason}")]
    ContainerNotRemoved { name: SessionName, reason: String },
    #[error("cannot reach session {name}: {reason}")]
    Unreachable { name: SessionName, reason: String },
}

impl EndError {
    /// Whether the session host is what stood in the way: it is silent, speaks another version,
    /// cannot be read or did not go, so that only ending the session host itself ends the session.
    #[must_use]
    pub fn needs_force(&self) -> bool {
        match self {
            Self::NotAnswering { .. }
            | Self::NoCommonVersion { .. }
            | Self::StillThere { .. }
            | Self::Unreachable { .. } => true,
            Self::UnknownName { .. } | Self::ContainerNotRemoved { .. } => false,
        }
    }
}

/// Ends session `name` of `dir`. Runs on the caller's Tokio runtime.
///
/// The polite stage asks the program to end as [`Program::ask_to_end`] does. A program still there
/// after the grace period meets the forced stage: for a cage session its container is removed
/// first, then the program is sent SIGKILL. Every signal goes to the program only while it is still
/// the session host's child, so a caller racing the session's own ending, or another caller,
/// signals nothing else.
///
/// # Errors
///
/// Returns [`EndError`] when there is no such session, it cannot be asked for its information,
/// its container cannot be removed, or its control socket is still there after the waits.
pub async fn end_session(
    dir: &SocketDirectory,
    name: &SessionName,
    timings: EndTimings,
    podman: Option<&Podman>,
) -> Result<Ended, EndError> {
    let session = Session { dir, name };
    let info = match session.ask(timings).await? {
        Asked::Running(info) => info,
        Asked::Gone => return Ok(Ended::AlreadyEnding),
    };
    let host_pid = info
        .session_host_pids
        .first()
        .copied()
        .ok_or_else(|| session.unreachable("it did not report its own process id"))?;
    let already_ending = timings.grace + timings.after_force;

    let Some(program) = session.open(info.program_pid, host_pid)? else {
        return session.gone_as(already_ending, Ended::AlreadyEnding).await;
    };
    let asked = program
        .ask_to_end(info.kind)
        .map_err(|error| session.io_failed(&error))?;
    if !asked {
        return session.gone_as(already_ending, Ended::AlreadyEnding).await;
    }
    drop(program);
    if session.gone_within(timings.grace).await {
        return Ok(Ended::Politely);
    }

    let Some(program) = session.open(info.program_pid, host_pid)? else {
        return session.gone_as(timings.after_force, Ended::Politely).await;
    };
    if info.location == SessionLocation::Cage {
        cage::remove_containers(podman, info.program_pid)
            .await
            .map_err(|reason| EndError::ContainerNotRemoved {
                name: name.clone(),
                reason,
            })?;
    }
    program
        .signal(Signal::KILL)
        .map_err(|error| session.io_failed(&error))?;
    session.gone_as(timings.after_force, Ended::ByForce).await
}

/// The session being ended.
#[derive(Clone, Copy)]
struct Session<'a> {
    dir: &'a SocketDirectory,
    name: &'a SessionName,
}

/// What asking the session for its information came to.
enum Asked {
    Running(SessionInfo),
    /// It could not be asked, and went soon after: it was already ending.
    Gone,
}

/// Why the session could not be asked for its information.
enum Unasked {
    /// Settled without waiting.
    Settled(EndError),
    /// The session may be finishing on its own: it counts as already ending if it goes soon.
    MaybeFinishing(EndError),
}

impl Session<'_> {
    async fn ask(self, timings: EndTimings) -> Result<Asked, EndError> {
        let unasked = match tokio::time::timeout(SESSION_TIMEOUT, self.read_info()).await {
            Ok(Ok(info)) => return Ok(Asked::Running(info)),
            Ok(Err(unasked)) => unasked,
            Err(_) => Unasked::MaybeFinishing(self.not_answering()),
        };
        match unasked {
            Unasked::Settled(error) => Err(error),
            Unasked::MaybeFinishing(error) => {
                if self.gone_within(timings.after_force).await {
                    Ok(Asked::Gone)
                } else {
                    Err(error)
                }
            }
        }
    }

    async fn read_info(self) -> Result<SessionInfo, Unasked> {
        let mut connection = client::connect(self.dir, self.name, Role::Listing)
            .await
            .map_err(|error| self.connect_failed(error))?;
        match protocol::read_message(&mut connection.stream).await {
            Ok(Some(Message::SessionInfo(info))) => Ok(info),
            Ok(Some(Message::Refused { reason })) => {
                Err(Unasked::Settled(self.unreachable(reason)))
            }
            Ok(Some(_)) => {
                Err(self.unreadable("it sent something other than the session information"))
            }
            Ok(None) => {
                Err(self
                    .unreadable("it closed the connection without sending the session information"))
            }
            Err(error) => Err(self.unreadable(error.to_string())),
        }
    }

    fn connect_failed(self, error: ClientError) -> Unasked {
        match error {
            ClientError::NoSuchSession(_) => Unasked::Settled(self.unknown_name()),
            ClientError::NotAnswering(_) => {
                if self.dir.remove_if_leftover(self.name).unwrap_or(false) {
                    Unasked::Settled(self.unknown_name())
                } else {
                    Unasked::MaybeFinishing(self.not_answering())
                }
            }
            ClientError::Incompatible { theirs, .. } => {
                Unasked::Settled(EndError::NoCommonVersion {
                    name: self.name.clone(),
                    theirs,
                })
            }
            ClientError::Timeout => Unasked::MaybeFinishing(self.not_answering()),
            ClientError::Io { source, .. } => self.unreadable(source.to_string()),
            error @ (ClientError::Protocol(_) | ClientError::Runtime(_)) => {
                self.unreadable(error.to_string())
            }
        }
    }

    fn open(self, pid: u32, session_host_pid: u32) -> Result<Option<Program>, EndError> {
        Program::of_session_host(pid, session_host_pid).map_err(|error| self.io_failed(&error))
    }

    /// Waits up to `wait` for the session to be gone: `Ok(ended)` if it went, else
    /// [`EndError::StillThere`].
    async fn gone_as(self, wait: Duration, ended: Ended) -> Result<Ended, EndError> {
        if self.gone_within(wait).await {
            Ok(ended)
        } else {
            Err(EndError::StillThere {
                name: self.name.clone(),
            })
        }
    }

    async fn gone_within(self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            if self.is_gone() {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            tokio::time::sleep(GONE_POLL.min(deadline - now)).await;
        }
    }

    /// Whether the control socket is gone, or is left over from a session host that died without
    /// removing it (and is removed now).
    fn is_gone(self) -> bool {
        matches!(self.dir.socket_path(self.name).try_exists(), Ok(false))
            || self.dir.remove_if_leftover(self.name).unwrap_or(false)
    }

    fn unknown_name(self) -> EndError {
        EndError::UnknownName {
            name: self.name.clone(),
        }
    }

    fn not_answering(self) -> EndError {
        EndError::NotAnswering {
            name: self.name.clone(),
        }
    }

    fn unreachable(self, reason: impl Into<String>) -> EndError {
        EndError::Unreachable {
            name: self.name.clone(),
            reason: reason.into(),
        }
    }

    fn unreadable(self, reason: impl Into<String>) -> Unasked {
        Unasked::MaybeFinishing(self.unreachable(reason))
    }

    fn io_failed(self, error: &io::Error) -> EndError {
        self.unreachable(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::mpsc;
    use std::thread;

    use board_core::procfs;
    use rustix::process::Pid;

    use super::*;
    use crate::protocol::{Hello, SessionKind};
    use crate::test_support::{Fixture, name, session_host_hello, session_info};

    const TIMINGS: EndTimings = EndTimings {
        grace: Duration::from_millis(300),
        after_force: Duration::from_millis(300),
    };
    /// How long a test's session host stays after it was asked, when it goes on its own.
    const LINGER: Duration = Duration::from_millis(100);

    fn host_session(
        name: &SessionName,
        program_pid: u32,
        location: SessionLocation,
    ) -> SessionInfo {
        SessionInfo {
            kind: SessionKind::Claude,
            location,
            program_pid,
            session_host_pids: vec![std::process::id()],
            ..session_info(name)
        }
    }

    /// A child of the test that ignores SIGTERM, started once it does.
    fn stubborn_child() -> Child {
        child_ignoring("TERM")
    }

    /// A child of the test that ignores `signals`, started once it does.
    fn child_ignoring(signals: &str) -> Child {
        let script = format!("trap '' {signals}; echo ready; while :; do sleep 0.05; done");
        let mut child = Command::new("sh")
            .args(["-c", &script])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line, "ready\n");
        child
    }

    fn wait_until_ended(mut child: Child) -> ExitStatus {
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn kill_by_pid(pid: u32) {
        let pid = Pid::from_raw(i32::try_from(pid).unwrap()).unwrap();
        rustix::process::kill_process(pid, Signal::KILL).unwrap();
    }

    #[test]
    fn the_default_timings_are_ten_and_five_seconds() {
        assert_eq!(
            EndTimings::default(),
            EndTimings {
                grace: Duration::from_secs(10),
                after_force: Duration::from_secs(5),
            }
        );
    }

    #[tokio::test]
    async fn a_session_that_does_not_exist_is_an_unknown_name() {
        let fixture = Fixture::new();
        let missing = name("missing");

        let result = end_session(&fixture.dir, &missing, TIMINGS, None).await;

        assert!(matches!(result, Err(EndError::UnknownName { name }) if name == missing));
    }

    #[tokio::test]
    async fn a_leftover_socket_is_removed_and_its_session_is_an_unknown_name() {
        let fixture = Fixture::new();
        let gone = name("gone");
        fixture.leave_socket(&gone);

        let result = end_session(&fixture.dir, &gone, TIMINGS, None).await;

        assert!(matches!(result, Err(EndError::UnknownName { name }) if name == gone));
        assert!(!fixture.dir.socket_path(&gone).exists());
    }

    #[tokio::test]
    async fn a_session_host_of_another_version_has_no_common_version() {
        let fixture = Fixture::new();
        let old = name("old");
        let hello = Hello {
            versions: vec![0],
            ..session_host_hello()
        };
        let host = Fixture::serve(fixture.bind(&old), hello, |_| async {});

        let result = end_session(&fixture.dir, &old, TIMINGS, None).await;

        host.join().unwrap();
        let error = result.unwrap_err();
        assert!(matches!(&error, EndError::NoCommonVersion { theirs, .. } if theirs == &[0]));
        assert_eq!(
            error.to_string(),
            "session old was started by an agent-board that speaks protocol version(s) [0], \
             and this one speaks [1]; it keeps running, but this agent-board cannot reach it"
        );
    }

    #[tokio::test]
    async fn a_held_name_whose_socket_refuses_is_not_answering_after_the_wait() {
        let fixture = Fixture::new();
        let starting = name("starting");
        let _claim = fixture.dir.claim(&starting).unwrap();
        fixture.leave_socket(&starting);
        let started = Instant::now();

        let result = end_session(&fixture.dir, &starting, TIMINGS, None).await;

        assert!(matches!(result, Err(EndError::NotAnswering { name }) if name == starting));
        assert!(started.elapsed() >= TIMINGS.after_force);
        assert!(fixture.dir.socket_path(&starting).exists());
        assert!(fixture.dir.lock_path(&starting).exists());
    }

    #[tokio::test]
    async fn a_held_name_whose_socket_refuses_and_then_goes_was_already_ending() {
        let fixture = Fixture::new();
        let finishing = name("finishing");
        let claim = fixture.dir.claim(&finishing).unwrap();
        fixture.leave_socket(&finishing);
        let socket = fixture.dir.socket_path(&finishing);
        let host = thread::spawn(move || {
            thread::sleep(LINGER);
            std::fs::remove_file(socket).unwrap();
            claim.release().unwrap();
        });

        let result = end_session(&fixture.dir, &finishing, TIMINGS, None).await;

        host.join().unwrap();
        assert!(matches!(result, Ok(Ended::AlreadyEnding)));
    }

    #[tokio::test]
    async fn a_program_that_is_not_the_session_hosts_child_is_left_alone() {
        let fixture = Fixture::new();
        let api = name("api");
        let mut shell = Command::new("sh")
            .args(["-c", "sleep 30 & echo $!; wait"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(shell.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        let grandchild: u32 = line.trim().parse().unwrap();
        let info = host_session(&api, grandchild, SessionLocation::Host);
        let host = fixture.serve_session(&api, info, || thread::sleep(LINGER));

        let result = end_session(&fixture.dir, &api, TIMINGS, None).await;

        host.join().unwrap();
        let still_alive = procfs::parent(grandchild).is_some();
        kill_by_pid(grandchild);
        shell.kill().unwrap();
        shell.wait().unwrap();
        assert!(matches!(result, Ok(Ended::AlreadyEnding)));
        assert!(still_alive);
    }

    #[tokio::test]
    async fn a_program_that_ends_on_sigterm_ends_politely() {
        let fixture = Fixture::new();
        let api = name("api");
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let info = host_session(&api, child.id(), SessionLocation::Host);
        let host = fixture.serve_session(&api, info, move || wait_until_ended(child));

        let result = end_session(&fixture.dir, &api, TIMINGS, None).await;

        let status = host.join().unwrap();
        assert!(matches!(result, Ok(Ended::Politely)));
        assert_eq!(status.signal(), Some(Signal::TERM.as_raw()));
    }

    #[tokio::test]
    async fn a_program_that_ignores_sigterm_is_ended_by_force() {
        let fixture = Fixture::new();
        let api = name("api");
        let child = stubborn_child();
        let info = host_session(&api, child.id(), SessionLocation::Host);
        let host = fixture.serve_session(&api, info, move || wait_until_ended(child));

        let result = end_session(&fixture.dir, &api, TIMINGS, None).await;

        let status = host.join().unwrap();
        assert!(matches!(result, Ok(Ended::ByForce)));
        assert_eq!(status.signal(), Some(Signal::KILL.as_raw()));
    }

    /// Ends `child` as the program of a shell.
    async fn end_shell(child: Child) -> (Result<Ended, EndError>, ExitStatus) {
        let fixture = Fixture::new();
        let shell = name("shell");
        let info = SessionInfo {
            kind: SessionKind::Shell,
            ..host_session(&shell, child.id(), SessionLocation::Host)
        };
        let host = fixture.serve_session(&shell, info, move || wait_until_ended(child));

        let result = end_session(&fixture.dir, &shell, TIMINGS, None).await;

        (result, host.join().unwrap())
    }

    #[tokio::test]
    async fn a_shell_that_ignores_sigterm_ends_politely_by_sighup() {
        let (result, status) = end_shell(stubborn_child()).await;

        assert!(matches!(result, Ok(Ended::Politely)));
        assert_eq!(status.signal(), Some(Signal::HUP.as_raw()));
    }

    #[tokio::test]
    async fn a_stopped_shell_ends_politely() {
        let child = stubborn_child();
        let pid = Pid::from_child(&child);
        rustix::process::kill_process(pid, Signal::STOP).unwrap();

        let (result, status) = end_shell(child).await;

        assert!(matches!(result, Ok(Ended::Politely)));
        assert_eq!(status.signal(), Some(Signal::HUP.as_raw()));
    }

    #[tokio::test]
    async fn a_shell_that_ignores_sighup_is_ended_by_force() {
        let (result, status) = end_shell(child_ignoring("HUP")).await;

        assert!(matches!(result, Ok(Ended::ByForce)));
        assert_eq!(status.signal(), Some(Signal::KILL.as_raw()));
    }

    #[tokio::test]
    async fn a_cage_program_is_not_killed_when_its_container_cannot_be_removed() {
        let fixture = Fixture::new();
        let api = name("api");
        let mut child = stubborn_child();
        let info = host_session(&api, child.id(), SessionLocation::Cage);
        let (go, gone) = mpsc::channel::<()>();
        let host = fixture.serve_session(&api, info, move || gone.recv().unwrap());

        let result = end_session(&fixture.dir, &api, TIMINGS, None).await;

        let still_running = child.try_wait().unwrap().is_none();
        child.kill().unwrap();
        child.wait().unwrap();
        go.send(()).unwrap();
        host.join().unwrap();
        assert!(matches!(
            result,
            Err(EndError::ContainerNotRemoved { name, .. }) if name == api
        ));
        assert!(still_running);
    }
}
