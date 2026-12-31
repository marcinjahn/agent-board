//! What may be read next, and when.
//!
//! Every read that is wanted has a pace. Whatever is wanted, no more than a fixed number of reads
//! [start](super::starts) in any minute, all of them slow down when GitHub's hourly limit runs low,
//! and none starts when it is nearly used up or GitHub asked for a pause.

use jiff::{SignedDuration, Timestamp};

use super::facts::{Read, Request};
use super::reading::{EntryReading, Merge, RunKey, RunReading};
use super::record::Why;
use super::standing::last_end;
use super::starts::{COSTING, COSTING_WHEN_LOW};
use super::{DeployReadings, Following, StandingKind};
use crate::deploy_queue::DeployQueue;
use crate::deployments::RunState;

pub(super) const MINUTE: SignedDuration = SignedDuration::from_mins(1);

/// The fastest pace there is.
const FASTEST: SignedDuration = SignedDuration::from_secs(20);

/// With many runs under way their jobs are read this much apart for each of them.
const SECONDS_PER_RUN: i64 = 2;

/// How long after a merge its first run is looked for at the fastest pace.
const FIRST_RUN_WITHIN: SignedDuration = SignedDuration::from_mins(2);

/// With fewer reads left than this, none is made more than once a minute.
const SLOW_UNDER: u64 = 2000;

/// With fewer reads left than this, none is made until the reset.
const STOP_UNDER: u64 = 500;

/// How long the runs of an entry the hub finished are still read. The hub can be faster than the
/// reads of their last jobs.
const CLOSING_FOR: SignedDuration = SignedDuration::from_mins(5);

/// The pace of the reads that a deployment which shows done still needs. GitHub may never answer
/// them.
const SETTLING: SignedDuration = SignedDuration::from_mins(5);

/// How long the time of a read is kept that is not wanted any more, in case it is wanted again.
const MARK_KEPT_FOR: SignedDuration = SignedDuration::from_mins(10);

/// What to do now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    /// The reads to start, in this order. They count as started.
    pub reads: Vec<DueRead>,
    /// When the next round is due, unless the queue changes before. `None` when nothing is left to
    /// read.
    pub next: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueRead {
    pub request: Request,
    /// Whether what the last answer said is still known, so that GitHub may be asked for changes
    /// only.
    pub is_known: bool,
}

/// A read and the least time between two of it.
#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    /// Whether no entry wants it, only a pull request the queue does not hold. Such a read waits
    /// for those of the entries.
    is_outside_queue: bool,
    request: Request,
    every: SignedDuration,
}

#[derive(Default)]
struct Wishes {
    reads: Vec<Wanted>,
    /// Whether what is added now is wanted for a pull request the queue does not hold.
    is_outside_queue: bool,
}

impl Wishes {
    /// Two can want the same read. It is made at the faster pace of the two.
    fn add(&mut self, request: Request, every: SignedDuration) {
        let is_outside_queue = self.is_outside_queue;
        match self.reads.iter_mut().find(|known| known.request == request) {
            Some(known) => {
                known.every = known.every.min(every);
                known.is_outside_queue &= is_outside_queue;
            }
            None => self.reads.push(Wanted {
                is_outside_queue,
                request,
                every,
            }),
        }
    }

    fn add_run(&mut self, key: &RunKey, read: Read, every: SignedDuration) {
        let repository = key.repository.clone();
        self.add(Request { repository, read }, every);
    }
}

/// The highest of the limits that `remaining` reads still reach, which is all their number decides.
pub(super) fn floor_under(remaining: u64) -> u64 {
    [SLOW_UNDER, STOP_UNDER]
        .into_iter()
        .find(|limit| remaining >= *limit)
        .unwrap_or(0)
}

pub(super) fn later(at: Timestamp, by: SignedDuration) -> Timestamp {
    at.checked_add(by).unwrap_or(Timestamp::MAX)
}

