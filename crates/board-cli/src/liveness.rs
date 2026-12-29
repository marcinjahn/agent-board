//! Keep-alive: a session's lifeline and the Claude process it follows.

use std::env;
use std::iter;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use board_core::config::SESSION_KEY_VARIABLE;
use board_core::lifeline::is_live;
use board_core::procfs;
use board_core::settings::Settings;
use board_core::store::Store;
use board_session_host::pty::PROGRAM_PID_VARIABLE;

use crate::cage;
use crate::context::Context;

/// The variable agent-cage sets to the pid, on the host, of the wrapper that started the cage.
const CAGE_HOST_PID: &str = "AGENT_CAGE_HOST_PID";
/// How often a lifeline that was just started is looked at.
const HELD_POLL: Duration = Duration::from_millis(5);

/// The Claude Code process this process runs under, as a tool command or as a hook: the nearest
/// ancestor named `claude`. Without one, the value of `CLAUDE_PID`, which is passed on as it is.
#[must_use]
pub fn claude_pid() -> Option<String> {
    let fallback = env::var("CLAUDE_PID").ok().filter(|pid| !pid.is_empty());
    claude_pid_from(
        std::process::id(),
        procfs::command_name,
        procfs::parent,
        fallback,
    )
}

/// Whether the Claude Code this process runs under was itself started under another Claude Code.
/// This only says something where the process tree ends at the session's own surroundings, as in
/// a cage; on the host any shell that runs under a Claude Code would count.
#[must_use]
pub fn is_nested_run() -> bool {
    is_nested_run_from(std::process::id(), procfs::command_name, procfs::parent)
}

/// The process id on the host of the session this process runs in: in a cage the one agent-cage
/// reports, which is the wrapper's, or `None` for a nested run, which cannot be told apart from
/// the session by that; else the one of the nearest Claude Code process.
#[must_use]
pub fn session_pid_on_host() -> Option<u32> {
    session_pid_on_host_from(
        cage::in_this_cage(),
        env::var(CAGE_HOST_PID).ok(),
        is_nested_run,
        claude_pid,
    )
}

/// The process id that a session host gave the program this process runs under.
#[must_use]
pub fn program_pid() -> Option<String> {
    program_pid_from(|name| env::var(name).ok())
}

fn program_pid_from(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    Settings::new(lookup).value(PROGRAM_PID_VARIABLE)
}

/// The process id on the host of the session this process runs in, when its run is the session's
/// own: the program a session host started, which was given its process id as `program_pid`.
/// `session_pid` is [`session_pid_on_host`].
///
/// A `claude` the session starts itself inherits `program_pid`, but is not that program: on the
/// host its own process is the nearest `claude`, and in a cage, where every run has the wrapper's
/// process id, a nested run has none.
#[must_use]
pub fn own_session_pid(
    program_pid: Option<&str>,
    session_pid: impl FnOnce() -> Option<u32>,
) -> Option<u32> {
    let program_pid: u32 = program_pid?.parse().ok().filter(|&pid| pid > 0)?;
    session_pid().filter(|&pid| pid == program_pid)
}

