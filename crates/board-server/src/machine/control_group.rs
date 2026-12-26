//! What the control group of a container says of its CPU time and memory.

use std::path::Path;

use super::reading::{ReadFailure, read_file};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GroupUse {
    /// The CPU time it has used, in microseconds.
    pub cpu_usec: u64,
    /// Its memory without the file cache.
    pub memory_bytes: u64,
}

/// Reads the group in `directory`. It blocks.
pub(super) fn read(directory: &Path) -> Result<GroupUse, ReadFailure> {
    let cpu_usec = read_file(&directory.join("cpu.stat"), |stat| {
        figure(stat, "usage_usec")
    })?;
    let current: u64 = read_file(&directory.join("memory.current"), |text| {
        text.trim().parse().ok()
    })?;
    let file_cache = read_file(&directory.join("memory.stat"), |stat| {
        figure(stat, "inactive_file")?.checked_add(figure(stat, "active_file")?)
    })?;
    Ok(GroupUse {
        cpu_usec,
        // The files are read one after the other, so the cache can be above the whole.
        memory_bytes: current.saturating_sub(file_cache),
    })
}

fn figure(stat: &str, name: &str) -> Option<u64> {
    stat.lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(key, value)| (key == name).then_some(value))?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use std::{fs, io};

    use super::*;

    const CPU: &str = "usage_usec 2500000\nuser_usec 2000000\nsystem_usec 500000\n";

    fn read_group(files: &[(&str, &str)]) -> Result<GroupUse, ReadFailure> {
        let directory = tempfile::tempdir().unwrap();
        for (name, content) in files {
            fs::write(directory.path().join(name), content).unwrap();
        }
        read(directory.path())
    }

    fn with_memory(current: &str, stat: &str) -> Result<GroupUse, ReadFailure> {
        read_group(&[
            ("cpu.stat", CPU),
            ("memory.current", current),
            ("memory.stat", stat),
        ])
    }

    #[test]
    fn the_file_cache_is_not_in_the_memory() {
        assert_eq!(
            with_memory(
                "10000\n",
                "anon 6500\nfile 3500\ninactive_file 3000\nactive_file 500\n"
            ),
            Ok(GroupUse {
                cpu_usec: 2_500_000,
                memory_bytes: 6500,
            })
        );
    }

    #[test]
    fn a_file_cache_above_the_whole_leaves_no_memory() {
        let group = with_memory("10000\n", "inactive_file 12000\nactive_file 0\n").unwrap();
        assert_eq!(group.memory_bytes, 0);
    }

    #[test]
    fn a_missing_line_fails_the_group() {
        for stat in ["inactive_file 1\n", "active_file 1\n", ""] {
            assert_eq!(
                with_memory("10000\n", stat),
                Err(ReadFailure::NotUnderstood),
                "{stat:?}"
            );
        }
        assert_eq!(
            read_group(&[("cpu.stat", "user_usec 1\n")]),
            Err(ReadFailure::NotUnderstood)
        );
    }

    #[test]
    fn a_missing_file_fails_the_group() {
        assert_eq!(
            read_group(&[("cpu.stat", CPU), ("memory.current", "10000\n")]),
            Err(ReadFailure::Unreadable(io::ErrorKind::NotFound))
        );
    }
}
