//! What the two files of the system say of the CPU and the memory.

use std::fmt::Display;
use std::fs;
use std::io;
use std::path::Path;

/// What the CPUs have spent their time on since the machine started, all cores together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CpuCounters {
    total: u64,
    not_busy: u64,
}

impl CpuCounters {
    /// The busy share of the time since `earlier`, as a percentage with one decimal. `None` if no
    /// time passed or a sum went backwards, which the kernel's counters can do.
    pub fn busy_percent_since(self, earlier: Self) -> Option<f64> {
        let (busy, total) = self.growth_since(earlier)?;
        let tenths = (u128::from(busy) * 1000 + u128::from(total) / 2) / u128::from(total);
        Some(f64::from(u32::try_from(tenths).ok()?) / 10.0)
    }

    /// The ticks that all cores together had since `earlier`, busy or not. `None` where
    /// [`Self::busy_percent_since`] has no value.
    pub fn capacity_since(self, earlier: Self) -> Option<u64> {
        self.growth_since(earlier).map(|(_, total)| total)
    }

    /// The busy ticks and all ticks since `earlier`, the latter not zero.
    fn growth_since(self, earlier: Self) -> Option<(u64, u64)> {
        let total = self.total.checked_sub(earlier.total)?;
        let not_busy = self.not_busy.checked_sub(earlier.not_busy)?;
        let busy = total.checked_sub(not_busy)?;
        (total > 0).then_some((busy, total))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct MemoryUse {
    pub used_bytes: u64,
    pub total_bytes: u64,
}

/// Why a file gave no figures. It holds nothing that the file said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(super) enum ReadFailure {
    #[error("the file cannot be read: {0}")]
    Unreadable(io::ErrorKind),
    #[error("the file does not hold the figures")]
    NotUnderstood,
}

/// What one look at both files gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Readings {
    pub cpu: Result<CpuCounters, ReadFailure>,
    pub memory: Result<MemoryUse, ReadFailure>,
}

/// Reads both files. It blocks.
pub(super) fn read(stat_file: &Path, meminfo_file: &Path) -> Readings {
    Readings {
        cpu: read_file(stat_file, cpu_counters),
        memory: read_file(meminfo_file, memory_use),
    }
}

/// What `parse` finds in the text of `file`. It blocks.
pub(super) fn read_file<T>(
    file: &Path,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<T, ReadFailure> {
    let text = fs::read_to_string(file).map_err(|error| ReadFailure::Unreadable(error.kind()))?;
    parse(&text).ok_or(ReadFailure::NotUnderstood)
}

/// Logs that reading `what` began to fail, fails for another reason or works again, and keeps the
/// failure in `logged`, so that each is logged once.
pub(super) fn log_change<F: Copy + PartialEq + Display>(
    logged: &mut Option<F>,
    failure: Option<F>,
    what: &dyn Display,
) {
    if *logged == failure {
        return;
    }
    if let Some(failure) = failure {
        tracing::warn!("cannot read {what}: {failure}");
    } else {
        tracing::info!("{what} can be read again");
    }
    *logged = failure;
}

/// The counters of the line `cpu` of `/proc/stat`.
pub(super) fn cpu_counters(stat: &str) -> Option<CpuCounters> {
    let mut fields = stat.lines().find_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        (fields.next() == Some("cpu")).then_some(fields)
    })?;
    // user, nice, system, idle, iowait, irq, softirq, steal. The guest times that follow are left
    // out, as the kernel already counts them in user and nice.
    let mut counters = [0_u64; 8];
    for (index, counter) in counters.iter_mut().enumerate() {
        match fields.next() {
            Some(field) => *counter = field.parse().ok()?,
            // Older kernels give the first five alone.
            None if index >= 5 => break,
            None => return None,
        }
    }
    let [_, _, _, idle, iowait, ..] = counters;
    Some(CpuCounters {
        total: counters.into_iter().try_fold(0, u64::checked_add)?,
        not_busy: idle.checked_add(iowait)?,
    })
}

