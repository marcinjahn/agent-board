//! Reads the usage at start and once per interval, and keeps the last reading in memory.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::activity::{self, Activities};
use super::reading::Reading;
use super::run::{self, Outcome, RunFailure, UsageRunSettings};
use crate::state::AppState;

/// The longest time between two runs after failures, unless the setting itself is longer.
const LONGEST_BACK_OFF: Duration = Duration::from_hours(1);

/// What is known of the usage at one moment. The times are of the wall clock, as the monotonic one
/// stands still while the computer sleeps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageSnapshot {
    /// When this server began to read the usage; `None` if it does not.
    pub started_at: Option<Timestamp>,
    /// The last reading and when it was taken.
    pub last: Option<(Reading, Timestamp)>,
    /// Why the last run that failed since that reading did.
    pub failure: Option<RunFailure>,
    /// Whether a run is alive: one this server waits for, or the one for whose sake its last start
    /// was refused.
    pub run_under_way: bool,
    /// What the readings so far tell of the use of the accounts in the last one.
    pub activities: Activities,
}

type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// What the server knows of the usage. It is in memory only.
#[derive(Default)]
pub(crate) struct KeptUsage {
    snapshot: Mutex<UsageSnapshot>,
    /// The clock the readings are timed by, once the server began to read.
    clock: OnceLock<Clock>,
}

impl KeptUsage {
    pub(crate) fn snapshot(&self) -> UsageSnapshot {
        self.lock().clone()
    }

    /// The time by the clock of the readings, so that their ages are told by one clock.
    pub(crate) fn now(&self) -> Timestamp {
        self.clock
            .get()
            .map_or_else(Timestamp::now, |clock| clock())
    }

    fn begin(&self, now: Timestamp) {
        self.lock().started_at = Some(now);
    }

    fn begin_run(&self) {
        self.lock().run_under_way = true;
    }