impl DeployReadings {
    /// Settles, and tells what to read now. Those of the entries come first, and among them the one
    /// that is longest overdue.
    #[must_use = "the reads count as started"]
    pub fn begin_round<'a>(
        &mut self,
        following: impl Into<Following<'a>>,
        now: Timestamp,
    ) -> Round {
        let following = following.into();
        self.settle(following, now);
        let mut wanted = self.wanted(following, now);
        if let Some((_, until)) = self.stopped(now) {
            return Round {
                reads: Vec::new(),
                next: (!wanted.is_empty()).then_some(until),
            };
        }
        self.starts.forget_old(now);
        let costing = if self.low_until(now).is_some() {
            COSTING_WHEN_LOW
        } else {
            COSTING
        };
        wanted.sort_by_key(|wanted| (wanted.is_outside_queue, self.due(wanted)));
        let reads: Vec<DueRead> = wanted
            .iter()
            .filter(|wanted| self.due(wanted) <= now)
            .take(self.starts.room(costing))
            .map(|wanted| DueRead {
                request: wanted.request.clone(),
                is_known: self.has_answer(&wanted.request),
            })
            .collect();
        for read in &reads {
            self.mark(&read.request, now);
            self.starts.add(read.request.clone(), now);
        }
        let next = wanted.iter().map(|wanted| self.due(wanted)).min();
        Round {
            reads,
            next: next.map(|next| next.max(self.room_at(now))),
        }
    }

    fn due(&self, wanted: &Wanted) -> Timestamp {
        self.marks
            .iter()
            .find(|mark| mark.request == wanted.request)
            .map_or(Timestamp::MIN, |mark| later(mark.at, wanted.every))
    }

    /// From when on the ceilings let one more read start. The lower one ends with the reset.
    fn room_at(&self, now: Timestamp) -> Timestamp {
        let usual = self.starts.room_at(COSTING);
        match self.low_until(now) {
            Some(reset) => self.starts.room_at(COSTING_WHEN_LOW).min(reset.max(usual)),
            None => usual,
        }
    }

    /// Why nothing at all may be read, and until when.
    pub(super) fn stopped(&self, now: Timestamp) -> Option<(Why, Timestamp)> {
        let used_up = self
            .counts
            .iter()
            .filter(|count| count.remaining < STOP_UNDER)
            .map(|count| (Why::Limit, count.reset));
        let paused = self.pause.map(|pause| (Why::Slowed, pause.until));
        used_up
            .chain(paused)
            .filter(|(_, until)| *until > now)
            .max_by_key(|(_, until)| *until)
    }

    /// Until when little of the hourly limit is left.
    fn low_until(&self, now: Timestamp) -> Option<Timestamp> {
        self.counts
            .iter()
            .filter(|count| count.reset > now && count.remaining < SLOW_UNDER)
            .map(|count| count.reset)
            .max()
    }

    /// Drops the times of reads nobody wants any more, their failures at once, and the counts whose
    /// reset has passed.
    pub(super) fn forget_marks(&mut self, following: Following<'_>, now: Timestamp) {
        self.counts.retain(|count| count.reset > now);
        let wanted = self.wanted(following, now);
        self.marks.retain_mut(|mark| {
            // A clock that was set back does not stop the reads.
            mark.at = mark.at.min(now);
            let is_wanted = wanted.iter().any(|wanted| wanted.request == mark.request);
            if !is_wanted {
                mark.failure = None;
            }
            is_wanted || now.duration_since(mark.at) < MARK_KEPT_FOR
        });
    }

    /// The readings of the entries that were finished a moment ago.
    fn closing_readings(&self, queue: &DeployQueue, now: Timestamp) -> Vec<&EntryReading> {
        queue
            .entries()
            .iter()
            .filter(|entry| {
                entry
                    .finished_at
                    .is_some_and(|at| now.duration_since(at) < CLOSING_FOR)
            })
            .filter_map(|entry| self.entries.get(&entry.id))
            .collect()
    }

    fn wanted(&self, following: Following<'_>, now: Timestamp) -> Vec<Wanted> {
        let open: Vec<(bool, &EntryReading)> = following
            .tracked()
            .iter()
            .filter(|tracked| !tracked.is_finished())
            .filter_map(|tracked| {
                let reading = self.entries.get(tracked.id.as_ref())?;
                Some((tracked.entry.is_none(), reading))
            })
            .collect();
        let closing = self.closing_readings(following.queue, now);
        let under_way: Vec<&EntryReading> = open
            .iter()
            .map(|(_, reading)| *reading)
            .chain(closing.iter().copied())
            .collect();
        let jobs_pace = self.jobs_pace(&under_way);
        let mut wishes = Wishes::default();
        for found in closing.iter().flat_map(|reading| &reading.runs) {
            want_the_end(&found.key, self.run(&found.key), jobs_pace, &mut wishes);
        }
        for (is_outside_queue, reading) in open {
            wishes.is_outside_queue = is_outside_queue;
            let is_done = self
                .standing_of(reading, false)
                .is_some_and(|standing| standing.kind == StandingKind::Done);
            if is_done {
                want_to_settle(reading, &self.runs_of(reading), &mut wishes);
            } else {
                want_for_entry(reading, now, &mut wishes);
            }
            for found in &reading.runs {
                let run = self.run(&found.key);
                let is_listed = run.is_some_and(|run| is_listed(reading, run));
                if !is_done && !is_listed {
                    let read = Read::Run { run: found.key.id };
                    wishes.add_run(&found.key, read, MINUTE);
                }
                if let Some(run) = run {
                    want_for_run(run, jobs_pace, &mut wishes);
                }
            }
        }
        if self.low_until(now).is_some() {
            for wanted in &mut wishes.reads {
                wanted.every = wanted.every.max(MINUTE);
            }
        }
        wishes.reads
    }

    /// How often the jobs of a run are read, by how many runs are under way.
    fn jobs_pace(&self, followed: &[&EntryReading]) -> SignedDuration {
        let under_way = self
            .runs
            .iter()
            .filter(|run| !run.state.has_ended())
            .filter(|run| followed.iter().any(|reading| reading.has_run(&run.key)))
            .count();
        let apart = SECONDS_PER_RUN.saturating_mul(i64::try_from(under_way).unwrap_or(i64::MAX));
        FASTEST.max(SignedDuration::from_secs(apart))
    }
}

