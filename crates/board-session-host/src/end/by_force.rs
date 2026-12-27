//! Ending a session whose session host does not answer, by ending the session host itself.

use std::io;
use std::time::Duration;

use rustix::process::Signal;
use tokio::time::Instant;

use super::session_host::{NoSessionHost, SessionHost};
use super::{EndError, EndTimings, Ended, GONE_POLL, Podman, end_session};
use crate::socket_dir::{CLAIM_PATIENCE, SessionName, SocketDirectory};

/// How long the forced ending of a session host waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForceTimings {
    /// How long a process has to hold the session's name to count as its session host. Clearly
    /// longer than a leftover cleanup holds it.
    pub hold: Duration,
    /// From SIGTERM until SIGKILL.
    pub grace: Duration,
    /// After SIGKILL, for the name to be free.
    pub after_kill: Duration,
}

impl Default for ForceTimings {
    fn default() -> Self {
        Self {
            hold: CLAIM_PATIENCE * 5,
            grace: Duration::from_secs(5),
            after_kill: Duration::from_secs(5),
        }
    }
}

/// How a session ended that was allowed to be ended by force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndedByForce {
    /// As [`end_session`] ends it: its session host was not signalled.
    Ordinarily(Ended),
    /// Its session host was ended. The program normally ends with it, as it loses its terminal,
    /// but nobody saw it go, and the container of a cage session may still run.
    SessionHostEnded,
}

#[derive(Debug, thiserror::Error)]
pub enum ForceError {
    #[error(transparent)]
    Ending(#[from] EndError),
    /// The ordinary ending failed, and there is no session host that may be signalled.
    #[error("{ending}; no process was signalled: {found}")]
    NotSignalled { ending: EndError, found: String },
    #[error("session {name} has not ended: its session host, process {pid}, {reason}")]
    HostNotEnded {
        name: SessionName,
        pid: u32,
        reason: String,
    },
    /// Something else holds the name's lock, such as a process that inherited it.
    #[error(
        "the session host of session {name}, process {pid}, has ended, but the name is still held"
    )]
    NameStillHeld { name: SessionName, pid: u32 },
    #[error("session {name} has ended, but what it left cannot be removed: {source}")]
    LeftoversNotRemoved {
        name: SessionName,
        source: io::Error,
    },
}

/// Ends session `name` of `dir` as [`end_session`] does, and when that fails for a reason that
/// [needs force](EndError::needs_force), ends its session host: SIGTERM, then SIGCONT so that a
/// stopped one receives it, then SIGKILL if the session's name is still held after the grace
/// period. Runs on the caller's Tokio runtime.
///
/// Only the process that holds the name in `dir` is signalled, and only when it is a session host
/// that has held it for a while.
///
/// # Errors
///
/// Returns [`ForceError`] when the ordinary ending fails for another reason, no session host is
/// found for the name, the session host does not go, the name stays held without it, or its files
/// cannot be removed.
pub async fn end_session_by_force(
    dir: &SocketDirectory,
    name: &SessionName,
    timings: EndTimings,
    force: ForceTimings,
    podman: Option<&Podman>,
) -> Result<EndedByForce, ForceError> {
    let ending = match end_session(dir, name, timings, podman).await {
        Ok(ended) => return Ok(EndedByForce::Ordinarily(ended)),
        Err(error) if error.needs_force() => error,
        Err(error) => return Err(error.into()),
    };
    let not_signalled = match SessionHost::find(dir, name, force.hold).await {
        Ok(host) => match host.signal(Signal::TERM) {
            Ok(true) => return end_session_host(dir, name, &host, force).await,
            Ok(false) => NoSessionHost::NameFree,
            Err(source) => NoSessionHost::Unreadable {
                pid: host.pid(),
                source,
            },
        },
        Err(none) => none,
    };
    if matches!(not_signalled, NoSessionHost::NameFree) && has_gone(dir, name).await {
        return Ok(EndedByForce::Ordinarily(Ended::AlreadyEnding));
    }
    Err(ForceError::NotSignalled {
        ending,
        found: not_signalled.to_string(),
    })
}