/// [`session_pid_on_host`] from its sources. Only a positive number fitting `u32` is a pid.
fn session_pid_on_host_from(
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

/// Walks up from `start` until a process named `claude`, the init process, or one that cannot be
/// read, and answers `fallback` when it finds none.
fn claude_pid_from(
    start: u32,
    command_name: impl Fn(u32) -> Option<String>,
    parent: impl Fn(u32) -> Option<u32>,
    fallback: Option<String>,
) -> Option<String> {
    claude_ancestors(start, command_name, parent)
        .next()
        .map(|pid| pid.to_string())
        .or(fallback)
}

fn is_nested_run_from(
    start: u32,
    command_name: impl Fn(u32) -> Option<String>,
    parent: impl Fn(u32) -> Option<u32>,
) -> bool {
    claude_ancestors(start, command_name, parent)
        .nth(1)
        .is_some()
}

/// The processes named `claude` on the way up from `start`, nearest first. The walk ends at the
/// init process or at one that cannot be read.
fn claude_ancestors(
    start: u32,
    command_name: impl Fn(u32) -> Option<String>,
    parent: impl Fn(u32) -> Option<u32>,
) -> impl Iterator<Item = u32> {
    let mut next = Some(start);
    iter::from_fn(move || {
        while let Some(pid) = next.filter(|&pid| pid > 1) {
            let Some(name) = command_name(pid) else { break };
            next = parent(pid);
            if name == "claude" {
                return Some(pid);
            }
        }
        next = None;
        None
    })
}

/// Makes sure a process holds the session's lifeline for as long as its Claude Code runs, by
/// starting one detached unless one holds it already. `sid` is the session this process runs in.
///
/// Only the session's own program has a lifeline: a `claude` that the session starts itself, or one
/// that no session host started, gets none.
///
/// This never fails the command that calls it: a session that gets no lifeline is only shown as
/// not running. A lifeline that was started may not be held yet on return, which
/// [`wait_until_held`] waits for with the returned file. `None` says that the session gets none.
pub(crate) fn keep_alive(ctx: &Context, sid: &str) -> Option<PathBuf> {
    own_session_pid(program_pid().as_deref(), session_pid_on_host)?;
    let lifeline = Store::new(&ctx.endpoint.state_dir).lifeline_file(sid);
    if is_held(&lifeline) {
        return Some(lifeline);
    }
    let pid = claude_pid()?;
    // The lifeline is started through the checkout's launcher, which is the entry point that the
    // installation keeps current, and not through the running binary. `setsid -f` returns at once,
    // so waiting for it only reaps it.
    let started = Command::new("setsid")
        .arg("-f")
        .arg(ctx.checkout.agent_board())
        .args(["lifeline", sid, &pid])
        // It outlives the hook and asks the server nothing.
        .env_remove(SESSION_KEY_VARIABLE)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    started.success().then_some(lifeline)
}

/// Waits until a process holds `lifeline`, for `limit` at most.
pub(crate) fn wait_until_held(lifeline: &Path, limit: Duration) {
    let end = Instant::now() + limit;
    while !is_held(lifeline) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        sleep(HELD_POLL.min(left));
    }
}