/// What is read of a deployment that shows done, until no reading can take that back.
fn want_to_settle(reading: &EntryReading, runs: &[Option<&RunReading>], wishes: &mut Wishes) {
    let Some(merge) = reading.merge() else {
        return;
    };
    let end = last_end(runs.iter().copied().flatten());
    let mut add = |read| {
        let repository = reading.repository.clone();
        wishes.add(Request { repository, read }, SETTLING);
    };
    for workflow in reading.unanswered_looks(end) {
        let since = merge.at;
        add(Read::NextRuns { workflow, since });
    }
    for head in &reading.questions.contains {
        add(contains(merge, head));
    }
}

/// What is read to know the merge and the runs that belong. Little of it is needed once the
/// deployment is done.
fn want_for_entry(reading: &EntryReading, now: Timestamp, wishes: &mut Wishes) {
    let mut add = |read, every| {
        let repository = reading.repository.clone();
        wishes.add(Request { repository, read }, every);
    };
    let Some(merge) = reading.merge() else {
        if let Some(number) = reading.number {
            add(Read::Pull { number }, MINUTE);
        }
        return;
    };
    let is_fresh = now.duration_since(merge.at) < FIRST_RUN_WITHIN;
    let runs = Read::Runs {
        commit: merge.commit.clone(),
    };
    add(
        runs,
        if reading.runs.is_empty() && is_fresh {
            FASTEST
        } else {
            MINUTE
        },
    );
    for &workflow in &reading.questions.next_runs {
        let since = merge.at;
        add(Read::NextRuns { workflow, since }, MINUTE);
    }
    for head in &reading.questions.contains {
        add(contains(merge, head), MINUTE);
    }
}

fn contains(merge: &Merge, head: &str) -> Read {
    Read::Contains {
        base: merge.commit.clone(),
        head: head.to_owned(),
    }
}

/// What is read of a run beside its state.
fn want_for_run(run: &RunReading, jobs_pace: SignedDuration, wishes: &mut Wishes) {
    let id = run.key.id;
    want_jobs(run, jobs_pace, wishes);
    if run.waits() {
        wishes.add_run(&run.key, Read::Gates { run: id }, MINUTE);
    }
    if run.lacks_past_gates() {
        wishes.add_run(&run.key, Read::PastGates { run: id }, MINUTE);
    }
}

fn want_jobs(run: &RunReading, jobs_pace: SignedDuration, wishes: &mut Wishes) {
    if !run.jobs_are_final {
        let is_moving = !run.state.has_ended() && run.shown_state() == RunState::Running;
        let every = if is_moving { jobs_pace } else { MINUTE };
        wishes.add_run(&run.key, Read::Jobs { run: run.key.id }, every);
    }
}

/// What is read of a run whose entry the hub finished: how it ended, until its jobs were read once
/// after that.
fn want_the_end(
    key: &RunKey,
    run: Option<&RunReading>,
    jobs_pace: SignedDuration,
    wishes: &mut Wishes,
) {
    if run.is_none_or(|run| !run.state.has_ended()) {
        wishes.add_run(key, Read::Run { run: key.id }, MINUTE);
    }
    if let Some(run) = run {
        want_jobs(run, jobs_pace, wishes);
    }
}

