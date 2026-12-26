//! The CPU and memory of the machine and of each running session, read only while somebody asks
//! for them.

pub(crate) mod answer;
mod container_record;
mod control_group;
mod history;
mod identities;
mod members;
mod other;
mod processes;
mod reading;
pub(crate) mod sampler;
mod session_cpu;
mod session_memory;
mod sessions;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;

/// How the board reads the CPU and memory of the machine and of its sessions.
#[derive(Clone)]
pub struct MachineSettings {
    /// The time from one sample to the next (default 5 s); not zero.
    pub sample_interval: Duration,
    /// How long after the last request sampling goes on (default 30 s).
    pub asked_for: Duration,
    /// The file that counts the time of the CPUs, `/proc/stat`.
    pub stat_file: PathBuf,
    /// The file that tells of the memory, `/proc/meminfo`.
    pub meminfo_file: PathBuf,
    /// The directory of the processes, `/proc`.
    pub proc_directory: PathBuf,
    /// The root of the control groups, `/sys/fs/cgroup`.
    pub control_groups: PathBuf,
    /// The user's runtime directory, in which a cage leaves the record of its container. `None`,
    /// the default, leaves every session in a cage without figures.
    pub runtime_directory: Option<PathBuf>,
    /// The number of the user that must own a container's record and control group; the server's
    /// own by default.
    pub user: u32,
    /// Tells the time of a sample.
    pub clock: Arc<dyn Fn() -> Timestamp + Send + Sync>,
}

impl Default for MachineSettings {
    fn default() -> Self {
        Self {
            sample_interval: Duration::from_secs(5),
            asked_for: Duration::from_secs(30),
            stat_file: "/proc/stat".into(),
            meminfo_file: "/proc/meminfo".into(),
            proc_directory: "/proc".into(),
            control_groups: "/sys/fs/cgroup".into(),
            runtime_directory: None,
            user: rustix::process::geteuid().as_raw(),
            clock: Arc::new(Timestamp::now),
        }
    }
}
