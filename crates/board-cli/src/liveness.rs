//! Keep-alive: a session's lifeline and the Claude process it follows.

use std::env;
use std::iter;
use std::process::{Command, Stdio};

use board_core::lifeline::is_live;
use board_core::procfs;
use board_core::store::Store;

use crate::context::Context;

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
/// starting one detached unless one holds it already.
///
/// This never fails the command that calls it: a session that gets no lifeline is only shown as
/// not running.
pub fn keep_alive(ctx: &Context, sid: &str) {
    if env::var("SESSION_BOARD_LIFELINE").is_ok_and(|value| value == "off") {
        return;
    }
    let store = Store::new(&ctx.endpoint.state_dir);
    // A lifeline file that cannot be probed is left to whatever holds it.
    if is_live(&store.lifeline_file(sid)).unwrap_or(true) {
        return;
    }
    let Some(pid) = claude_pid() else {
        return;
    };
    // The lifeline is started through the checkout's launcher, which is the entry point that the
    // installation keeps current, and not through the running binary. `setsid -f` returns at once,
    // so waiting for it only reaps it.
    let _ = Command::new("setsid")
        .arg("-f")
        .arg(ctx.checkout.session_board())
        .args(["lifeline", sid, &pid])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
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

    #[test]
    fn the_nearest_claude_ancestor_wins() {
        let processes = Processes::new(&[
            (50, "session-board", 40),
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
        let processes = Processes::new(&[(50, "session-board", 40), (40, "bash", 1)]);

        assert_eq!(
            processes.claude_pid(50, Some("123")),
            Some("123".to_owned())
        );
        assert_eq!(processes.claude_pid(50, None), None);
    }

    #[test]
    fn an_unreadable_process_ends_the_walk() {
        let processes = Processes::new(&[(50, "session-board", 40), (30, "claude", 1)]);

        assert_eq!(
            processes.claude_pid(50, Some("123")),
            Some("123".to_owned())
        );
        assert_eq!(processes.claude_pid(60, None), None);
    }

    #[test]
    fn one_claude_above_is_not_a_nested_run() {
        let processes = Processes::new(&[
            (50, "session-board", 40),
            (40, "bash", 30),
            (30, "claude", 1),
        ]);

        assert!(!processes.is_nested_run(50));
    }

    #[test]
    fn a_second_claude_directly_above_the_first_is_a_nested_run() {
        let processes = Processes::new(&[
            (50, "session-board", 40),
            (40, "claude", 30),
            (30, "claude", 1),
        ]);

        assert!(processes.is_nested_run(50));
    }

    #[test]
    fn a_second_claude_with_shells_between_is_a_nested_run() {
        let processes = Processes::new(&[
            (50, "session-board", 45),
            (45, "sh", 40),
            (40, "claude", 35),
            (35, "bash", 30),
            (30, "claude", 1),
        ]);

        assert!(processes.is_nested_run(50));
    }

    #[test]
    fn without_a_claude_above_there_is_no_nested_run() {
        let processes = Processes::new(&[(50, "session-board", 40), (40, "bash", 1)]);

        assert!(!processes.is_nested_run(50));
    }

    #[test]
    fn an_unreadable_process_before_the_second_claude_ends_the_walk() {
        let processes = Processes::new(&[
            (50, "session-board", 40),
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
