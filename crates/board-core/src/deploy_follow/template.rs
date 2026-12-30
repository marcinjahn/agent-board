//! What the last deployment that ended well tells of the next one: its jobs, and when it should end.

use std::cmp::Reverse;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::facts::{JobState, Repository};
use super::reading::{JobReading, RunReading};
use crate::time;

/// How long a template is kept that no deployment used.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(90 * 24);

/// The time of the last use is written at most this often, as the readings are saved when they
/// change.
const USE_NOTED_EVERY: SignedDuration = SignedDuration::from_hours(24);

/// The jobs of a workflow's last run that succeeded as part of a deployment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RunTemplate {
    pub repository: Repository,
    pub workflow: u64,
    /// In GitHub's order.
    pub jobs: Vec<TemplateJob>,
    #[serde(with = "time::millis")]
    pub used_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct TemplateJob {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<i64>,
    /// Jobs that ran beside each other have the same number, and each number began when a job of
    /// the one before it had ended.
    pub wave: usize,
    pub has_gate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
}

impl RunTemplate {
    /// `None` for a run in which no job succeeded. A job that did not run is not expected the next
    /// time.
    pub fn learned(run: &RunReading, now: Timestamp) -> Option<Self> {
        let ran: Vec<&JobReading> = run
            .jobs
            .iter()
            .filter(|job| job.state == JobState::Succeeded)
            .collect();
        let waves = waves(&ran);
        let jobs: Vec<TemplateJob> = ran
            .iter()
            .zip(waves)
            .map(|(job, wave)| TemplateJob {
                name: job.name.clone(),
                seconds: job.seconds(),
                wave,
                has_gate: job.has_waited,
                environment: job.environment.clone(),
            })
            .collect();
        (!jobs.is_empty()).then(|| Self {
            repository: run.key.repository.clone(),
            workflow: run.workflow,
            jobs,
            used_at: now,
        })
    }

    pub fn is_of(&self, run: &RunReading) -> bool {
        self.workflow == run.workflow && self.repository == run.key.repository
    }

    pub fn note_use(&mut self, now: Timestamp) {
        if now.duration_since(self.used_at) > USE_NOTED_EVERY {
            self.used_at = now;
        }
    }

    pub fn is_forgotten(&self, now: Timestamp) -> bool {
        now.duration_since(self.used_at) > KEPT_FOR
    }

    /// The jobs GitHub does not list yet. A run that ended has none: what did not come by then does
    /// not come.
    pub fn expected<'a>(&'a self, run: &'a RunReading) -> impl Iterator<Item = &'a TemplateJob> {
        self.jobs.iter().filter(|expected| {
            !run.state.has_ended() && !run.jobs.iter().any(|job| job.name == expected.name)
        })
    }

    fn job(&self, name: &str) -> Option<&TemplateJob> {
        self.jobs.iter().find(|job| job.name == name)
    }

    /// How long the run still takes after `at`: the longest job of each wave, one wave after the
    /// other. `None` when a gate waits or is still to come, as nobody knows when it opens, or when
    /// a job has no time to go by.
    pub fn seconds_left(&self, run: &RunReading, at: Timestamp) -> Option<i64> {
        if run.waits() {
            return None;
        }
        let listed = run
            .jobs
            .iter()
            .filter(|job| !job.state.has_ended())
            .map(|job| Some((self.job(&job.name)?, job.started_at)));
        let expected = self.expected(run).map(|job| Some((job, None)));
        let mut longest = vec![0; self.jobs.len()];
        for job in listed.chain(expected) {
            let (job, started_at) = job?;
            if job.has_gate && started_at.is_none() {
                return None;
            }
            let ran = started_at.map_or(0, |start| at.duration_since(start).as_secs());
            let left = job.seconds?.saturating_sub(ran.max(0)).max(0);
            let wave = longest.get_mut(job.wave)?;
            *wave = left.max(*wave);
        }
        longest.into_iter().reduce(i64::saturating_add)
    }
}