/// Whether a process holds `lifeline`. One that cannot be probed is left to whatever holds it.
fn is_held(lifeline: &Path) -> bool {
    is_live(lifeline).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// A process table of `(pid, (command name, parent pid))`.
    struct Processes(HashMap<u32, (&'static str, u32)>);

    impl Processes {
        fn new(table: &[(u32, &'static str, u32)]) -> Self {
            Self(
                table
                    .iter()
                    .map(|&(pid, name, parent)| (pid, (name, parent)))
                    .collect(),
            )
        }

        fn claude_pid(&self, start: u32, fallback: Option<&str>) -> Option<String> {
            claude_pid_from(
                start,
                |pid| self.0.get(&pid).map(|&(name, _)| name.to_owned()),
                |pid| self.0.get(&pid).map(|&(_, parent)| parent),
                fallback.map(str::to_owned),
            )
        }

        fn is_nested_run(&self, start: u32) -> bool {
            is_nested_run_from(
                start,
                |pid| self.0.get(&pid).map(|&(name, _)| name.to_owned()),
                |pid| self.0.get(&pid).map(|&(_, parent)| parent),
            )
        }
    }

    fn pid(in_cage: bool, cage: Option<&str>, nested: bool, claude: Option<&str>) -> Option<u32> {
        session_pid_on_host_from(
            in_cage,
            cage.map(str::to_owned),
            || nested,
            || claude.map(str::to_owned),
        )
    }

    #[test]
    fn the_program_pid_is_read_under_its_new_name_and_else_under_its_old_one() {
        let new = ("CLAUDE_AGENT_BOARD_PROGRAM_PID", "42");
        let old = ("CLAUDE_SESSION_BOARD_PROGRAM_PID", "7");
        for (variables, expected) in [
            (&[new][..], Some("42")),
            (&[old], Some("7")),
            (&[old, new], Some("42")),
            (&[], None),
        ] {
            let pid = program_pid_from(|name| {
                variables
                    .iter()
                    .find(|(variable, _)| *variable == name)
                    .map(|&(_, value)| value.to_owned())
            });
            assert_eq!(pid.as_deref(), expected, "{variables:?}");
        }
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
        let pid = session_pid_on_host_from(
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
    fn only_the_program_of_its_session_host_has_its_own_session_pid() {
        let own = |program_pid, session| own_session_pid(program_pid, || session);

        assert_eq!(own(Some("4242"), Some(4242)), Some(4242));
        assert_eq!(own(Some("4294967295"), Some(u32::MAX)), Some(u32::MAX));
        assert_eq!(own(Some("4242"), Some(5151)), None);
        assert_eq!(own(Some("4242"), None), None);
        for text in ["", "0", "-5", "12x", "x", " 7", "4.2", "4294967296"] {
            assert_eq!(own(Some(text), Some(0)), None, "{text:?}");
            assert_eq!(own(Some(text), Some(7)), None, "{text:?}");
        }
    }

    #[test]
    fn the_processes_are_looked_at_only_for_a_run_given_a_program_pid() {
        let not_looked_at = || panic!("no need to look at the processes");

        assert_eq!(own_session_pid(None, not_looked_at), None);
        assert_eq!(own_session_pid(Some("x"), not_looked_at), None);
    }

    #[test]
    fn the_nearest_claude_ancestor_wins() {
        let processes = Processes::new(&[
            (50, "agent-board", 40),
            (40, "bash", 30),
            (30, "claude", 20),
            (20, "claude", 10),
            (10, "systemd", 1),
        ]);

        assert_eq!(processes.claude_pid(50, Some("123")), Some("30".to_owned()));
    }

    #[test]
    fn the_start_itself_may_be_claude() {
        let processes = Processes::new(&[(50, "claude", 1)]);

        assert_eq!(processes.claude_pid(50, None), Some("50".to_owned()));
    }

    #[test]
    fn the_command_name_must_be_exactly_claude() {
        let processes = Processes::new(&[
            (50, "claude-code", 40),
            (40, "claudex", 30),
            (30, "Claude", 1),
        ]);

        assert_eq!(processes.claude_pid(50, None), None);
    }

    #[test]
    fn without_a_claude_ancestor_the_fallback_is_passed_on() {
        let processes = Processes::new(&[(50, "agent-board", 40), (40, "bash", 1)]);

        assert_eq!(
            processes.claude_pid(50, Some("123")),
            Some("123".to_owned())
        );
        assert_eq!(processes.claude_pid(50, None), None);
    }

    #[test]
    fn an_unreadable_process_ends_the_walk() {
        let processes = Processes::new(&[(50, "agent-board", 40), (30, "claude", 1)]);

        assert_eq!(
            processes.claude_pid(50, Some("123")),
            Some("123".to_owned())
        );
        assert_eq!(processes.claude_pid(60, None), None);
    }

    #[test]
    fn one_claude_above_is_not_a_nested_run() {
        let processes =
            Processes::new(&[(50, "agent-board", 40), (40, "bash", 30), (30, "claude", 1)]);

        assert!(!processes.is_nested_run(50));
    }

    #[test]
    fn a_second_claude_directly_above_the_first_is_a_nested_run() {
        let processes = Processes::new(&[
            (50, "agent-board", 40),
            (40, "claude", 30),
            (30, "claude", 1),
        ]);

        assert!(processes.is_nested_run(50));
    }

    #[test]
    fn a_second_claude_with_shells_between_is_a_nested_run() {
        let processes = Processes::new(&[
            (50, "agent-board", 45),
            (45, "sh", 40),
            (40, "claude", 35),
            (35, "bash", 30),
            (30, "claude", 1),
        ]);

        assert!(processes.is_nested_run(50));
    }

    #[test]
    fn without_a_claude_above_there_is_no_nested_run() {
        let processes = Processes::new(&[(50, "agent-board", 40), (40, "bash", 1)]);

        assert!(!processes.is_nested_run(50));
    }

    #[test]
    fn an_unreadable_process_before_the_second_claude_ends_the_walk() {
        let processes = Processes::new(&[
            (50, "agent-board", 40),
            (40, "claude", 35),
            (30, "claude", 1),
        ]);

        assert!(!processes.is_nested_run(50));
    }

    #[test]
    fn the_start_itself_may_be_the_nested_claude() {
        let processes = Processes::new(&[(50, "claude", 40), (40, "bash", 30), (30, "claude", 1)]);

        assert!(processes.is_nested_run(50));
    }
}