/// Sees `host`, which was sent SIGTERM, to its end, and removes what it left.
async fn end_session_host(
    dir: &SocketDirectory,
    name: &SessionName,
    host: &SessionHost,
    force: ForceTimings,
) -> Result<EndedByForce, ForceError> {
    let not_ended = |reason: String| ForceError::HostNotEnded {
        name: name.clone(),
        pid: host.pid(),
        reason,
    };
    let cannot_signal = |error: io::Error| not_ended(format!("cannot be signalled: {error}"));

    host.signal(Signal::CONT).map_err(cannot_signal)?;
    if gives_up_name_within(dir, name, host, force.grace).await? {
        return Ok(EndedByForce::SessionHostEnded);
    }
    host.signal(Signal::KILL).map_err(cannot_signal)?;
    if gives_up_name_within(dir, name, host, force.after_kill).await? {
        return Ok(EndedByForce::SessionHostEnded);
    }
    Err(if host.has_exited() {
        ForceError::NameStillHeld {
            name: name.clone(),
            pid: host.pid(),
        }
    } else {
        not_ended("is still there after it was killed".to_owned())
    })
}

/// Waits until `host` no longer has `name`: the name was free, and what was left under it is
/// removed, or it belongs to a new holder, whose files stay. `Ok(false)` when neither is so after
/// `wait`.
async fn gives_up_name_within(
    dir: &SocketDirectory,
    name: &SessionName,
    host: &SessionHost,
    wait: Duration,
) -> Result<bool, ForceError> {
    let deadline = Instant::now() + wait;
    loop {
        let removed =
            dir.remove_if_leftover(name)
                .map_err(|source| ForceError::LeftoversNotRemoved {
                    name: name.clone(),
                    source,
                })?;
        if removed || host.is_succeeded(dir, name) {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(false);
        }
        tokio::time::sleep(GONE_POLL.min(deadline - now)).await;
    }
}