/// The wave of each job, in the order of `jobs`. A job begins a new one when a job of the one
/// before had ended by its start. Jobs without times are in the first.
fn waves(jobs: &[&JobReading]) -> Vec<usize> {
    let mut by_start: Vec<usize> = (0..jobs.len()).collect();
    by_start.sort_by_key(|&index| (jobs[index].started_at, Reverse(jobs[index].finished_at)));
    let mut waves = vec![0; jobs.len()];
    let mut wave = 0;
    let mut first_end: Option<Timestamp> = None;
    for index in by_start {
        let Some((start, end)) = jobs[index].started_at.zip(jobs[index].finished_at) else {
            continue;
        };
        if first_end.is_some_and(|first_end| first_end <= start) {
            wave += 1;
            first_end = None;
        }
        first_end = Some(first_end.map_or(end, |first_end| first_end.min(end)));
        waves[index] = wave;
    }
    waves
}

/// When the runs that did not end should have ended, from what was known at `read_at`. `None` when
/// that cannot be said of one of them, when nothing runs and when the time has passed.
pub(super) fn estimated_end<'a>(
    runs: impl Iterator<Item = &'a RunReading>,
    templates: &[RunTemplate],
    read_at: Timestamp,
    now: Timestamp,
) -> Option<Timestamp> {
    let mut longest = None;
    for run in runs.filter(|run| !run.state.has_ended()) {
        let template = templates.iter().find(|template| template.is_of(run))?;
        longest = longest.max(Some(template.seconds_left(run, read_at)?));
    }
    read_at
        .checked_add(SignedDuration::from_secs(longest?))
        .ok()
        .filter(|end| *end > now)
}

#[cfg(test)]
mod tests {
    use super::super::facts::JobFacts;
    use super::super::test_support::{MERGE, at, job, repository, run};
    use super::*;

    fn reading(jobs: Vec<JobFacts>, is_over: bool) -> RunReading {
        let conclusion = is_over.then_some("success");
        let status = if is_over { "completed" } else { "in_progress" };
        let mut reading =
            RunReading::new(&repository(), run(1, 10, "push", MERGE, status, conclusion));
        reading.set_jobs(jobs);
        reading
    }

    fn done(id: u64, name: &str, from: i64, to: i64) -> JobFacts {
        job(id, name, "completed", Some("success"), Some(from), Some(to))
    }

    fn running(id: u64, name: &str, from: i64) -> JobFacts {
        job(id, name, "in_progress", None, Some(from), None)
    }

    /// Build 0 to 60, then two tests beside each other, then Production.
    fn template() -> RunTemplate {
        let run = reading(
            vec![
                done(1, "Build", 0, 60),
                done(2, "Unit", 62, 162),
                done(3, "Browser", 63, 263),
                done(4, "Production", 265, 295),
                job(
                    5,
                    "Notify",
                    "completed",
                    Some("skipped"),
                    Some(295),
                    Some(295),
                ),
            ],
            true,
        );
        RunTemplate::learned(&run, at(300)).unwrap()
    }

    #[test]
    fn a_template_has_the_jobs_that_ran_in_order_with_their_times() {
        let jobs: Vec<_> = template()
            .jobs
            .into_iter()
            .map(|job| (job.name, job.seconds, job.wave))
            .collect();
        assert_eq!(
            jobs,
            [
                ("Build".to_owned(), Some(60), 0),
                ("Unit".to_owned(), Some(100), 1),
                ("Browser".to_owned(), Some(200), 1),
                ("Production".to_owned(), Some(30), 2),
            ]
        );
    }

    #[test]
    fn nothing_is_learned_from_a_run_in_which_nothing_ran() {
        let skipped = job(1, "Build", "completed", Some("skipped"), None, None);
        for jobs in [vec![], vec![skipped]] {
            assert_eq!(RunTemplate::learned(&reading(jobs, true), at(1)), None);
        }
    }