/// The memory in use as `/proc/meminfo` tells it.
fn memory_use(meminfo: &str) -> Option<MemoryUse> {
    let bytes = |name: &str| {
        let value = meminfo.lines().find_map(|line| line.strip_prefix(name))?;
        let kibibytes: u64 = value.split_ascii_whitespace().next()?.parse().ok()?;
        kibibytes.checked_mul(1024)
    };
    let total_bytes = bytes("MemTotal:").filter(|total| *total > 0)?;
    // What is free alone leaves out what the kernel can reclaim, so it would not do instead.
    let used_bytes = total_bytes.checked_sub(bytes("MemAvailable:")?)?;
    Some(MemoryUse {
        used_bytes,
        total_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn percent(earlier: &str, later: &str) -> Option<f64> {
        let earlier = cpu_counters(earlier).unwrap();
        cpu_counters(later).unwrap().busy_percent_since(earlier)
    }

    fn line(counters: [u64; 8]) -> String {
        let fields = counters.map(|counter| counter.to_string()).join(" ");
        format!("cpu  {fields} 0 0\n")
    }

    #[test]
    fn the_cpu_value_is_the_busy_share_of_the_time_between_two_samples() {
        // 850 more in all, of which 650 are idle or waiting for input and output.
        let earlier = "cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 1 2 3 4 5\n";
        let later = "cpu  200 0 150 1300 150 10 20 20 0 0\ncpu0 1 2 3 4 5\n";
        assert_eq!(percent(earlier, later), Some(23.5));
    }

    #[test]
    fn waiting_for_input_and_output_is_not_busy() {
        assert_eq!(percent("cpu 0 0 0 0 0", "cpu 100 0 0 100 200"), Some(25.0));
    }

    #[test]
    fn the_time_of_guests_is_not_counted_twice() {
        assert_eq!(
            percent("cpu 0 0 0 0 0 0 0 0 0 0", "cpu 100 50 0 850 0 0 0 0 100 50"),
            Some(15.0)
        );
    }

    #[test]
    fn a_busy_sum_that_goes_backwards_gives_no_value() {
        let earlier = [100; 8];
        for busy in [0, 1, 2, 5, 6, 7] {
            let mut later = earlier;
            later[busy] = 90;
            later[3] = 200;
            assert_eq!(percent(&line(earlier), &line(later)), None, "field {busy}");
        }
    }

    #[test]
    fn a_not_busy_sum_that_goes_backwards_gives_no_value() {
        let earlier = [100; 8];
        for not_busy in [3, 4] {
            let mut later = earlier;
            later[not_busy] = 90;
            later[0] = 200;
            assert_eq!(
                percent(&line(earlier), &line(later)),
                None,
                "field {not_busy}"
            );
        }
    }

    #[test]
    fn a_total_that_goes_backwards_gives_no_value() {
        assert_eq!(percent(&line([100; 8]), &line([50; 8])), None);
    }

    #[test]
    fn no_time_passed_gives_no_value() {
        assert_eq!(percent(&line([100; 8]), &line([100; 8])), None);
    }

    #[test]
    fn the_capacity_is_the_time_of_all_cores_between_two_samples() {
        let earlier = cpu_counters("cpu 100 0 0 300 0").unwrap();
        let later = cpu_counters("cpu 200 0 0 1000 0").unwrap();
        assert_eq!(later.capacity_since(earlier), Some(800));
        assert_eq!(later.capacity_since(later), None);
        assert_eq!(earlier.capacity_since(later), None);
    }

    #[test]
    fn a_missing_line_or_field_gives_no_counters() {
        for stat in [
            "",
            "cpu0 1 2 3 4 5\nintr 5\n",
            "cpu 1 2 3 4\n",
            "cpu 1 2 three 4 5\n",
            "cpu 1 2 3 4 5 six\n",
        ] {
            assert_eq!(cpu_counters(stat), None, "{stat:?}");
        }
    }

    #[test]
    fn the_first_five_fields_are_enough() {
        assert_eq!(
            percent("cpu 10 0 10 70 10", "cpu 20 0 20 140 20"),
            Some(20.0)
        );
    }

    #[test]
    fn one_core_and_many_give_the_same_share() {
        let start = "cpu 0 0 0 0 0";
        let one = "cpu 100 0 0 300 0\ncpu0 100 0 0 300 0\n";
        let many = "cpu 400 0 0 1200 0\ncpu0 100 0 0 300 0\ncpu1 100 0 0 300 0\n\
                    cpu2 100 0 0 300 0\ncpu3 100 0 0 300 0\n";
        assert_eq!(percent(start, one), Some(25.0));
        assert_eq!(percent(start, many), Some(25.0));
    }

    #[test]
    fn the_memory_in_use_is_the_total_without_what_is_available() {
        let meminfo = "MemTotal:       16000 kB\nMemFree:         1000 kB\n\
                       MemAvailable:    6000 kB\n";
        assert_eq!(
            memory_use(meminfo),
            Some(MemoryUse {
                used_bytes: 10_240_000,
                total_bytes: 16_384_000,
            })
        );
    }

    #[test]
    fn memory_figures_that_are_missing_or_make_no_sense_give_nothing() {
        for meminfo in [
            "MemTotal: 16000 kB\nMemFree: 1000 kB\n",
            "MemAvailable: 6000 kB\n",
            "MemTotal: many kB\nMemAvailable: 6000 kB\n",
            "MemTotal: 0 kB\nMemAvailable: 0 kB\n",
            "MemTotal: 16000 kB\nMemAvailable: 16001 kB\n",
            "MemTotal: 18446744073709551615 kB\nMemAvailable: 6000 kB\n",
        ] {
            assert_eq!(memory_use(meminfo), None, "{meminfo:?}");
        }
    }
}