/// Whether the session of a name that nothing holds is gone, removing what it left. Something that
/// still answers on its socket is not, and keeps it.
async fn has_gone(dir: &SocketDirectory, name: &SessionName) -> bool {
    match dir.connect(name).await {
        Ok(_) => false,
        Err(error) => match error.kind() {
            io::ErrorKind::NotFound => true,
            io::ErrorKind::ConnectionRefused => dir.remove_if_leftover(name).unwrap_or(false),
            _ => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::process::ExitStatusExt;
    use std::path::Path;
    use std::process::{Child, ChildStdin, Command, Stdio};

    use super::super::process::Process;
    use super::*;
    use crate::host::{LAUNCH_COMMAND, LAUNCH_SHELL_COMMAND};
    use crate::protocol::Hello;
    use crate::test_support::{Fixture, name, session_host_hello};

    const TIMINGS: EndTimings = EndTimings {
        grace: Duration::from_millis(300),
        after_force: Duration::from_millis(300),
    };
    const FORCE: ForceTimings = ForceTimings {
        hold: Duration::from_millis(300),
        grace: Duration::from_millis(300),
        after_kill: Duration::from_secs(10),
    };
    /// Long enough for a holder to let go in the middle of it.
    const LONG_HOLD: ForceTimings = ForceTimings {
        hold: Duration::from_secs(2),
        ..FORCE
    };
    /// Goes on until it is signalled, and closes its lock file once it is sent a line.
    const WAITS: &str = "echo ready; read -r _; exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-; \
                         echo released; while :; do read -r _ || sleep 1; done";

    /// A process of the test, killed by its own process id when this is dropped.
    struct StandIn {
        child: Child,
        stdin: ChildStdin,
        stdout: BufReader<std::process::ChildStdout>,
    }

    impl StandIn {
        fn start(command: &mut Command) -> Self {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            Self {
                stdin: child.stdin.take().unwrap(),
                stdout: BufReader::new(child.stdout.take().unwrap()),
                child,
            }
        }

        /// An `agent-board COMMAND` that holds the lock of `name`: a shell of that name which runs
        /// `script`, in place of the `flock` that took the lock.
        fn agent_board(fixture: &Fixture, name: &SessionName, command: &str, script: &str) -> Self {
            Self::program("agent-board", fixture, name, command, script)
        }

        /// As [`StandIn::agent_board`], with a shell called `program`.
        fn program(
            program: &str,
            fixture: &Fixture,
            name: &SessionName,
            command: &str,
            script: &str,
        ) -> Self {
            let directory = fixture.dir.path().join("programs");
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join(command), script).unwrap();
            let executable = directory.join(program);
            // Copied by another process: one that this test starts meanwhile would keep a file
            // that is written here open, and it could not be run.
            let copied = Command::new("cp")
                .arg("--remove-destination")
                .args([Path::new("/bin/sh"), &executable])
                .status()
                .unwrap();
            assert!(copied.success());
            Self::start(
                Command::new("flock")
                    .arg("--no-fork")
                    .arg(fixture.dir.lock_path(name))
                    .arg(executable)
                    .arg(command)
                    .current_dir(directory),
            )
        }

        fn session_host(fixture: &Fixture, name: &SessionName, script: &str) -> Self {
            let mut host = Self::agent_board(fixture, name, LAUNCH_COMMAND, script);
            host.wait_for("ready");
            host
        }

        fn wait_for(&mut self, expected: &str) {
            assert_eq!(self.read_line(), expected);
        }

        fn read_line(&mut self) -> String {
            let mut line = String::new();
            self.stdout.read_line(&mut line).unwrap();
            line.trim_end().to_owned()
        }

        fn is_alive(&mut self) -> bool {
            self.child.try_wait().unwrap().is_none()
        }

        fn ending_signal(&mut self) -> Option<i32> {
            self.child.wait().unwrap().signal()
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    /// A process that a stand-in started and named, killed when this is dropped.
    struct Grandchild(Process);

    impl Grandchild {
        fn named_by(parent: &mut StandIn) -> Self {
            let pid = parent.read_line().parse().unwrap();
            Self(Process::open(pid).unwrap().unwrap())
        }
    }

    impl Drop for Grandchild {
        fn drop(&mut self) {
            let _ = self.0.signal(Signal::KILL);
        }
    }

    async fn force(
        fixture: &Fixture,
        name: &SessionName,
        force: ForceTimings,
    ) -> Result<EndedByForce, ForceError> {
        end_session_by_force(&fixture.dir, name, TIMINGS, force, None).await
    }

    fn assert_not_signalled(result: &Result<EndedByForce, ForceError>, found: &str) {
        match result {
            Err(error @ ForceError::NotSignalled { .. }) => {
                let error = error.to_string();
                assert!(error.contains("no process was signalled"), "{error}");
                assert!(error.contains(found), "{error}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_session_host_has_to_hold_its_name_clearly_longer_than_a_cleanup() {
        assert!(ForceTimings::default().hold >= CLAIM_PATIENCE * 3);
    }

    #[tokio::test]
    async fn a_silent_session_host_is_ended_and_its_files_are_removed() {
        let fixture = Fixture::new();
        let silent = name("silent");
        fixture.leave_socket(&silent);
        let mut host = StandIn::session_host(&fixture, &silent, WAITS);

        let result = force(&fixture, &silent, FORCE).await;

        assert!(
            matches!(result, Ok(EndedByForce::SessionHostEnded)),
            "{result:?}"
        );
        assert_eq!(host.ending_signal(), Some(Signal::TERM.as_raw()));
        assert!(!fixture.dir.socket_path(&silent).exists());
        assert!(!fixture.dir.lock_path(&silent).exists());
    }

    #[tokio::test]
    async fn a_session_host_that_ignores_sigterm_is_killed() {
        let fixture = Fixture::new();
        let stubborn = name("stubborn");
        fixture.leave_socket(&stubborn);
        let script = format!("trap '' TERM; {WAITS}");
        let mut host = StandIn::session_host(&fixture, &stubborn, &script);

        let result = force(&fixture, &stubborn, FORCE).await;

        assert!(
            matches!(result, Ok(EndedByForce::SessionHostEnded)),
            "{result:?}"
        );
        assert_eq!(host.ending_signal(), Some(Signal::KILL.as_raw()));
        assert!(!fixture.dir.lock_path(&stubborn).exists());
    }

    #[tokio::test]
    async fn a_name_that_a_child_of_the_ended_session_host_still_holds_is_no_success() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let script = "sleep 60 & printf 'ready\\n%s\\n' \"$!\"; \
                      while :; do read -r _ || sleep 1; done";
        let mut host = StandIn::session_host(&fixture, &api, script);
        let child = Grandchild::named_by(&mut host);
        let short = ForceTimings {
            after_kill: Duration::from_millis(300),
            ..FORCE
        };

        let result = force(&fixture, &api, short).await;

        let pid = host.child.id();
        match &result {
            Err(error @ ForceError::NameStillHeld { .. }) => assert_eq!(
                error.to_string(),
                format!(
                    "the session host of session api, process {pid}, has ended, but the name is \
                     still held"
                )
            ),
            other => panic!("{other:?}"),
        }
        assert_eq!(host.ending_signal(), Some(Signal::TERM.as_raw()));
        assert!(!child.0.has_exited());
        assert!(fixture.dir.socket_path(&api).exists());
        assert!(fixture.dir.lock_path(&api).exists());
    }

    #[tokio::test]
    async fn a_name_that_a_new_session_took_meanwhile_is_left_to_it() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let mut first = StandIn::session_host(&fixture, &api, WAITS);
        let host = SessionHost::find(&fixture.dir, &api, FORCE.hold)
            .await
            .unwrap();
        first.stdin.write_all(b"\n").unwrap();
        first.wait_for("released");
        let mut second = StandIn::session_host(&fixture, &api, WAITS);

        let result = end_session_host(&fixture.dir, &api, &host, FORCE).await;

        assert!(
            matches!(result, Ok(EndedByForce::SessionHostEnded)),
            "{result:?}"
        );
        assert!(first.is_alive());
        assert!(second.is_alive());
        assert!(fixture.dir.socket_path(&api).exists());
        assert!(fixture.dir.lock_path(&api).exists());
    }

    #[tokio::test]
    async fn a_session_host_of_another_version_whose_executable_was_replaced_is_ended() {
        let fixture = Fixture::new();
        let old = name("old");
        let hello = Hello {
            versions: vec![0],
            ..session_host_hello()
        };
        let server = Fixture::serve(fixture.bind(&old), hello, |_| async {});
        let mut host = StandIn::session_host(&fixture, &old, WAITS);
        std::fs::remove_file(fixture.dir.path().join("programs/agent-board")).unwrap();

        let result = force(&fixture, &old, FORCE).await;

        server.join().unwrap();
        assert!(
            matches!(result, Ok(EndedByForce::SessionHostEnded)),
            "{result:?}"
        );
        assert_eq!(host.ending_signal(), Some(Signal::TERM.as_raw()));
    }

    #[tokio::test]
    async fn a_process_that_only_has_the_lock_file_open_is_left_alone() {
        let fixture = Fixture::new();
        let silent = name("silent");
        fixture.leave_socket(&silent);
        let mut host = StandIn::session_host(&fixture, &silent, WAITS);
        let mut reader = StandIn::start(
            Command::new("sh")
                .args(["-c", "exec 3<\"$1\"; echo ready; exec sleep 30", "sh"])
                .arg(fixture.dir.lock_path(&silent)),
        );
        reader.wait_for("ready");

        let result = force(&fixture, &silent, FORCE).await;

        assert!(
            matches!(result, Ok(EndedByForce::SessionHostEnded)),
            "{result:?}"
        );
        assert_eq!(host.ending_signal(), Some(Signal::TERM.as_raw()));
        assert!(reader.is_alive());
    }

    #[tokio::test]
    async fn the_session_host_of_the_name_in_another_directory_is_left_alone() {
        let here = Fixture::new();
        let elsewhere = Fixture::new();
        let api = name("api");
        here.leave_socket(&api);
        let mut host = StandIn::session_host(&here, &api, WAITS);
        let mut other = StandIn::session_host(&elsewhere, &api, WAITS);

        let result = force(&here, &api, FORCE).await;

        assert!(
            matches!(result, Ok(EndedByForce::SessionHostEnded)),
            "{result:?}"
        );
        assert_eq!(host.ending_signal(), Some(Signal::TERM.as_raw()));
        assert!(other.is_alive());
        assert!(elsewhere.dir.is_claimed(&api).unwrap());
    }

    #[tokio::test]
    async fn a_holder_that_is_another_program_is_left_alone() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let mut holder = StandIn::start(
            Command::new("flock")
                .arg("--no-fork")
                .arg(fixture.dir.lock_path(&api))
                .args(["sh", "-c", "echo ready; exec sleep 30", LAUNCH_COMMAND]),
        );
        holder.wait_for("ready");

        let result = force(&fixture, &api, FORCE).await;

        assert_not_signalled(&result, "is no session host");
        assert!(holder.is_alive());
        assert!(fixture.dir.socket_path(&api).exists());
    }

    #[tokio::test]
    async fn the_session_host_of_a_shell_is_ended() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let mut host = StandIn::agent_board(&fixture, &api, LAUNCH_SHELL_COMMAND, WAITS);
        host.wait_for("ready");

        let result = force(&fixture, &api, FORCE).await;

        assert!(
            matches!(result, Ok(EndedByForce::SessionHostEnded)),
            "{result:?}"
        );
        assert_eq!(host.ending_signal(), Some(Signal::TERM.as_raw()));
    }

    #[tokio::test]
    async fn a_session_host_from_before_the_rename_is_ended() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let mut host = StandIn::program("session-board", &fixture, &api, LAUNCH_COMMAND, WAITS);
        host.wait_for("ready");

        let result = force(&fixture, &api, FORCE).await;

        assert!(
            matches!(result, Ok(EndedByForce::SessionHostEnded)),
            "{result:?}"
        );
        assert_eq!(host.ending_signal(), Some(Signal::TERM.as_raw()));
    }

    #[tokio::test]
    async fn a_board_process_that_hosts_no_session_is_left_alone() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let mut server = StandIn::agent_board(&fixture, &api, "serve", WAITS);
        server.wait_for("ready");

        let result = force(&fixture, &api, FORCE).await;

        assert_not_signalled(&result, "agent-board serve");
        assert!(server.is_alive());
    }

    #[tokio::test]
    async fn the_calling_process_is_never_its_own_target() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let _claim = fixture.dir.claim(&api).unwrap();

        let result = force(&fixture, &api, FORCE).await;

        assert_not_signalled(&result, "this very process");
    }

    #[tokio::test]
    async fn a_holder_that_lets_go_before_the_signal_is_left_alone() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let mut holder = StandIn::session_host(&fixture, &api, WAITS);

        let (result, ()) = tokio::join!(force(&fixture, &api, LONG_HOLD), async {
            tokio::time::sleep(TIMINGS.after_force + LONG_HOLD.hold / 2).await;
            holder.stdin.write_all(b"\n").unwrap();
            holder.wait_for("released");
        });

        assert!(
            matches!(result, Ok(EndedByForce::Ordinarily(Ended::AlreadyEnding))),
            "{result:?}"
        );
        assert!(holder.is_alive());
        assert!(!fixture.dir.socket_path(&api).exists());
    }

    #[tokio::test]
    async fn a_session_host_that_exits_before_the_signal_was_already_ending() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let mut host = StandIn::session_host(&fixture, &api, "echo ready; read -r _");

        let (result, ()) = tokio::join!(force(&fixture, &api, LONG_HOLD), async {
            tokio::time::sleep(TIMINGS.after_force + LONG_HOLD.hold / 2).await;
            host.stdin.write_all(b"\n").unwrap();
            assert_eq!(host.ending_signal(), None);
        });

        assert!(
            matches!(result, Ok(EndedByForce::Ordinarily(Ended::AlreadyEnding))),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn neither_holder_is_signalled_when_the_name_changes_hands() {
        let fixture = Fixture::new();
        let api = name("api");
        fixture.leave_socket(&api);
        let mut first = StandIn::session_host(&fixture, &api, WAITS);
        // It waits for the lock, so it is ready only once the first has let go.
        let mut second = StandIn::agent_board(&fixture, &api, LAUNCH_COMMAND, WAITS);

        let (result, ()) = tokio::join!(force(&fixture, &api, LONG_HOLD), async {
            tokio::time::sleep(TIMINGS.after_force + LONG_HOLD.hold / 2).await;
            first.stdin.write_all(b"\n").unwrap();
            first.wait_for("released");
            second.wait_for("ready");
        });

        assert_not_signalled(&result, "holds it now");
        assert!(first.is_alive());
        assert!(second.is_alive());
    }

    #[tokio::test]
    async fn a_socket_that_answers_without_a_session_host_is_kept() {
        let fixture = Fixture::new();
        let api = name("api");
        let hello = Hello {
            versions: vec![0],
            ..session_host_hello()
        };
        let listener = fixture.bind(&api);
        let _still_listening = listener.try_clone().unwrap();
        let server = Fixture::serve(listener, hello, |_| async {});

        let result = force(&fixture, &api, FORCE).await;

        server.join().unwrap();
        assert_not_signalled(&result, "no process holds its name");
        assert!(fixture.dir.socket_path(&api).exists());
    }

    #[tokio::test]
    async fn an_unknown_name_stays_an_unknown_name() {
        let fixture = Fixture::new();
        let missing = name("missing");

        let result = force(&fixture, &missing, FORCE).await;

        assert!(matches!(
            result,
            Err(ForceError::Ending(EndError::UnknownName { .. }))
        ));
    }

    #[test]
    fn only_a_session_host_that_stands_in_the_way_needs_force() {
        let name = name("api");
        let reason = String::new;

        for error in [
            EndError::NotAnswering { name: name.clone() },
            EndError::NoCommonVersion {
                name: name.clone(),
                theirs: vec![0],
            },
            EndError::Unreachable {
                name: name.clone(),
                reason: reason(),
            },
            EndError::StillThere { name: name.clone() },
        ] {
            assert!(error.needs_force(), "{error}");
        }
        for error in [
            EndError::UnknownName { name: name.clone() },
            EndError::ContainerNotRemoved {
                name,
                reason: reason(),
            },
        ] {
            assert!(!error.needs_force(), "{error}");
        }
    }
}
