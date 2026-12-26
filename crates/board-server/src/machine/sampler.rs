//! What the server knows of the CPU and memory, and the loop that samples them while asked.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use board_session_host::socket_dir::SocketDirectory;
use jiff::Timestamp;
use tokio::sync::Notify;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use super::MachineSettings;
use super::history::History;
use super::other::{OtherUse, other};
use super::reading::{self, CpuCounters, MemoryUse, ReadFailure, Readings, log_change};
use super::sessions::{SessionFigures, SessionLine, Sessions};
use crate::state::AppState;

/// The value of a meter as of the last sample.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) enum Current<V> {
    /// There is no sample to tell it from yet.
    #[default]
    Measuring,
    NotAvailable,
    Ok(V),
}

/// One meter: its current value, and the points of its past ones.
#[derive(Debug, Clone, Default)]
pub(super) struct Meter<V, P> {
    pub current: Current<V>,
    pub history: History<P>,
}

impl<V> Current<V> {
    fn ok(self) -> Option<V> {
        match self {
            Self::Ok(value) => Some(value),
            Self::Measuring | Self::NotAvailable => None,
        }
    }
}

impl<V: Copy, P> Meter<V, P> {
    fn set(&mut self, current: Current<V>, point: fn(V) -> P, at: Timestamp) {
        self.current = current;
        if let Current::Ok(value) = current {
            self.history.add(at, point(value));
        }
    }
}

/// The sessions as of the last sample.
#[derive(Debug, Clone, Default)]
pub(super) struct SessionsSnapshot {
    pub list: Vec<SessionLine>,
    /// What no session of the list accounts for, which is known when the list is.
    pub other: Current<OtherUse>,
}

/// What one sample gave.
#[derive(Debug)]
pub(super) struct Sample {
    pub readings: Readings,
    /// The live sessions, unless the processes could not be read.
    pub sessions: Result<Vec<SessionLine>, ReadFailure>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct MachineSnapshot {
    /// The busy share of the CPU, in percent.
    pub(super) cpu: Meter<f64, f64>,
    /// The memory in use; its history holds the used bytes.
    pub(super) memory: Meter<MemoryUse, u64>,
    pub(super) sessions: SessionsSnapshot,
}

#[derive(Default)]
struct Kept {
    snapshot: MachineSnapshot,
    last_asked: Option<Instant>,
    /// Why the last reading of each file failed, so that a failure is logged once.
    cpu_failure: Option<ReadFailure>,
    memory_failure: Option<ReadFailure>,
}

/// What the server knows of the CPU and memory. It is in memory only.
#[derive(Default)]
pub(crate) struct KeptMachine {
    kept: Mutex<Kept>,
    /// Told of each request. It keeps the news for a loop that is not waiting yet.
    asked: Notify,
}

impl KeptMachine {
    /// Notes that somebody asks, which keeps the sampling going or starts it again, and tells what
    /// is known right now.
    pub(crate) fn ask(&self) -> MachineSnapshot {
        let snapshot = {
            let mut kept = self.lock();
            kept.last_asked = Some(Instant::now());
            kept.snapshot.clone()
        };
        self.asked.notify_one();
        snapshot
    }

    /// Ends the current values if nobody has asked for longer than `asked_for`, and tells whether
    /// it did. One lock covers both, so a request comes either before and prevents it, or after
    /// and wakes the loop again.
    fn pause_unless_asked(&self, asked_for: Duration) -> bool {
        let mut kept = self.lock();
        let is_asked = kept
            .last_asked
            .is_some_and(|asked| asked.elapsed() <= asked_for);
        if !is_asked {
            kept.snapshot.cpu.current = Current::Measuring;
            kept.snapshot.memory.current = Current::Measuring;
            kept.snapshot.sessions = SessionsSnapshot::default();
        }
        !is_asked
    }

