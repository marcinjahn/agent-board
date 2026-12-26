//! The CPU and memory of the machine, read only while somebody asks for them.

pub(crate) mod answer;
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

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;

/// How the board reads the CPU and memory of the machine.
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
            clock: Arc::new(Timestamp::now),
        }
    }
}
