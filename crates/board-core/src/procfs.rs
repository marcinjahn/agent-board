//! Process information from `/proc`.
//!
//! Every query answers `None` when the process does not exist or cannot be
//! read: a vanished process is an ordinary outcome, not an error.

use std::{fs, io};

use rustix::process::{Pid, test_kill_process};

/// The process id of `init`, the root of every process tree.
const INIT_PID: u32 = 1;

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
    parse_parent(&stat(pid)?)
}

/// The id of the kernel session the process belongs to. A process that has exited and only waits
/// to be reaped belongs to none.
#[must_use]
pub fn session(pid: u32) -> Option<u32> {
    parse_session(&stat(pid)?)
}

/// The pids of all processes that `/proc` shows.
///
/// # Errors
///
/// Returns the I/O error when `/proc` cannot be listed.
pub fn processes() -> io::Result<Vec<u32>> {
    let mut pids = Vec::new();
    for entry in fs::read_dir("/proc")? {
        let name = entry?.file_name();
        pids.extend(name.to_str().and_then(|name| name.parse::<u32>().ok()));
    }
    Ok(pids)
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

fn stat(pid: u32) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/stat")).ok()
}

/// The parent's pid as `/proc/PID/stat` gives it.
fn parse_parent(stat: &str) -> Option<u32> {
    fields_after_command(stat)?.nth(1)?.parse().ok()
}

/// The kernel session as `/proc/PID/stat` gives it, `None` for a process that has exited.
fn parse_session(stat: &str) -> Option<u32> {
    let mut fields = fields_after_command(stat)?;
    let state = fields.next()?;
    if matches!(state, "Z" | "X" | "x") {
        return None;
    }
    fields.nth(2)?.parse().ok()
}

/// The fields of `/proc/PID/stat` after the command: state, ppid, process group, session, ...
fn fields_after_command(stat: &str) -> Option<impl Iterator<Item = &str>> {
    // The command name sits in parentheses and may itself contain spaces
    // and parentheses, so only the last `)` reliably ends it.
    let (_, after_command) = stat.rsplit_once(')')?;
    Some(after_command.split_whitespace())
}

#[cfg(test)]
mod tests {
    use std::process::{Child, Command, Stdio};
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use super::*;

    const NAME_TIMEOUT: Duration = Duration::from_secs(5);
    const NAME_POLL: Duration = Duration::from_millis(5);

    fn spawn_sleeper() -> Child {
        Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .spawn()
            .expect("sleep is available")
    }

    /// Polls until the child is named `sleep`, which only its exec makes true: until then it still
    /// carries the test's name. Gives up at the limit with the name seen last.
    fn wait_for_sleep_name(pid: u32) -> Option<String> {
        let deadline = Instant::now() + NAME_TIMEOUT;
        loop {
            let name = command_name(pid);
            if name.as_deref() == Some("sleep") || Instant::now() >= deadline {
                return name;
            }
            sleep(NAME_POLL);
        }
    }

    #[test]
    fn current_process_matches_its_own_stat() {
        let pid = std::process::id();

        assert_eq!(parent(pid), Some(std::os::unix::process::parent_id()));
        assert!(can_signal(pid));
    }

    #[test]
    fn spawned_child_is_described() {
        let mut child = spawn_sleeper();
        let pid = child.id();
        let name = wait_for_sleep_name(pid);
        let child_parent = parent(pid);
        let signalable = can_signal(pid);

        child.kill().expect("child is killed");
        child.wait().expect("child is reaped");

        assert_eq!(
            name.as_deref(),
            Some("sleep"),
            "the child was still named {name:?} after {NAME_TIMEOUT:?}"
        );
        assert_eq!(child_parent, Some(std::process::id()));
        assert!(signalable);
    }

    #[test]
    fn reaped_child_is_gone() {
        let mut child = spawn_sleeper();
        let pid = child.id();
        child.kill().expect("child is killed");
        child.wait().expect("child is reaped");

        assert_eq!(command_name(pid), None);
        assert_eq!(parent(pid), None);
        assert!(!can_signal(pid));
    }

    #[test]
    fn nonexistent_pid_is_unknown() {
        let pid = u32::MAX;

        assert_eq!(command_name(pid), None);
        assert_eq!(parent(pid), None);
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
        let line = "4242 (odd) (name) S 17 4242 99 34816 4242 4194304 100 0";

        assert_eq!(parse_parent(line), Some(17));
        assert_eq!(parse_session(line), Some(99));
    }

    #[test]
    fn an_exited_process_belongs_to_no_session() {
        assert_eq!(parse_session("4242 (sleep) Z 17 4242 99 0 -1"), None);
    }

    #[test]
    fn a_child_is_listed_in_the_session_of_its_parent() {
        let mut child = spawn_sleeper();
        let pid = child.id();
        let listed = processes().expect("/proc is listed").contains(&pid);
        let child_session = session(pid);

        child.kill().expect("child is killed");
        child.wait().expect("child is reaped");

        assert!(listed);
        assert!(child_session.is_some());
        assert_eq!(child_session, session(std::process::id()));
        assert_eq!(session(pid), None);
    }

    #[test]
    fn stat_parser_rejects_truncated_input() {
        assert_eq!(parse_parent("4242 (short) S"), None);
        assert_eq!(parse_parent("no parentheses"), None);
        assert_eq!(parse_session("4242 (short) S 17 4242"), None);
        assert_eq!(parse_session("no parentheses"), None);
    }
}
