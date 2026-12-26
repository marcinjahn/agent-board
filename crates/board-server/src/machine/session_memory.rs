//! The memory of the processes of a session on the host, and how often it is read.

use std::path::Path;
use std::time::Duration;

use super::processes::Process;
use super::reading::read_file;

/// How long reading the memory of all sessions may take at every sample.
const QUICK_PASS: Duration = Duration::from_millis(100);
/// The most samples from one reading of the memory to the next.
const MOST_SAMPLES: u32 = 6;

/// The memory of `members` in bytes. One whose memory cannot be read, because it ended or belongs
/// to another user, is left out. It blocks.
pub(super) fn of_members(proc_directory: &Path, members: &[Process]) -> u64 {
    members
        .iter()
        .filter_map(|process| {
            let directory = proc_directory.join(process.key.pid.to_string());
            read_file(&directory.join("smaps_rollup"), memory_bytes).ok()
        })
        .fold(0, u64::saturating_add)
}

/// How many samples there are from one reading of the memory to the next, when the last one took
/// `pass`.
pub(super) fn samples_between_readings(pass: Duration) -> u32 {
    let passes = pass.as_nanos().div_ceil(QUICK_PASS.as_nanos());
    u32::try_from(passes)
        .unwrap_or(MOST_SAMPLES)
        .clamp(1, MOST_SAMPLES)
}

/// The memory of a process as its file `smaps_rollup` tells it, each shared page divided among
/// the processes that share it.
fn memory_bytes(rollup: &str) -> Option<u64> {
    let bytes = |name: &str| {
        let value = rollup.lines().find_map(|line| line.strip_prefix(name))?;
        let kibibytes: u64 = value.split_ascii_whitespace().next()?.parse().ok()?;
        kibibytes.checked_mul(1024)
    };
    // The whole figure also has the pages of mapped files, which the machine counts as available.
    match (bytes("Pss_Anon:"), bytes("Pss_Shmem:")) {
        (None, None) => bytes("Pss:"),
        (anonymous, shared) => anonymous.unwrap_or(0).checked_add(shared.unwrap_or(0)),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::machine::processes::ProcessKey;

    const ROLLUP: &str = "00400000-7ffd00000000 ---p 00000000 00:00 0    [rollup]\n\
                          Rss:                9000 kB\n\
                          Pss:                5000 kB\n\
                          Pss_Dirty:          4000 kB\n\
                          Pss_Anon:           3000 kB\n\
                          Pss_File:           1900 kB\n\
                          Pss_Shmem:           100 kB\n";

    #[test]
    fn the_memory_of_a_process_is_its_part_of_anonymous_and_shared_memory() {
        assert_eq!(memory_bytes(ROLLUP), Some(3100 * 1024));
    }

    #[test]
    fn a_kernel_that_does_not_tell_the_parts_gives_the_whole() {
        assert_eq!(
            memory_bytes("Rss: 9000 kB\nPss: 5000 kB\nShared_Clean: 1 kB\n"),
            Some(5000 * 1024)
        );
    }

    #[test]
    fn a_file_without_figures_gives_none() {
        for rollup in ["", "Rss: 9000 kB\n", "Pss: many kB\n"] {
            assert_eq!(memory_bytes(rollup), None, "{rollup:?}");
        }
    }

    #[test]
    fn members_whose_memory_cannot_be_read_are_left_out() {
        let directory = tempfile::tempdir().unwrap();
        let path = |pid: u32| directory.path().join(pid.to_string());
        for pid in [10, 11, 13] {
            fs::create_dir(path(pid)).unwrap();
        }
        fs::write(path(10).join("smaps_rollup"), ROLLUP).unwrap();
        fs::write(path(11).join("smaps_rollup"), ROLLUP).unwrap();
        // A directory in place of the file refuses to be read, also for root.
        fs::create_dir(path(13).join("smaps_rollup")).unwrap();
        let members = [10, 11, 12, 13].map(|pid| Process {
            key: ProcessKey { pid, started: 1 },
            parent: 1,
            own: 0,
            waited: 0,
        });

        assert_eq!(of_members(directory.path(), &members), 2 * 3100 * 1024);
        assert_eq!(of_members(directory.path(), &members[2..]), 0);
    }

    #[test]
    fn memory_that_takes_long_to_read_is_read_less_often() {
        for (milliseconds, samples) in [(0, 1), (100, 1), (101, 2), (600, 6), (5000, 6)] {
            assert_eq!(
                samples_between_readings(Duration::from_millis(milliseconds)),
                samples,
                "{milliseconds} ms"
            );
        }
    }
}
