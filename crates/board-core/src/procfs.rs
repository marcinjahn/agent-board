//! Process information from `/proc`.
//!
//! Every query answers `None` when the process does not exist or cannot be
//! read: a vanished process is an ordinary outcome, not an error.

use std::fs;

use rustix::param::clock_ticks_per_second;
use rustix::process::{Pid, test_kill_process};

/// The process id of `init`, the root of every process tree.
const INIT_PID: u32 = 1;

/// The fields of `/proc/PID/stat` this module needs.
#[derive(Debug, PartialEq, Eq)]
struct Stat {
    parent: u32,
    session: u32,
    tty_nr: i32,
    /// Start time in clock ticks after boot.
    start_ticks: u64,
}

impl Stat {
    fn read(pid: u32) -> Option<Self> {
        Self::parse(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
    }

    fn parse(content: &str) -> Option<Self> {
        // The command name sits in parentheses and may itself contain spaces
        // and parentheses, so only the last `)` reliably ends it.
        let (_, after_command) = content.rsplit_once(')')?;
        let mut fields = after_command.split_whitespace();
        // Fields after the command: state, ppid, pgrp, session, tty_nr, ...,
        // with starttime as field 22 overall, i.e. the 20th after the command.
        let parent = fields.nth(1)?.parse().ok()?;
        let session = fields.nth(1)?.parse().ok()?;
        let tty_nr = fields.next()?.parse().ok()?;
        let start_ticks = fields.nth(14)?.parse().ok()?;
        Some(Self {
            parent,
            session,
            tty_nr,
            start_ticks,
        })
    }
}

/// The process's command name, as `ps -o comm=` prints it (at most 15 characters).
#[must_use]
pub fn command_name(pid: u32) -> Option<String> {
    let mut comm = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    if comm.ends_with('\n') {
        comm.pop();
    }
    Some(comm)
}

/// The pid of the process's parent.
#[must_use]
pub fn parent(pid: u32) -> Option<u32> {
    Stat::read(pid).map(|stat| stat.parent)
}

/// The id of the session the process belongs to.
#[must_use]
pub fn session_id(pid: u32) -> Option<u32> {
    Stat::read(pid).map(|stat| stat.session)
}

/// Whether the process has a controlling terminal.
#[must_use]
pub fn has_controlling_terminal(pid: u32) -> Option<bool> {
    Stat::read(pid).map(|stat| stat.tty_nr != 0)
}

/// Whole seconds since the process started, as `ps -o etimes=` prints them.
#[must_use]
pub fn elapsed_seconds(pid: u32) -> Option<u64> {
    let start_ticks = Stat::read(pid)?.start_ticks;
    let boot_time = boot_time_seconds()?;
    let started_at = boot_time.checked_add(start_ticks / clock_ticks_per_second())?;
    let now = u64::try_from(jiff::Timestamp::now().as_second()).ok()?;
    // A start time slightly ahead of the clock still reads as just started.
    Some(now.saturating_sub(started_at))
}

/// Whether signal 0 can be sent to the process, which is what `kill -0` tests.
///
/// A process that exists but belongs to someone else cannot be signalled, so
/// it counts as `false`.
#[must_use]
pub fn can_signal(pid: u32) -> bool {
    i32::try_from(pid)
        .ok()
        .and_then(Pid::from_raw)
        .is_some_and(|pid| test_kill_process(pid).is_ok())
}

/// `pid` followed by its ancestors, nearest first, up to and including pid 1 or the first one
/// whose parent is unknown.
#[must_use]
pub fn self_and_ancestors(pid: u32, parent: impl Fn(u32) -> Option<u32>) -> Vec<u32> {
    let mut pids = vec![pid];
    let mut current = pid;
    while current != INIT_PID {
        match parent(current) {
            Some(next) if next != 0 && !pids.contains(&next) => {
                pids.push(next);
                current = next;
            }
            _ => break,
        }
    }
    pids
}

/// The system boot time as seconds since the epoch.
fn boot_time_seconds() -> Option<u64> {
    fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use std::process::{Child, Command, Stdio};

    use super::*;

    fn spawn_sleeper() -> Child {
        Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .spawn()
            .expect("sleep is available")
    }

    fn own_stat() -> Stat {
        Stat::parse(&fs::read_to_string("/proc/self/stat").expect("own stat is readable"))
            .expect("own stat parses")
    }

    #[test]
    fn current_process_matches_its_own_stat() {
        let pid = std::process::id();
        let stat = own_stat();

        assert_eq!(parent(pid), Some(std::os::unix::process::parent_id()));
        assert_eq!(session_id(pid), Some(stat.session));
        assert_eq!(has_controlling_terminal(pid), Some(stat.tty_nr != 0));
        assert!(can_signal(pid));
    }

    #[test]
    fn spawned_child_is_described() {
        let mut child = spawn_sleeper();
        let pid = child.id();

        assert_eq!(command_name(pid).as_deref(), Some("sleep"));
        assert_eq!(parent(pid), Some(std::process::id()));
        assert!(elapsed_seconds(pid).is_some_and(|seconds| seconds < 5));
        assert!(can_signal(pid));

        child.kill().expect("child is killed");
        child.wait().expect("child is reaped");
    }

    #[test]
    fn reaped_child_is_gone() {
        let mut child = spawn_sleeper();
        let pid = child.id();
        child.kill().expect("child is killed");
        child.wait().expect("child is reaped");

        assert_eq!(command_name(pid), None);
        assert_eq!(parent(pid), None);
        assert_eq!(session_id(pid), None);
        assert_eq!(has_controlling_terminal(pid), None);
        assert_eq!(elapsed_seconds(pid), None);
        assert!(!can_signal(pid));
    }

    #[test]
    fn nonexistent_pid_is_unknown() {
        let pid = u32::MAX;

        assert_eq!(command_name(pid), None);
        assert_eq!(parent(pid), None);
        assert_eq!(session_id(pid), None);
        assert_eq!(has_controlling_terminal(pid), None);
        assert_eq!(elapsed_seconds(pid), None);
        assert!(!can_signal(pid));
    }

    #[test]
    fn the_ancestors_are_listed_nearest_first_up_to_init() {
        let parents = |pid| match pid {
            4240 => Some(4100),
            4100 => Some(4099),
            4099 => Some(1),
            1 => Some(0),
            _ => None,
        };

        assert_eq!(self_and_ancestors(4240, parents), [4240, 4100, 4099, 1]);
    }

    #[test]
    fn the_ancestors_end_at_an_unknown_parent_or_a_loop() {
        assert_eq!(
            self_and_ancestors(30, |pid| (pid == 30).then_some(20)),
            [30, 20]
        );
        assert_eq!(
            self_and_ancestors(30, |pid| Some(if pid == 30 { 20 } else { 30 })),
            [30, 20]
        );
        assert_eq!(self_and_ancestors(30, |_| Some(0)), [30]);
    }

    #[test]
    fn the_own_ancestors_start_with_the_own_pid_and_its_parent() {
        let pids = self_and_ancestors(std::process::id(), parent);

        assert_eq!(pids.first(), Some(&std::process::id()));
        assert_eq!(pids.get(1), Some(&std::os::unix::process::parent_id()));
    }

    #[test]
    fn stat_parser_splits_after_the_last_parenthesis() {
        let line = "4242 (odd) (name) S 17 4242 99 34816 4242 4194304 100 0 0 0 1 2 0 0 20 0 1 0 \
                    123456 1000 10 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 3 0 0 0 0 0";

        assert_eq!(
            Stat::parse(line),
            Some(Stat {
                parent: 17,
                session: 99,
                tty_nr: 34816,
                start_ticks: 123_456,
            })
        );
    }

    #[test]
    fn stat_parser_rejects_truncated_input() {
        assert_eq!(Stat::parse("4242 (short) S 17"), None);
        assert_eq!(Stat::parse("no parentheses"), None);
    }
}