    /// Keeps what came of a run that ended `now`, and logs when failures start, change or end.
    /// `setting` is the set time from one reading to the next.
    fn note(&self, outcome: Outcome, now: Timestamp, setting: Duration) {
        let mut kept = self.lock();
        kept.run_under_way = matches!(outcome, Outcome::UnderWay);
        match outcome {
            Outcome::Read(reading) => {
                kept.activities
                    .update(&reading, now, activity::span(setting));
                kept.last = Some((reading, now));
                if kept.failure.take().is_some() {
                    tracing::info!("the usage of the Claude subscriptions can be read again");
                }
            }
            Outcome::UnderWay => {}
            Outcome::Failed(failure) => {
                if kept.failure.replace(failure) != Some(failure) {
                    tracing::warn!("cannot read the usage of the Claude subscriptions: {failure}");
                }
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, UsageSnapshot> {
        // No update can panic halfway, so what a panicked holder left is whole.
        self.snapshot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads the usage until `shutdown`. A run that is under way then is left to its end.
pub(crate) async fn run(
    app: Arc<AppState>,
    settings: UsageRunSettings,
    shutdown: CancellationToken,
) {
    let usage = &app.config.usage;
    app.usage.clock.get_or_init(|| Arc::clone(&settings.clock));
    let collecting = collect(&app.usage, &*settings.clock, usage.refresh, || {
        run::run(&settings, &usage.command, app.config.search_path.as_deref())
    });
    tokio::select! {
        biased;
        () = shutdown.cancelled() => {}
        () = collecting => {}
    }
}

async fn collect<R: Future<Output = Outcome>>(
    kept: &KeptUsage,
    clock: &(dyn Fn() -> Timestamp + Send + Sync),
    setting: Duration,
    mut start_run: impl FnMut() -> R,
) {
    let mut interval = setting;
    kept.begin(clock());
    loop {
        let started = Instant::now();
        kept.begin_run();
        let outcome = start_run().await;
        interval = interval_after(&outcome, interval, setting);
        kept.note(outcome, clock(), setting);
        tokio::time::sleep_until(next_tick(started, interval, Instant::now())).await;
    }
}

fn interval_after(outcome: &Outcome, interval: Duration, setting: Duration) -> Duration {
    match outcome {
        Outcome::Read(_) => setting,
        Outcome::UnderWay => interval,
        Outcome::Failed(_) => interval
            .saturating_mul(2)
            .min(LONGEST_BACK_OFF.max(setting)),
    }
}

/// The first multiple of `interval` after `started` that is still to come. Those that passed while
/// the run was alive are not made up for.
fn next_tick(started: Instant, interval: Duration, now: Instant) -> Instant {
    let mut tick = started + interval;
    while tick <= now {
        tick += interval;
    }
    tick
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use serde_json::{Value, json};

    use super::super::reading::{self, ReadingFailure};
    use super::*;

    const MINUTE: Duration = Duration::from_mins(1);
    const FIVE_MINUTES: Duration = Duration::from_mins(5);
    const MISSING: Outcome = Outcome::Failed(RunFailure::ToolNotFound);

    fn reading_of(rows: &Value) -> Reading {
        let answer = json!({"schemaVersion": 1, "accounts": rows});
        reading::read(answer.to_string().as_bytes()).unwrap()
    }

    fn reading_with(accounts: usize) -> Reading {
        let rows: Vec<_> = (1..=accounts)
            .map(|number| json!({"number": number}))
            .collect();
        reading_of(&json!(rows))
    }

    /// A healthy row whose figure was taken at the time of the reading.
    fn used(number: u64, percent: f64) -> Value {
        json!({
            "number": number,
            "usageStatus": "ok",
            "usage": {"fiveHour": {"pct": percent}},
            "usageAgeSeconds": 0,
        })
    }

    fn note_rows(kept: &KeptUsage, minute: i64, rows: &Value) {
        let outcome = Outcome::Read(reading_of(rows));
        kept.note(outcome, at(minute * 60), FIVE_MINUTES);
    }

    fn is_active(kept: &KeptUsage, slot: u64, minute: i64) -> Option<bool> {
        let activities = kept.snapshot().activities;
        let span = activity::span(FIVE_MINUTES);
        activities.of(slot)?.is_active(at(minute * 60), span)
    }

    fn read() -> Outcome {
        Outcome::Read(reading_with(1))
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    /// The minutes after the start at which runs began, each run taking the given time and having
    /// the given outcome. The last one of them is a run that never ends.
    async fn starts(setting: Duration, runs: Vec<(Duration, Outcome)>) -> Vec<u64> {
        let begun = Instant::now();
        let count = runs.len();
        let runs = RefCell::new(VecDeque::from(runs));
        let starts = RefCell::new(Vec::new());
        let kept = KeptUsage::default();
        let collecting = collect(&kept, &|| at(0), setting, || {
            starts.borrow_mut().push(begun.elapsed().as_secs() / 60);
            let run = runs.borrow_mut().pop_front();
            async move {
                match run {
                    Some((duration, outcome)) => {
                        tokio::time::sleep(duration).await;
                        outcome
                    }
                    None => std::future::pending().await,
                }
            }
        });
        let _ = tokio::time::timeout(Duration::from_hours(1000), collecting).await;
        let starts = starts.into_inner();
        assert_eq!(starts.len(), count + 1);
        starts
    }

    fn at_once(outcomes: impl IntoIterator<Item = Outcome>) -> Vec<(Duration, Outcome)> {
        outcomes
            .into_iter()
            .map(|outcome| (Duration::ZERO, outcome))
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn runs_begin_at_start_and_once_per_interval_from_start_to_start() {
        let runs = vec![(MINUTE, read()), (2 * MINUTE, read()), (MINUTE, read())];
        assert_eq!(starts(FIVE_MINUTES, runs).await, [0, 5, 10, 15]);
    }

    #[tokio::test(start_paused = true)]
    async fn ticks_during_a_run_are_skipped_and_not_made_up_for() {
        let runs = vec![(12 * MINUTE, read()), (5 * MINUTE, read())];
        assert_eq!(starts(FIVE_MINUTES, runs).await, [0, 15, 25]);
    }

    #[tokio::test(start_paused = true)]
    async fn each_failure_doubles_the_interval_up_to_an_hour_and_a_success_restores_it() {
        let runs = at_once([MISSING, MISSING, MISSING, MISSING, MISSING, read(), MISSING]);
        assert_eq!(
            starts(FIVE_MINUTES, runs).await,
            [0, 10, 30, 70, 130, 190, 195, 205]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_setting_over_an_hour_is_its_own_ceiling() {
        let runs = at_once([MISSING, MISSING, read()]);
        assert_eq!(starts(90 * MINUTE, runs).await, [0, 90, 180, 270]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_start_leaves_the_interval_as_it_is() {
        let runs = at_once([Outcome::UnderWay, MISSING, Outcome::UnderWay, read()]);
        assert_eq!(starts(FIVE_MINUTES, runs).await, [0, 5, 15, 25, 30]);
    }

    #[test]
    fn a_reading_outlives_failures_and_refusals_until_the_next_one() {
        let kept = KeptUsage::default();
        assert_eq!(kept.snapshot(), UsageSnapshot::default());

        kept.begin(at(1));
        kept.note(MISSING, at(2), FIVE_MINUTES);
        let snapshot = kept.snapshot();
        assert_eq!(snapshot.started_at, Some(at(1)));
        assert_eq!(snapshot.last, None);
        assert_eq!(snapshot.failure, Some(RunFailure::ToolNotFound));

        kept.note(Outcome::Read(reading_with(1)), at(3), FIVE_MINUTES);
        assert_eq!(kept.snapshot().failure, None);

        let no_answer = RunFailure::Reading(ReadingFailure::NoAnswer);
        kept.note(Outcome::Failed(no_answer), at(4), FIVE_MINUTES);
        kept.note(Outcome::UnderWay, at(5), FIVE_MINUTES);
        let snapshot = kept.snapshot();
        assert_eq!(snapshot.last, Some((reading_with(1), at(3))));
        assert_eq!(snapshot.failure, Some(no_answer));

        kept.note(Outcome::Read(reading_with(2)), at(6), FIVE_MINUTES);
        assert_eq!(
            kept.snapshot(),
            UsageSnapshot {
                started_at: Some(at(1)),
                last: Some((reading_with(2), at(6))),
                failure: None,
                run_under_way: false,
                activities: Activities::default(),
            }
        );
    }

    #[test]
    fn accounts_are_told_apart_by_their_slots_and_several_can_be_active() {
        let kept = KeptUsage::default();
        note_rows(
            &kept,
            0,
            &json!([used(1, 10.0), used(2, 50.0), used(3, 30.0)]),
        );
        for slot in 1..=3 {
            assert_eq!(is_active(&kept, slot, 0), None, "{slot}");
        }

        note_rows(
            &kept,
            5,
            &json!([used(3, 31.0), used(2, 50.0), used(1, 11.0)]),
        );

        assert_eq!(is_active(&kept, 1, 5), Some(true));
        assert_eq!(is_active(&kept, 2, 5), Some(false));
        assert_eq!(is_active(&kept, 3, 5), Some(true));
    }

    #[test]
    fn accounts_that_share_a_slot_are_not_observed() {
        let kept = KeptUsage::default();
        note_rows(&kept, 0, &json!([used(1, 10.0)]));

        note_rows(&kept, 5, &json!([used(1, 11.0), used(1, 50.0)]));
        assert_eq!(is_active(&kept, 1, 5), None);

        note_rows(&kept, 10, &json!([used(1, 12.0)]));
        assert_eq!(is_active(&kept, 1, 10), None);
        note_rows(&kept, 15, &json!([used(1, 13.0)]));
        assert_eq!(is_active(&kept, 1, 15), Some(true));
    }

    #[test]
    fn an_account_that_cannot_be_used_or_is_gone_starts_anew() {
        for rows in [
            json!([{"number": 1, "usageStatus": "relogin_required"}]),
            json!([{"number": 1, "usageStatus": "no_credentials"}]),
            json!([{"number": 1, "usageStatus": "api_key"}]),
            json!([used(2, 10.0)]),
            json!([]),
        ] {
            let kept = KeptUsage::default();
            note_rows(&kept, 0, &json!([used(1, 10.0)]));
            note_rows(&kept, 5, &json!([used(1, 11.0)]));
            assert_eq!(is_active(&kept, 1, 5), Some(true));

            note_rows(&kept, 10, &rows);
            assert_eq!(is_active(&kept, 1, 10), None, "{rows}");
            note_rows(&kept, 15, &json!([used(1, 12.0)]));
            assert_eq!(is_active(&kept, 1, 15), None, "{rows}");
            note_rows(&kept, 20, &json!([used(1, 12.0)]));
            assert_eq!(is_active(&kept, 1, 20), Some(false), "{rows}");
        }
    }

    #[test]
    fn an_account_without_current_usage_keeps_its_observation() {
        for row in [
            json!({
                "number": 1,
                "usageStatus": "unavailable",
                "lastGoodUsage": {"fiveHour": {"pct": 90.0}},
                "lastGoodAgeSeconds": 0,
            }),
            json!({"number": 1, "usageStatus": "unavailable"}),
            json!({"number": 1, "usageStatus": "something_new"}),
        ] {
            let kept = KeptUsage::default();
            note_rows(&kept, 0, &json!([used(1, 10.0)]));
            let before = kept.snapshot().activities;

            note_rows(&kept, 5, &json!([row]));
            assert_eq!(kept.snapshot().activities, before, "{row}");

            note_rows(&kept, 10, &json!([used(1, 11.0)]));
            assert_eq!(is_active(&kept, 1, 10), Some(true), "{row}");
        }
    }

    #[test]
    fn a_run_without_a_reading_changes_no_activity() {
        let kept = KeptUsage::default();
        note_rows(&kept, 0, &json!([used(1, 10.0)]));
        note_rows(&kept, 5, &json!([used(1, 11.0)]));
        let before = kept.snapshot().activities;

        kept.begin_run();
        assert_eq!(kept.snapshot().activities, before);
        for outcome in [MISSING, Outcome::UnderWay] {
            kept.note(outcome, at(600), FIVE_MINUTES);
            assert_eq!(kept.snapshot().activities, before);
        }
    }

    #[test]
    fn an_account_starts_anew_when_the_clock_was_set_back() {
        let kept = KeptUsage::default();
        note_rows(&kept, 60, &json!([used(1, 10.0)]));
        note_rows(&kept, 65, &json!([used(1, 11.0)]));

        note_rows(&kept, 30, &json!([used(1, 12.0)]));
        assert_eq!(is_active(&kept, 1, 30), None);

        note_rows(&kept, 35, &json!([used(1, 13.0)]));
        assert_eq!(is_active(&kept, 1, 35), Some(true));
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_is_under_way_while_it_is_awaited_and_after_a_refused_start() {
        let begun = Instant::now();
        let kept = KeptUsage::default();
        let runs = RefCell::new(VecDeque::from([read(), MISSING, Outcome::UnderWay, read()]));
        let collecting = collect(&kept, &|| at(0), FIVE_MINUTES, || {
            let outcome = runs.borrow_mut().pop_front();
            async move {
                tokio::time::sleep(MINUTE).await;
                match outcome {
                    Some(outcome) => outcome,
                    None => std::future::pending().await,
                }
            }
        });
        // Each run takes a minute; they start at the minutes 0, 5, 15 and 25.
        let watching = async {
            for (second, under_way, what) in [
                (30, true, "the first run is awaited"),
                (120, false, "it gave a reading"),
                (330, true, "the second run is awaited"),
                (420, false, "it failed"),
                (930, true, "the third run is awaited"),
                (1020, true, "it was refused"),
                (1530, true, "the fourth run is awaited"),
                (1620, false, "it gave a reading"),
            ] {
                tokio::time::sleep_until(begun + Duration::from_secs(second)).await;
                assert_eq!(kept.snapshot().run_under_way, under_way, "{what}");
            }
        };
        tokio::select! {
            () = collecting => {}
            () = watching => {}
        }
    }
}