    /// Keeps what a sample taken `now` gave, telling the CPU use from the `earlier` counters, and
    /// returns the counters to compare the next sample with.
    pub(super) fn note(
        &self,
        sample: Sample,
        earlier: Option<CpuCounters>,
        now: Timestamp,
    ) -> Option<CpuCounters> {
        let Sample { readings, sessions } = sample;
        let mut kept = self.lock();
        log_change(
            &mut kept.cpu_failure,
            readings.cpu.err(),
            &"the CPU use of the machine",
        );
        log_change(
            &mut kept.memory_failure,
            readings.memory.err(),
            &"the memory use of the machine",
        );

        let cpu = match readings.cpu {
            Ok(counters) => earlier
                .and_then(|earlier| counters.busy_percent_since(earlier))
                .map_or(Current::Measuring, Current::Ok),
            Err(_) => Current::NotAvailable,
        };
        let memory = readings.memory.map_or(Current::NotAvailable, Current::Ok);
        kept.snapshot.cpu.set(cpu, |percent| percent, now);
        kept.snapshot
            .memory
            .set(memory, |memory| memory.used_bytes, now);
        kept.snapshot.sessions = sessions_beside(cpu, memory, sessions);
        readings.cpu.ok()
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        // No update can panic halfway, so what a panicked holder left is whole.
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The sessions of a sample, with what they leave of the machine's figures of the same sample.
fn sessions_beside(
    cpu: Current<f64>,
    memory: Current<MemoryUse>,
    sessions: Result<Vec<SessionLine>, ReadFailure>,
) -> SessionsSnapshot {
    let Ok(list) = sessions else {
        return SessionsSnapshot {
            list: Vec::new(),
            other: Current::NotAvailable,
        };
    };
    let uses: Vec<_> = list
        .iter()
        .filter_map(|line| match line.figures {
            SessionFigures::Ok(used) => Some(used),
            SessionFigures::Measuring | SessionFigures::CannotBeRead => None,
        })
        .collect();
    let used_bytes = memory.ok().map(|memory| memory.used_bytes);
    let other = cpu.ok().map_or(Current::Measuring, |percent| {
        Current::Ok(other(Some(percent), used_bytes, &uses))
    });
    SessionsSnapshot { list, other }
}

/// Samples the machine and its sessions while they are asked for, until `shutdown`.
pub(crate) async fn run(
    app: Arc<AppState>,
    settings: MachineSettings,
    shutdown: CancellationToken,
) {
    run_with(app, Arc::default(), settings, shutdown).await;
}

/// Runs as [`run`] does, with what is known of the `sessions` already.
pub(super) async fn run_with(
    app: Arc<AppState>,
    sessions: Arc<Sessions>,
    settings: MachineSettings,
    shutdown: CancellationToken,
) {
    let sockets = app.config.control_sockets.clone().map(SocketDirectory::new);
    let shared = Arc::new(settings.clone());
    let read = |earlier| {
        take_sample(
            Arc::clone(&app),
            Arc::clone(&sessions),
            Arc::clone(&shared),
            earlier,
        )
    };
    // Beside the sampling, as a session host can take its time to answer.
    tokio::select! {
        () = sample_while_asked(&app.machine, &settings, read, &shutdown) => {}
        () = sessions.confirm_listed(sockets.as_ref(), &settings.proc_directory) => {}
    }
}

/// Takes one sample. The CPU use of the sessions is told from the sample that gave the `earlier`
/// counters.
pub(super) async fn take_sample(
    app: Arc<AppState>,
    sessions: Arc<Sessions>,
    settings: Arc<MachineSettings>,
    earlier: Option<CpuCounters>,
) -> Sample {
    sessions.list(&app).await;
    let sampling = tokio::task::spawn_blocking(move || {
        let readings = reading::read(&settings.stat_file, &settings.meminfo_file);
        Sample {
            readings,
            sessions: sessions.sample(&settings, earlier, readings.cpu.ok()),
        }
    });
    match sampling.await {
        Ok(sample) => sample,
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        // The runtime is shutting down.
        Err(_) => std::future::pending().await,
    }
}

/// Takes a sample with `read` every interval while somebody asks. It is given the CPU counters of
/// the sample before, or `None` when no value may be told from that one.
async fn sample_while_asked<R: Future<Output = Sample>>(
    kept: &KeptMachine,
    settings: &MachineSettings,
    mut read: impl FnMut(Option<CpuCounters>) -> R,
    shutdown: &CancellationToken,
) {
    let sampling = async {
        loop {
            kept.asked.notified().await;
            // Dropped with each pause, so that no value is an average over one.
            let mut earlier = None;
            let mut ticks = tokio::time::interval(settings.sample_interval);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                ticks.tick().await;
                if kept.pause_unless_asked(settings.asked_for) {
                    break;
                }
                let sample = read(earlier).await;
                earlier = kept.note(sample, earlier, (settings.clock)());
            }
        }
    };
    tokio::select! {
        biased;
        () = shutdown.cancelled() => {}
        () = sampling => {}
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::io;

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);
    const UNREADABLE: ReadFailure = ReadFailure::Unreadable(io::ErrorKind::NotFound);

    fn counters(busy: u64, idle: u64) -> CpuCounters {
        reading::cpu_counters(&format!("cpu {busy} 0 0 {idle} 0")).unwrap()
    }

    fn readings(busy: u64, idle: u64) -> Readings {
        Readings {
            cpu: Ok(counters(busy, idle)),
            memory: Ok(MemoryUse {
                used_bytes: 1024,
                total_bytes: 4096,
            }),
        }
    }

    /// A sample without sessions.
    fn sample(readings: Readings) -> Sample {
        Sample {
            readings,
            sessions: Ok(Vec::new()),
        }
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    /// Settings with the real waits, and a clock that goes with tokio's.
    fn settings() -> MachineSettings {
        let begun = Instant::now();
        MachineSettings {
            clock: Arc::new(move || {
                at(1_000_000 + i64::try_from(begun.elapsed().as_secs()).unwrap())
            }),
            ..MachineSettings::default()
        }
    }

    fn cpu(kept: &KeptMachine) -> Current<f64> {
        kept.lock().snapshot.cpu.current
    }

    fn cpu_history(kept: &KeptMachine) -> Vec<f64> {
        let snapshot = kept.lock().snapshot.clone();
        snapshot
            .cpu
            .history
            .points()
            .map(|point| point.value)
            .collect()
    }

    /// Runs the sampling beside `watching`, each sample 75 idle and `busy` busy after the one
    /// before, and gives `watching` the seconds at which the files were read.
    async fn sampling(watching: impl AsyncFnOnce(&KeptMachine, &RefCell<Vec<u64>>, &Cell<u64>)) {
        let begun = Instant::now();
        let kept = KeptMachine::default();
        let settings = settings();
        let shutdown = CancellationToken::new();
        let reads = RefCell::new(Vec::new());
        let busy = Cell::new(25);
        let sums = Cell::new((0, 0));
        let read = |_| {
            reads.borrow_mut().push(begun.elapsed().as_secs());
            let (busy_sum, idle_sum) = sums.get();
            let next = (busy_sum + busy.get(), idle_sum + 75);
            sums.set(next);
            std::future::ready(sample(readings(next.0, next.1)))
        };
        tokio::select! {
            () = sample_while_asked(&kept, &settings, read, &shutdown) => {
                panic!("the sampling ended without a shutdown");
            }
            () = watching(&kept, &reads, &busy) => {}
        }
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_is_read_before_the_first_request() {
        sampling(async |_, reads, _| {
            tokio::time::sleep(Duration::from_hours(1)).await;
            assert_eq!(*reads.borrow(), Vec::<u64>::new());
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn sampling_goes_on_every_five_seconds_while_asked() {
        sampling(async |kept, reads, _| {
            for _ in 0..12 {
                kept.ask();
                tokio::time::sleep(5 * SECOND).await;
            }
            let expected: Vec<u64> = (0..12).map(|sample| sample * 5).collect();
            assert_eq!(reads.borrow()[..12], expected[..]);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn sampling_stops_thirty_seconds_after_the_last_request() {
        sampling(async |kept, reads, _| {
            kept.ask();
            tokio::time::sleep(100 * SECOND).await;
            assert_eq!(*reads.borrow(), [0, 5, 10, 15, 20, 25, 30]);
            assert_eq!(cpu(kept), Current::Measuring);
            assert_eq!(kept.lock().snapshot.memory.current, Current::Measuring);
            assert_eq!(cpu_history(kept), [25.0; 6]);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn many_requests_at_once_cause_one_sample() {
        sampling(async |kept, reads, _| {
            for _ in 0..100 {
                kept.ask();
            }
            tokio::time::sleep(SECOND).await;
            assert_eq!(*reads.borrow(), [0]);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn after_a_pause_it_measures_first_and_the_pause_is_in_no_value() {
        sampling(async |kept, reads, busy| {
            assert_eq!(kept.ask().cpu.current, Current::Measuring);
            tokio::time::sleep(6 * SECOND).await;
            assert_eq!(cpu(kept), Current::Ok(25.0));
            tokio::time::sleep(94 * SECOND).await;
            reads.borrow_mut().clear();

            busy.set(1_000_000);
            assert_eq!(kept.ask().cpu.current, Current::Measuring);
            tokio::time::sleep(SECOND).await;
            assert_eq!(*reads.borrow(), [100]);
            assert_eq!(cpu(kept), Current::Measuring);

            busy.set(75);
            tokio::time::sleep(5 * SECOND).await;
            assert_eq!(cpu(kept), Current::Ok(50.0));
            assert_eq!(cpu_history(kept).last(), Some(&50.0));
            assert!(cpu_history(kept).iter().all(|percent| *percent <= 50.0));
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn it_ends_at_shutdown() {
        let kept = KeptMachine::default();
        let shutdown = CancellationToken::new();
        kept.ask();
        let settings = settings();
        let sampling = sample_while_asked(
            &kept,
            &settings,
            |_| std::future::ready(sample(readings(1, 1))),
            &shutdown,
        );
        let stopping = async {
            tokio::time::sleep(SECOND).await;
            shutdown.cancel();
        };
        let both = async { tokio::join!(sampling, stopping) };
        assert!(tokio::time::timeout(10 * SECOND, both).await.is_ok());
    }

    #[test]
    fn each_meter_fails_on_its_own_and_adds_no_point_then() {
        let kept = KeptMachine::default();
        let first = kept.note(sample(readings(25, 75)), None, at(1));
        assert_eq!(cpu(&kept), Current::Measuring);
        assert_eq!(cpu_history(&kept), [] as [f64; 0]);

        let without_memory = Readings {
            memory: Err(UNREADABLE),
            ..readings(50, 150)
        };
        let second = kept.note(sample(without_memory), first, at(2));
        assert_eq!(cpu(&kept), Current::Ok(25.0));
        let snapshot = kept.lock().snapshot.clone();
        assert_eq!(snapshot.memory.current, Current::NotAvailable);
        assert_eq!(snapshot.memory.history.points().count(), 1);

        let without_cpu = Readings {
            cpu: Err(UNREADABLE),
            ..readings(0, 0)
        };
        let third = kept.note(sample(without_cpu), second, at(3));
        assert_eq!(cpu(&kept), Current::NotAvailable);
        assert_eq!(third, None);
        assert_eq!(cpu_history(&kept), [25.0]);
    }
}