/// Whether the runs of the merge commit tell the state of this one.
fn is_listed(reading: &EntryReading, run: &RunReading) -> bool {
    run.key.repository == reading.repository
        && reading
            .merge()
            .is_some_and(|merge| merge.commit == run.commit)
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::super::facts::{Answer, Count, Failure, Outcome, PullFacts};
    use super::super::test_support::{
        BUILD, GitHub, ID, MERGE, OTHER_PULL, PULL, RUN, add, at, follow, hub_run, job, pull,
        queue_of, run, set,
    };
    use super::*;
    use crate::deployments::RowState;
    use crate::pull_request::PullRequest;

    fn github(status: &str, conclusion: Option<&str>) -> GitHub {
        GitHub {
            pulls: vec![(42, pull(MERGE, 1))],
            runs: vec![run(3, BUILD, "push", MERGE, status, conclusion)],
            ..GitHub::default()
        }
    }

    /// The reads that are wanted at the second, with their paces.
    fn paces(readings: &DeployReadings, queue: &DeployQueue, second: i64) -> Vec<(Read, i64)> {
        readings
            .wanted(queue.into(), at(second))
            .into_iter()
            .map(|wanted| (wanted.request.read, wanted.every.as_secs()))
            .collect()
    }

    fn runs_of_merge() -> Read {
        Read::Runs {
            commit: MERGE.to_owned(),
        }
    }

    #[test]
    fn each_state_of_an_entry_has_its_reads_and_paces() {
        let jobs = Read::Jobs { run: 3 };
        let unmerged = GitHub {
            pulls: vec![(
                42,
                super::super::PullFacts {
                    merged_at: None,
                    is_open: true,
                    ..pull(MERGE, 1)
                },
            )],
            ..GitHub::default()
        };
        let no_run = GitHub {
            runs: vec![],
            ..github("queued", None)
        };
        let waiting = GitHub {
            jobs: vec![(3, vec![job(1, "Ship", "waiting", None, None, None)])],
            ..github("in_progress", None)
        };
        for (github, second, expected) in [
            (unmerged, 90, vec![(Read::Pull { number: 42 }, 60)]),
            (no_run.clone(), 90, vec![(runs_of_merge(), 20)]),
            (no_run, 121, vec![(runs_of_merge(), 60)]),
            (
                github("queued", None),
                90,
                vec![(runs_of_merge(), 60), (jobs.clone(), 60)],
            ),
            (
                github("in_progress", None),
                90,
                vec![(runs_of_merge(), 60), (jobs.clone(), 20)],
            ),
            (
                waiting,
                90,
                vec![
                    (runs_of_merge(), 60),
                    (jobs, 60),
                    (Read::Gates { run: 3 }, 60),
                ],
            ),
            (
                github("completed", Some("success")),
                90,
                vec![(runs_of_merge(), 60)],
            ),
            (github("completed", Some("success")), 200, vec![]),
        ] {
            let queue = queue_of(PULL);
            let mut readings = DeployReadings::default();
            follow(&mut readings, &queue, &github, 5..=second);
            assert_eq!(paces(&readings, &queue, second), expected, "{second}");
        }
    }

    /// A build under way that the hub calls finished at second 31, and its last job.
    fn finished_early(state: RowState) -> (DeployQueue, DeployReadings, GitHub) {
        let mut queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        let under_way = GitHub {
            jobs: vec![(3, vec![job(1, "Ship", "in_progress", None, Some(9), None)])],
            ..github("in_progress", None)
        };
        follow(&mut readings, &queue, &under_way, 5..=30);
        set(&mut queue, ID, state, 31);
        (queue, readings, under_way)
    }

    #[test]
    fn the_runs_of_a_finished_entry_are_read_to_their_end_and_teach() {
        let (queue, mut readings, under_way) = finished_early(RowState::Succeeded);
        let expected = [(Read::Run { run: 3 }, 60), (Read::Jobs { run: 3 }, 20)];
        assert_eq!(paces(&readings, &queue, 31), expected);
        follow(&mut readings, &queue, &under_way, 31..=40);
        assert_eq!(readings.templates, []);

        let done = job(1, "Ship", "completed", Some("success"), Some(9), Some(70));
        let mut ended = github("completed", Some("success"));
        ended.jobs = vec![(3, vec![done])];
        ended
            .runs
            .push(run(50, BUILD + 1, "push", MERGE, "in_progress", None));
        let asked = follow(&mut readings, &queue, &ended, 41..=330);
        assert!(
            asked.iter().all(|request| matches!(
                request.read,
                Read::Run { run: 3 } | Read::Jobs { run: 3 }
            )),
            "no new run is looked for: {asked:?}"
        );
        assert!(readings.runs[0].jobs_are_final);
        assert_eq!(readings.templates.len(), 1);
        assert_eq!(paces(&readings, &queue, 200), [], "each was read once more");
    }

    #[test]
    fn nothing_is_read_five_minutes_after_an_entry_was_finished() {
        for state in [RowState::Succeeded, RowState::Cancelled] {
            let (queue, mut readings, under_way) = finished_early(state);
            let asked = follow(&mut readings, &queue, &under_way, 31..=330);
            assert_ne!(asked, []);
            let round = readings.begin_round(&queue, at(331));
            assert_eq!((round.reads, round.next), (vec![], None), "{state}");
        }
    }

    #[test]
    fn the_jobs_of_a_run_that_ended_are_read_until_they_have_ended_too() {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        let ended = |status, conclusion| GitHub {
            jobs: vec![(3, vec![job(1, "Ship", status, conclusion, Some(9), None)])],
            ..github("completed", Some("success"))
        };
        let jobs = (Read::Jobs { run: 3 }, 60);
        follow(&mut readings, &queue, &ended("in_progress", None), 5..=66);
        assert!(paces(&readings, &queue, 66).contains(&jobs));
        let whole = ended("completed", Some("success"));
        follow(&mut readings, &queue, &whole, 67..=200);
        assert_eq!(paces(&readings, &queue, 200), []);
    }

    #[test]
    fn past_gates_are_read_once() {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        let waiting = GitHub {
            jobs: vec![(3, vec![job(1, "Ship", "waiting", None, None, None)])],
            gates: vec!["production".to_owned()],
            ..github("in_progress", None)
        };
        follow(&mut readings, &queue, &waiting, 5..=30);
        let done = job(1, "Ship", "completed", Some("success"), Some(40), Some(50));
        let ended = GitHub {
            jobs: vec![(3, vec![done])],
            ..github("completed", Some("success"))
        };
        let asked = follow(&mut readings, &queue, &ended, 31..=400);
        let past = asked
            .iter()
            .filter(|request| request.read == Read::PastGates { run: 3 })
            .count();
        assert_eq!(past, 1);
        let job = &readings.templates[0].jobs[0];
        assert!(job.has_gate);
        assert_eq!(job.environment.as_deref(), Some("production"));
    }

    #[test]
    fn runs_the_merge_commit_does_not_list_are_read_by_themselves() {
        let mut queue = queue_of(PULL);
        hub_run(&mut queue, ID, 9);
        let mut readings = DeployReadings::default();
        readings.settle(&queue, at(1));
        assert_eq!(
            paces(&readings, &queue, 1),
            [(Read::Pull { number: 42 }, 60), (Read::Run { run: 9 }, 60)]
        );

        let own = queue_of(RUN);
        let mut readings = DeployReadings::default();
        readings.settle(&own, at(1));
        assert_eq!(paces(&readings, &own, 1), [(Read::Run { run: 9001 }, 60)]);
    }

    #[test]
    fn the_jobs_of_many_runs_are_read_less_often() {
        let queue = queue_of(PULL);
        for (runs, pace) in [(1, 20), (10, 20), (11, 22), (20, 40)] {
            let github = GitHub {
                pulls: vec![(42, pull(MERGE, 1))],
                runs: (3..3 + runs)
                    .map(|id| run(id, BUILD + id, "push", MERGE, "in_progress", None))
                    .collect(),
                ..GitHub::default()
            };
            let mut readings = DeployReadings::default();
            follow(&mut readings, &queue, &github, 5..=6);
            let paces = paces(&readings, &queue, 6);
            assert!(paces.contains(&(Read::Jobs { run: 3 }, pace)), "{runs}");
        }
    }

    #[test]
    fn no_read_is_made_before_its_time_also_after_a_failure() {
        let queue = queue_of(PULL);
        for failure in [
            Failure::Refused,
            Failure::Timeout,
            Failure::Failed,
            Failure::NoLogin,
        ] {
            let mut readings = DeployReadings::default();
            let round = readings.begin_round(&queue, at(0));
            assert_eq!((round.reads.len(), round.next), (1, Some(at(60))));
            assert!(!round.reads[0].is_known);
            let again = readings.begin_round(&queue, at(1));
            assert_eq!(again.reads, [], "it is under way");
            let request = &round.reads[0].request;
            readings.record(request, Outcome::Failed(failure), None, at(2));
            for (second, reads) in [(3, 0), (61, 0), (62, 1)] {
                let round = readings.begin_round(&queue, at(second));
                assert_eq!(round.reads.len(), reads, "{failure:?} {second}");
            }
        }
    }

    #[test]
    fn a_read_somebody_else_made_is_not_made_again() {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        readings.settle(&queue, at(0));
        let unmerged = Outcome::Answered(Answer::Pull(super::super::PullFacts {
            merged_at: None,
            ..pull(MERGE, 1)
        }));
        let request = readings.wanted((&queue).into(), at(0)).remove(0).request;
        readings.record(&request, unmerged, None, at(10));
        assert_eq!(readings.begin_round(&queue, at(69)).reads, []);
        let round = readings.begin_round(&queue, at(70));
        assert_eq!(round.reads.len(), 1);
        assert!(round.reads[0].is_known);
    }

    /// Adds an unmerged pull request of the shop for each number, each with one read to make.
    fn add_pulls(queue: &mut DeployQueue, numbers: Range<u64>) {
        for number in numbers {
            add(queue, &url_of(number), 0);
        }
    }

    fn url_of(number: u64) -> String {
        format!("https://github.com/example-org/shop/pull/{number}")
    }

    fn open_pull() -> Outcome {
        Outcome::Answered(Answer::Pull(PullFacts {
            merged_at: None,
            is_open: true,
            ..pull(MERGE, 1)
        }))
    }

    /// Starts what may start at the second and gives each read the same answer.
    fn round_of(
        readings: &mut DeployReadings,
        queue: &DeployQueue,
        second: i64,
        outcome: &Outcome,
    ) -> usize {
        let round = readings.begin_round(queue, at(second));
        for read in &round.reads {
            readings.record(&read.request, outcome.clone(), None, at(second));
        }
        round.reads.len()
    }

    #[test]
    fn forty_reads_that_may_cost_start_in_a_minute_and_the_longest_overdue_goes_first() {
        let mut queue = DeployQueue::default();
        add_pulls(&mut queue, 100..160);
        let mut readings = DeployReadings::default();
        let first = readings.begin_round(&queue, at(0));
        assert_eq!((first.reads.len(), first.next), (40, Some(at(60))));
        assert_eq!(readings.begin_round(&queue, at(59)).reads, []);
        let second = readings.begin_round(&queue, at(60));
        assert_eq!(second.reads.len(), 40);
        let is_new = |read: &DueRead| !first.reads.contains(read);
        assert!(second.reads[..20].iter().all(is_new), "20 were left over");
        assert!(!second.reads[20..].iter().any(is_new));
    }

    #[test]
    fn unchanged_answers_make_room_up_to_sixty_reads_in_a_minute() {
        let mut queue = DeployQueue::default();
        add_pulls(&mut queue, 100..170);
        let mut readings = DeployReadings::default();
        for second in [0, 60] {
            assert_eq!(round_of(&mut readings, &queue, second, &open_pull()), 40);
        }
        for started in [40, 20, 0] {
            let reads = round_of(&mut readings, &queue, 200, &Outcome::Unchanged);
            assert_eq!(reads, started);
        }
        assert_eq!(readings.begin_round(&queue, at(200)).next, Some(at(260)));
    }

    #[test]
    fn a_failed_answer_makes_no_room() {
        let mut queue = DeployQueue::default();
        add_pulls(&mut queue, 100..160);
        let mut readings = DeployReadings::default();
        let failed = Outcome::Failed(Failure::Timeout);
        assert_eq!(round_of(&mut readings, &queue, 0, &failed), 40);
        let round = readings.begin_round(&queue, at(1));
        assert_eq!((round.reads, round.next), (vec![], Some(at(60))));
    }

    #[test]
    fn under_two_thousand_left_twenty_reads_may_cost_until_the_reset() {
        let mut queue = DeployQueue::default();
        add_pulls(&mut queue, 100..170);
        let mut readings = DeployReadings::default();
        readings.note_count(Count {
            remaining: 1999,
            reset: at(100),
        });
        for second in [0, 60] {
            assert_eq!(readings.begin_round(&queue, at(second)).reads.len(), 20);
        }
        let round = readings.begin_round(&queue, at(61));
        assert_eq!((round.reads, round.next), (vec![], Some(at(100))));
        assert_eq!(readings.begin_round(&queue, at(100)).reads.len(), 20);
    }

    #[test]
    fn the_next_round_is_when_the_ceiling_that_is_reached_leaves_room() {
        for (before, then, next) in [
            // All sixty are started: the first of them leaves room.
            (40, 20, 60),
            // Forty may still cost: only one of those leaves room.
            (20, 40, 70),
        ] {
            let mut queue = DeployQueue::default();
            add_pulls(&mut queue, 100..100 + before);
            let mut readings = DeployReadings::default();
            round_of(&mut readings, &queue, 0, &Outcome::Unchanged);
            add_pulls(&mut queue, 200..300);
            let round = readings.begin_round(&queue, at(10));
            assert_eq!((round.reads.len(), round.next), (then, Some(at(next))));
        }
    }

    const SIMULATED: i64 = 600;

    /// Deployments that each have a run under way, as GitHub tells them.
    fn under_way(numbers: impl Iterator<Item = u64> + Clone) -> GitHub {
        GitHub {
            pulls: numbers
                .clone()
                .map(|number| (number, pull(&commit_of(number), 1)))
                .collect(),
            runs: numbers
                .clone()
                .map(|number| {
                    let commit = commit_of(number);
                    run(number, BUILD, "push", &commit, "in_progress", None)
                })
                .collect(),
            jobs: numbers
                .map(|number| {
                    let job = job(number, "Ship", "in_progress", None, Some(2), None);
                    (number, vec![job])
                })
                .collect(),
            ..GitHub::default()
        }
    }

    /// A read that started in the simulation.
    struct Started {
        second: i64,
        request: Request,
        is_costing: bool,
    }

    /// Follows queued and waited-for deployments for ten minutes. Every third answer to a read
    /// that was answered before says that nothing changed.
    fn simulate(queued: Range<u64>, waited: Range<u64>) -> Vec<Started> {
        let mut queue = DeployQueue::default();
        add_pulls(&mut queue, queued.clone());
        let pulls: Vec<PullRequest> = waited
            .clone()
            .map(|number| PullRequest::from_url(&url_of(number)).unwrap())
            .collect();
        let following = Following {
            queue: &queue,
            waited: &pulls,
        };
        let github = under_way(queued.chain(waited));
        let mut readings = DeployReadings::default();
        let mut started = Vec::new();
        let mut known = 0;
        for second in 0..SIMULATED {
            loop {
                let round = readings.begin_round(following, at(second));
                if round.reads.is_empty() {
                    break;
                }
                for read in round.reads {
                    known += usize::from(read.is_known);
                    let is_unchanged = read.is_known && known % 3 == 0;
                    let outcome = if is_unchanged {
                        Outcome::Unchanged
                    } else {
                        github.outcome(&read.request)
                    };
                    readings.record(&read.request, outcome, None, at(second));
                    started.push(Started {
                        second,
                        request: read.request,
                        is_costing: !is_unchanged,
                    });
                }
            }
            readings.settle(following, at(second));
        }
        started
    }

    /// The most reads, and the most that may cost, that started in any minute.
    fn busiest_minute(started: &[Started]) -> (usize, usize) {
        (0..SIMULATED)
            .map(|from| {
                let in_it = |start: &&Started| (from..from + 60).contains(&start.second);
                let all = started.iter().filter(in_it).count();
                let costing = started.iter().filter(in_it).filter(|s| s.is_costing);
                (all, costing.count())
            })
            .fold((0, 0), |most, of| (most.0.max(of.0), most.1.max(of.1)))
    }

    /// Of the chosen reads of the deployments: when the last of them was made first, and the
    /// longest that one was not made again, also at the end.
    fn freshness(
        started: &[Started],
        numbers: Range<u64>,
        read_of: impl Fn(u64) -> Read,
    ) -> (i64, i64) {
        numbers.fold((0, 0), |(last_first, oldest), number| {
            let read = read_of(number);
            let mut seconds: Vec<i64> = started
                .iter()
                .filter(|start| start.request.read == read)
                .map(|start| start.second)
                .collect();
            let first = *seconds.first().expect("nothing is starved");
            seconds.push(SIMULATED);
            let gap = seconds.windows(2).map(|pair| pair[1] - pair[0]).max();
            (last_first.max(first), oldest.max(gap.unwrap_or_default()))
        })
    }

    fn commit_of(number: u64) -> String {
        format!("{number:040x}")
    }

    fn run_list(number: u64) -> Read {
        Read::Runs {
            commit: commit_of(number),
        }
    }

    fn jobs_of(number: u64) -> Read {
        Read::Jobs { run: number }
    }

    /// What ten minutes showed of some deployments: by when each of their run lists and jobs had
    /// been read, and the longest that one of those was then not read again.
    fn assert_fresh(started: &[Started], numbers: Range<u64>, read_by: [i64; 2], oldest: [i64; 2]) {
        let reads: [fn(u64) -> Read; 2] = [run_list, jobs_of];
        for ((read_of, read_by), oldest) in reads.into_iter().zip(read_by).zip(oldest) {
            let (last_first, longest) = freshness(started, numbers.clone(), read_of);
            let read = read_of(numbers.start);
            assert!(last_first <= read_by, "{read:?} first at {last_first}");
            assert!(longest <= oldest, "{read:?} left for {longest}");
        }
    }

    #[test]
    fn twenty_deployments_under_way_are_read_every_minute() {
        let started = simulate(100..120, 500..500);
        assert_eq!(busiest_minute(&started), (51, 40));
        assert_fresh(&started, 100..120, [0, 60], [60, 60]);
    }

    #[test]
    fn fifty_deployments_under_way_are_all_read_within_the_ceilings() {
        let started = simulate(100..150, 500..500);
        assert_eq!(busiest_minute(&started), (60, 40));
        assert_fresh(&started, 100..150, [240, 240], [180, 180]);
    }

    #[test]
    fn what_is_waited_for_beside_twenty_deployments_still_gets_its_turn() {
        let started = simulate(100..120, 500..510);
        assert_eq!(busiest_minute(&started), (60, 40));
        assert_fresh(&started, 100..120, [60, 120], [60, 60]);
        assert_fresh(&started, 500..510, [60, 120], [120, 60]);
    }

    #[test]
    fn the_lowest_count_slows_and_stops_the_reads_until_its_reset() {
        for (counts, slow, stopped) in [
            (&[(2000, 900)][..], false, None),
            (&[(1999, 900)], true, None),
            (&[(500, 900)], true, None),
            (&[(499, 900)], true, Some(900)),
            (&[(4000, 950), (499, 900)], true, Some(900)),
            (&[(400, 700), (499, 900)], true, Some(900)),
            (&[(499, 900), (4000, 900)], true, Some(900)),
        ] {
            let queue = queue_of(PULL);
            let mut readings = DeployReadings::default();
            follow(&mut readings, &queue, &github("in_progress", None), 5..=30);
            for &(remaining, reset) in counts {
                readings.note_count(Count {
                    remaining,
                    reset: at(reset),
                });
            }
            let pace = if slow { 60 } else { 20 };
            assert!(
                paces(&readings, &queue, 30).contains(&(Read::Jobs { run: 3 }, pace)),
                "{counts:?}"
            );
            let round = readings.begin_round(&queue, at(200));
            assert_eq!(round.reads.is_empty(), stopped.is_some(), "{counts:?}");
            if let Some(second) = stopped {
                assert_eq!(round.next, Some(at(second)));
                assert_eq!(readings.stopped(at(200)).unwrap().0, Why::Limit);
                assert_ne!(readings.begin_round(&queue, at(second)).reads, []);
            }
        }
    }

    #[test]
    fn a_used_up_limit_stops_the_reads_until_the_reset() {
        let mut queue = queue_of(PULL);
        add(&mut queue, OTHER_PULL, 0);
        for (until, second) in [(Some(at(900)), 900), (None, 62)] {
            let mut readings = DeployReadings::default();
            let round = readings.begin_round(&queue, at(0));
            let limit = Outcome::Failed(Failure::Limit { until });
            readings.record(&round.reads[0].request, limit, None, at(2));
            assert_eq!(readings.begin_round(&queue, at(61)).next, Some(at(second)));
            assert_ne!(readings.begin_round(&queue, at(second)).reads, []);
        }
    }

    #[test]
    fn a_pause_gets_longer_until_a_read_succeeds() {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        let request = readings.begin_round(&queue, at(0)).reads.remove(0).request;
        let slowed = |until| Outcome::Failed(Failure::Slowed { until });
        let mut now = 0;
        for wait in [60, 120, 240, 480, 960, 1920, 1920] {
            readings.record(&request, slowed(None), None, at(now));
            let another = readings.pause;
            readings.record(&request, slowed(None), None, at(now));
            assert_eq!(readings.pause, another, "it was under way");
            assert_eq!(
                readings.stopped(at(now)),
                Some((Why::Slowed, at(now + wait)))
            );
            now += wait;
            assert_eq!(readings.stopped(at(now)), None);
        }
        let unmerged = || {
            Outcome::Answered(Answer::Pull(super::super::PullFacts {
                merged_at: None,
                ..pull(MERGE, 1)
            }))
        };
        readings.record(&request, unmerged(), None, at(now));
        assert_eq!(readings.pause, None);
        readings.record(&request, slowed(Some(at(now + 7))), None, at(now));
        readings.record(&request, unmerged(), None, at(now + 1));
        assert_eq!(
            readings.stopped(at(now + 1)),
            Some((Why::Slowed, at(now + 7))),
            "a read that was under way does not end it"
        );
    }

    #[test]
    fn a_clock_that_was_set_back_does_not_stop_the_reads() {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        assert_eq!(readings.begin_round(&queue, at(9000)).reads.len(), 1);
        assert_eq!(readings.begin_round(&queue, at(100)).reads, []);
        assert_eq!(readings.begin_round(&queue, at(160)).reads.len(), 1);
    }
}