    #[test]
    fn a_gate_is_learned_with_its_environment() {
        let mut run = reading(vec![job(1, "Ship", "waiting", None, Some(0), None)], false);
        run.set_gates(vec!["production".to_owned()]);
        run.set_jobs(vec![done(1, "Ship", 100, 130)]);
        let job = RunTemplate::learned(&run, at(130)).unwrap().jobs.remove(0);
        assert!(job.has_gate);
        assert_eq!(job.environment.as_deref(), Some("production"));
        assert_eq!(job.seconds, Some(30), "the wait is not counted");
    }

    #[test]
    fn a_job_that_is_not_listed_is_expected_until_the_run_ends() {
        let names = |run: &RunReading| -> Vec<String> {
            let template = template();
            template.expected(run).map(|job| job.name.clone()).collect()
        };
        assert_eq!(
            names(&reading(vec![], false)),
            ["Build", "Unit", "Browser", "Production"]
        );
        let renamed = vec![done(1, "Build", 0, 60), running(2, "Unit tests", 61)];
        assert_eq!(
            names(&reading(renamed.clone(), false)),
            ["Unit", "Browser", "Production"]
        );
        assert_eq!(names(&reading(renamed, true)), [] as [String; 0]);
    }

    #[test]
    fn the_time_left_is_the_longest_job_of_each_wave() {
        for (jobs, left) in [
            (vec![], Some(290)),
            (vec![running(1, "Build", 0)], Some(270)),
            (
                vec![
                    done(1, "Build", 0, 10),
                    done(2, "Unit", 10, 15),
                    running(3, "Browser", 10),
                ],
                Some(220),
            ),
            (vec![running(1, "Build", -100)], Some(230)),
            (vec![running(1, "Compile", 0)], None),
            (vec![job(1, "Build", "waiting", None, None, None)], None),
        ] {
            let run = reading(jobs, false);
            assert_eq!(
                template().seconds_left(&run, at(20)),
                left,
                "{:?}",
                run.jobs
            );
        }
    }

    #[test]
    fn a_gate_that_is_still_to_come_or_a_job_without_a_time_gives_no_estimate() {
        let mut gated = template();
        gated.jobs[3].has_gate = true;
        assert_eq!(gated.seconds_left(&reading(vec![], false), at(0)), None);
        let let_in = vec![
            done(1, "Build", 0, 1),
            done(2, "Unit", 1, 2),
            done(3, "Browser", 1, 2),
            running(4, "Production", 10),
        ];
        assert_eq!(
            gated.seconds_left(&reading(let_in, false), at(20)),
            Some(20)
        );

        let mut timeless = template();
        timeless.jobs[0].seconds = None;
        assert_eq!(timeless.seconds_left(&reading(vec![], false), at(0)), None);
    }

    #[test]
    fn the_estimate_is_that_of_the_run_that_takes_longest() {
        let templates = [template()];
        let short = reading(vec![running(1, "Build", 0)], false);
        let long = reading(vec![], false);
        let ended = reading(vec![], true);
        let estimate = |runs: &[&RunReading], now| {
            estimated_end(runs.iter().copied(), &templates, at(20), at(now))
        };
        assert_eq!(estimate(&[&short, &long, &ended], 21), Some(at(310)));
        assert_eq!(estimate(&[&short], 21), Some(at(290)));
        assert_eq!(estimate(&[&short], 290), None, "it has passed");
        assert_eq!(estimate(&[&ended], 21), None);
        assert_eq!(
            estimated_end([&short].into_iter(), &[], at(20), at(21)),
            None
        );
    }

    #[test]
    fn a_template_is_forgotten_ninety_days_after_its_last_use() {
        const DAY: i64 = 24 * 60 * 60;
        let mut template = template();
        template.used_at = at(0);
        assert!(!template.is_forgotten(at(90 * DAY)));
        assert!(template.is_forgotten(at(90 * DAY + 1)));
        template.note_use(at(DAY));
        assert_eq!(template.used_at, at(0));
        template.note_use(at(DAY + 1));
        assert_eq!(template.used_at, at(DAY + 1));
    }
}
