//! The processes of the machine, from one walk of the `/proc` directory.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use super::reading::{ReadFailure, read_file};

/// A process. Its pid alone can be used again by a later one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ProcessKey {
    pub pid: u32,
    /// When it started, in ticks since the machine started.
    pub started: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Process {
    pub key: ProcessKey,
    /// The pid of its parent.
    pub parent: u32,
    /// The CPU time it used itself, in ticks.
    pub own: u64,
    /// The CPU time of the ended children it waited for, in ticks.
    pub waited: u64,
}

impl Process {
    /// All CPU time it accounts for, in ticks.
    pub fn total(&self) -> u64 {
        self.own.saturating_add(self.waited)
    }
}

/// The processes that one walk saw, by pid.
#[derive(Debug, Clone, Default)]
pub(super) struct ProcessTable(HashMap<u32, Process>);

impl ProcessTable {
    pub fn by_pid(&self, pid: u32) -> Option<&Process> {
        self.0.get(&pid)
    }

    pub fn find(&self, key: ProcessKey) -> Option<&Process> {
        self.by_pid(key.pid).filter(|process| process.key == key)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Process> {
        self.0.values()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl FromIterator<Process> for ProcessTable {
    fn from_iter<I: IntoIterator<Item = Process>>(processes: I) -> Self {
        Self(
            processes
                .into_iter()
                .map(|process| (process.key.pid, process))
                .collect(),
        )
    }
}

/// Reads every process of `proc_directory`. One that ends meanwhile, or whose line is broken, is
/// left out. It blocks.
pub(super) fn walk(proc_directory: &Path) -> Result<ProcessTable, ReadFailure> {
    let entries =
        fs::read_dir(proc_directory).map_err(|error| ReadFailure::Unreadable(error.kind()))?;
    Ok(entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter_map(|pid| read(proc_directory, pid))
        .collect())
}

/// Reads the process `pid`, `None` when there is none or its line is broken. It blocks.
pub(super) fn read(proc_directory: &Path, pid: u32) -> Option<Process> {
    let stat = fs::read(proc_directory.join(pid.to_string()).join("stat")).ok()?;
    parse(pid, &stat)
}

/// The time since the machine started in ticks, on the scale of [`ProcessKey::started`]. It
/// blocks.
pub(super) fn uptime(proc_directory: &Path, ticks_per_second: u64) -> Result<u64, ReadFailure> {
    read_file(&proc_directory.join("uptime"), |text| {
        uptime_ticks(text, ticks_per_second)
    })
}

/// The process that the content of its file `stat` describes.
fn parse(pid: u32, stat: &[u8]) -> Option<Process> {
    // The name before the last `)` can hold spaces, brackets and bytes that are no UTF-8.
    let name_end = stat.iter().rposition(|&byte| byte == b')')?;
    let after_name = std::str::from_utf8(stat.get(name_end + 1..)?).ok()?;
    let fields: Vec<&str> = after_name.split_ascii_whitespace().collect();
    // The numbers are those of proc_pid_stat(5); the first field after the name is number 3.
    let field = |number: usize| fields.get(number - 3).copied();
    let own = |number| field(number)?.parse::<u64>().ok();
    // The kernel gives these as signed numbers.
    let waited = |number| {
        let ticks: i64 = field(number)?.parse().ok()?;
        Some(u64::try_from(ticks).unwrap_or(0))
    };
    Some(Process {
        key: ProcessKey {
            pid,
            started: field(22)?.parse().ok()?,
        },
        parent: field(4)?.parse().ok()?,
        own: own(14)?.saturating_add(own(15)?),
        waited: waited(16)?.saturating_add(waited(17)?),
    })
}

/// The first number of `/proc/uptime`, seconds with a fraction, in whole ticks.
fn uptime_ticks(uptime: &str, ticks_per_second: u64) -> Option<u64> {
    let (seconds, fraction) = uptime.split_ascii_whitespace().next()?.split_once('.')?;
    let parts_per_second = 10_u64.checked_pow(u32::try_from(fraction.len()).ok()?)?;
    let parts: u64 = fraction.parse().ok()?;
    seconds
        .parse::<u64>()
        .ok()?
        .checked_mul(ticks_per_second)?
        .checked_add(parts.checked_mul(ticks_per_second)? / parts_per_second)
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    /// The content of a file `stat` with these values and made-up other ones.
    fn stat(name: &str, state: char, parent: u32, times: [i64; 4], started: u64) -> String {
        let [user, system, waited_user, waited_system] = times;
        format!(
            "70 ({name}) {state} {parent} 70 70 0 -1 4194304 11 12 13 14 {user} {system} \
             {waited_user} {waited_system} 20 0 1 0 {started} 1000 100 18446744073709551615\n"
        )
    }

    fn process(started: u64, parent: u32, own: u64, waited: u64) -> Process {
        Process {
            key: ProcessKey { pid: 70, started },
            parent,
            own,
            waited,
        }
    }

    #[test]
    fn a_process_has_its_parent_start_and_times() {
        let line = stat("worker", 'S', 60, [5, 6, 7, 8], 900);
        assert_eq!(parse(70, line.as_bytes()), Some(process(900, 60, 11, 15)));
    }

    #[test]
    fn a_name_with_spaces_and_brackets_shifts_no_field() {
        for name in ["two words", "a) R 1 2", "((", ") S 9 9 9"] {
            let line = stat(name, 'R', 60, [5, 6, 7, 8], 900);
            assert_eq!(
                parse(70, line.as_bytes()),
                Some(process(900, 60, 11, 15)),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_name_that_is_no_utf8_does_no_harm() {
        let mut line = b"70 (\xff\xfe".to_vec();
        line.extend_from_slice(&stat("x", 'S', 60, [5, 6, 7, 8], 900).as_bytes()[5..]);
        assert_eq!(parse(70, &line), Some(process(900, 60, 11, 15)));
    }

    #[test]
    fn an_ended_process_nobody_waited_for_yet_has_its_times() {
        let line = stat("ended", 'Z', 60, [40, 2, 0, 0], 900);
        assert_eq!(parse(70, line.as_bytes()), Some(process(900, 60, 42, 0)));
    }

    #[test]
    fn negative_waited_time_counts_as_none() {
        let line = stat("odd", 'S', 60, [5, 6, -7, 8], 900);
        assert_eq!(parse(70, line.as_bytes()), Some(process(900, 60, 11, 8)));
    }

    #[test]
    fn a_short_or_broken_line_is_no_process() {
        let whole = stat("worker", 'S', 60, [5, 6, 7, 8], 900);
        let short = whole.split(" 900 ").next().unwrap();
        let broken = whole.replace(" 900 ", " soon ");
        for line in ["", "70 worker S 60", "70 (worker)", short, &broken] {
            assert_eq!(parse(70, line.as_bytes()), None, "{line:?}");
        }
    }

    #[test]
    fn the_uptime_is_told_in_ticks() {
        assert_eq!(uptime_ticks("1234.56 9999.99\n", 100), Some(123_456));
        assert_eq!(uptime_ticks("1234.56 9999.99\n", 250), Some(308_640));
        assert_eq!(uptime_ticks("2.05 1.00\n", 10), Some(20));
        for uptime in ["", "soon", "12", "x.10 1.00", "1.x 1.00"] {
            assert_eq!(uptime_ticks(uptime, 100), None, "{uptime:?}");
        }
    }

    #[test]
    fn a_walk_finds_the_processes_and_leaves_out_what_is_none() {
        let directory = tempfile::tempdir().unwrap();
        let add = |name: &str| {
            let path = directory.path().join(name);
            fs::create_dir(&path).unwrap();
            path
        };
        let line = stat("worker", 'S', 60, [5, 6, 7, 8], 900);
        fs::write(add("70").join("stat"), &line).unwrap();
        fs::write(add("71").join("stat"), "71 (broken").unwrap();
        // What a process that ends between the listing and the read looks like.
        add("72");
        fs::write(add("sys").join("stat"), &line).unwrap();
        fs::write(directory.path().join("uptime"), "10.00 5.00\n").unwrap();

        let table = walk(directory.path()).unwrap();

        assert_eq!(
            table.iter().collect::<Vec<_>>(),
            [&process(900, 60, 11, 15)]
        );
        assert_eq!(uptime(directory.path(), 100), Ok(1000));
    }

    #[test]
    fn a_directory_that_is_not_there_fails_the_walk() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("proc");
        let failure = ReadFailure::Unreadable(io::ErrorKind::NotFound);
        assert_eq!(walk(&missing).unwrap_err(), failure);
        assert_eq!(uptime(&missing, 100), Err(failure));
    }

    #[test]
    fn a_pid_used_again_is_another_process() {
        let table: ProcessTable = [process(900, 60, 0, 0)].into_iter().collect();
        assert!(
            table
                .find(ProcessKey {
                    pid: 70,
                    started: 900
                })
                .is_some()
        );
        assert!(
            table
                .find(ProcessKey {
                    pid: 70,
                    started: 100
                })
                .is_none()
        );
    }
}
