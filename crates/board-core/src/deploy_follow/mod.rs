//! What GitHub says of the deployments in the [deploy queue](crate::deploy_queue), beside what the
//! hub says of them.
//!
//! 1. The caller goes in rounds. [`DeployReadings::begin_round`] tells what may be read now and when
//!    to come back, [`DeployReadings::record`] takes each answer or failure, and
//!    [`DeployReadings::settle`] draws the conclusions: which runs belong to an entry, what the next
//!    deployment can expect and whether hub and GitHub contradict each other.
//! 2. The readings change nothing the hub or the owner wrote. What the hub is typed of them, and what
//!    the owner is called for without a hub, is decided by [`deploy_lines`](crate::deploy_lines).
//! 3. Nothing here reads a clock, a file or the network. The caller passes the time and saves the
//!    readings when they changed.

mod belonging;
mod facts;
mod file;
mod reading;
mod record;
mod schedule;
mod standing;
mod template;
#[cfg(test)]
pub(crate) mod test_support;
mod view;

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub use self::facts::{
    Answer, Count, Failure, JobFacts, JobState, Outcome, PullFacts, Read, Repository, Request,
    RunFacts, RunList, StepFacts,
};
pub use self::file::FileError;
pub use self::reading::{AttachedBy, PullState};
pub use self::record::Why;
pub use self::schedule::{DueRead, Round};
pub use self::standing::{DerivedStanding, StandingKind, StopKind};
pub use self::view::{Followed, NotRead, PullView};

use self::belonging::{Found, Subject, belonging, is_deploying_event};
use self::reading::{EntryReading, RunKey, RunReading};
use self::record::{Mark, Pause};
use self::standing::{differs_since, last_end, standing, stops};
use self::template::RunTemplate;
use crate::deploy_queue::{DeployQueue, Entry, EntryState};
use crate::deployments::{RowState, RunState};

/// What is known from GitHub of the queue's entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeployReadings {
    /// By the entry's id.
    entries: BTreeMap<String, EntryReading>,
    runs: Vec<RunReading>,
    templates: Vec<RunTemplate>,
    marks: Vec<Mark>,
    /// The last count for each reset that has not passed.
    counts: Vec<Count>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pause: Option<Pause>,
    /// When the reads of the last minute started, the oldest first.
    #[serde(skip)]
    starts: Vec<Timestamp>,
}

/// A run that does not go on by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// Its address.
    pub run: String,
    pub attempt: u64,
    pub kind: StopKind,
}

/// An entry with the runs its address and its hub name.
struct Followable<'a> {
    entry: &'a Entry,
    own_run: Option<RunKey>,
    hub_runs: Vec<RunKey>,
}

impl<'a> Followable<'a> {
    fn new(entry: &'a Entry) -> Self {
        Self {
            entry,
            own_run: RunKey::from_url(&entry.url),
            hub_runs: entry
                .runs
                .iter()
                .filter_map(|run| RunKey::from_url(run.get("url")?.as_str()?))
                // The owner takes deployments of their own repositories only, so nothing else is
                // read because a hub named it.
                .filter(|key| key.repository.owner.eq_ignore_ascii_case(&entry.owner))
                .collect(),
        }
    }
}

impl DeployReadings {
    /// Draws the conclusions from what was read and from what the queue says now. Doing it twice
    /// changes nothing more.
    pub fn settle(&mut self, queue: &DeployQueue, now: Timestamp) {
        self.keep_up_with(queue);
        self.find_runs(queue, now);
        self.learn(queue, now);
        self.compare_with_hub(queue, now);
        self.forget(queue, now);
    }

    /// Whether both say the same, apart from when it was read last and how many reads are left. Then
    /// a caller that has saved one need not save the other: what it loses with a restart, the next
    /// reads tell again.
    #[must_use]
    pub fn says_the_same_as(&self, other: &Self) -> bool {
        self.without_read_times() == other.without_read_times()
    }

    fn without_read_times(&self) -> Self {
        let mut told = self.clone();
        for reading in told.entries.values_mut() {
            reading.read_at = reading.read_at.map(|_| Timestamp::MIN);
            reading.looked_at = reading.looked_at.map(|_| Timestamp::MIN);
            reading.looks.clear();
        }
        told.marks.retain(|mark| mark.failure.is_some());
        for mark in &mut told.marks {
            mark.at = Timestamp::MIN;
        }
        for count in &mut told.counts {
            count.remaining = schedule::floor_under(count.remaining);
        }
        told.starts.clear();
        told
    }

    /// Begins to follow what is new in the queue or requested anew, and drops what left it.
    fn keep_up_with(&mut self, queue: &DeployQueue) {
        let mut begun_anew = Vec::new();
        self.entries.retain(|id, reading| {
            let Ok(entry) = queue.entry(id) else {
                return false;
            };
            let is_same = is_same_round(reading, entry);
            if !is_same {
                begun_anew.push(reading.repository.clone());
            }
            is_same
        });
        self.marks
            .retain(|mark| !begun_anew.contains(&mark.request.repository));
        for entry in queue.entries() {
            if !entry.state.is_finished() && !self.entries.contains_key(&entry.id) {
                self.entries
                    .insert(entry.id.clone(), EntryReading::new(entry));
            }
        }
    }

    fn find_runs(&mut self, queue: &DeployQueue, now: Timestamp) {
        let followed: Vec<Followable<'_>> = queue
            .entries()
            .iter()
            .filter(|entry| self.entries.contains_key(&entry.id))
            .map(Followable::new)
            .collect();
        let subjects: Vec<Subject<'_>> = followed
            .iter()
            .filter_map(|followed| {
                Some(Subject {
                    reading: self.entries.get(&followed.entry.id)?,
                    own_run: followed.own_run.as_ref(),
                    hub_runs: &followed.hub_runs,
                    is_finished: followed.entry.state.is_finished(),
                })
            })
            .collect();
        let found = belonging(&subjects, &self.runs, &self.templates);
        for (followed, found) in followed.iter().zip(found) {
            let reading = self.entries.get_mut(&followed.entry.id);
            if let Some((reading, found)) = reading.zip(found) {
                take_found(reading, found, &self.templates, now);
            }
        }
    }

    /// Makes the templates from each deployment that ended well, once.
    fn learn(&mut self, queue: &DeployQueue, now: Timestamp) {
        for entry in queue.entries() {
            let Some(reading) = self.entries.get(&entry.id) else {
                continue;
            };
            if reading.has_taught || !self.can_teach(entry, reading) {
                continue;
            }
            let learned: Vec<RunTemplate> = self
                .runs_of(reading)
                .into_iter()
                .flatten()
                .filter(|run| run.state == RunState::Succeeded)
                .filter_map(|run| RunTemplate::learned(run, now))
                .collect();
            for template in learned {
                self.templates.retain(|known| {
                    known.workflow != template.workflow || known.repository != template.repository
                });
                self.templates.push(template);
            }
            if let Some(reading) = self.entries.get_mut(&entry.id) {
                reading.has_taught = true;
            }
        }
    }

    /// Whether the entry's deployment ended well and everything a template is made of was read.
    fn can_teach(&self, entry: &Entry, reading: &EntryReading) -> bool {
        let is_finished = entry.state.is_finished();
        let is_unwell = matches!(
            entry.state,
            EntryState::Taken(RowState::Failed | RowState::Cancelled)
        );
        let is_done = self
            .standing_of(reading, is_finished)
            .is_some_and(|standing| standing.kind == StandingKind::Done);
        !is_unwell
            && is_done
            && self
                .runs_of(reading)
                .into_iter()
                .flatten()
                .all(|run| run.jobs_are_final && (is_finished || !run.lacks_past_gates()))
    }

    fn compare_with_hub(&mut self, queue: &DeployQueue, now: Timestamp) {
        for entry in queue.entries() {
            let Some(reading) = self.entries.get(&entry.id) else {
                continue;
            };
            let standing = self.standing_of(reading, entry.state.is_finished());
            let since = differs_since(reading.differs_since, standing.as_ref(), entry.state, now);
            if let Some(reading) = self.entries.get_mut(&entry.id) {
                reading.differs_since = since;
            }
        }
    }

    /// Drops what no entry needs any more.
    fn forget(&mut self, queue: &DeployQueue, now: Timestamp) {
        let open: Vec<&EntryReading> = self.open_readings(queue);
        let used: Vec<RunKey> = open
            .iter()
            .flat_map(|reading| &reading.runs)
            .map(|run| run.key.clone())
            .collect();
        let merges: Vec<(Repository, Timestamp)> = open
            .iter()
            .filter_map(|reading| Some((reading.repository.clone(), reading.merge()?.at)))
            .collect();
        for template in &mut self.templates {
            let is_used = self
                .runs
                .iter()
                .any(|run| template.is_of(run) && used.contains(&run.key));
            if is_used {
                template.note_use(now);
            }
        }
        self.templates
            .retain(|template| !template.is_forgotten(now));
        let entries = &self.entries;
        self.runs.retain(|run| {
            let may_come_to_belong = is_deploying_event(&run.event)
                && merges.iter().any(|(repository, merged_at)| {
                    *repository == run.key.repository && run.created_at >= *merged_at
                });
            may_come_to_belong || entries.values().any(|reading| reading.has_run(&run.key))
        });
        self.forget_marks(queue, now);
    }

    /// The readings of the entries that are not finished.
    fn open_readings(&self, queue: &DeployQueue) -> Vec<&EntryReading> {
        queue
            .entries()
            .iter()
            .filter(|entry| !entry.state.is_finished())
            .filter_map(|entry| self.entries.get(&entry.id))
            .collect()
    }

    fn run(&self, key: &RunKey) -> Option<&RunReading> {
        self.runs.iter().find(|run| run.key == *key)
    }

    fn run_mut(&mut self, key: &RunKey) -> Option<&mut RunReading> {
        self.runs.iter_mut().find(|run| run.key == *key)
    }

    /// The runs that belong to an entry, `None` for one that was not read yet.
    fn runs_of(&self, reading: &EntryReading) -> Vec<Option<&RunReading>> {
        reading
            .runs
            .iter()
            .map(|found| self.run(&found.key))
            .collect()
    }

    fn standing_of(&self, reading: &EntryReading, is_finished: bool) -> Option<DerivedStanding> {
        standing(reading, &self.runs_of(reading), is_finished)
    }

    /// What was read of the entry since it was requested last.
    fn reading_of(&self, entry: &Entry) -> Option<&EntryReading> {
        self.entries
            .get(&entry.id)
            .filter(|reading| is_same_round(reading, entry))
    }

    /// Whether the entry's pull request is known not to be open any more.
    #[must_use]
    pub fn has_left_review(&self, entry: &Entry) -> bool {
        self.reading_of(entry)
            .and_then(|reading| reading.pull.as_ref())
            .is_some_and(|pull| pull.state != PullState::Open)
    }

    /// The runs the entry's deployment stands still at, the first that was found first.
    #[must_use]
    pub fn stops_of(&self, entry: &Entry) -> Vec<Stop> {
        let Some(reading) = self.reading_of(entry) else {
            return Vec::new();
        };
        stops(reading, &self.runs_of(reading))
            .into_iter()
            .map(|(run, kind)| Stop {
                run: run.key.url(),
                attempt: run.attempt,
                kind,
            })
            .collect()
    }

    /// Whether the entry's deployment is done and no reading can take that back. It can be so some
    /// time after done is shown.
    #[must_use]
    pub fn is_settled(&self, entry: &Entry) -> bool {
        self.reading_of(entry).is_some_and(|reading| {
            self.standing_of(reading, false)
                .is_some_and(|standing| standing.kind == StandingKind::Done)
                && reading.is_settled(last_end(self.runs_of(reading).into_iter().flatten()))
        })
    }
}

/// Whether the reading was begun for the entry's last request.
fn is_same_round(reading: &EntryReading, entry: &Entry) -> bool {
    // The file has milliseconds only.
    reading.requested_at.as_millisecond() == entry.requested_at.as_millisecond()
}

fn take_found(reading: &mut EntryReading, found: Found, templates: &[RunTemplate], now: Timestamp) {
    if found.runs.iter().any(|run| !reading.has_run(&run.key)) {
        reading.grew_at = Some(now);
    }
    if reading.is_first.is_none() && !found.runs.is_empty() {
        let is_known = templates
            .iter()
            .any(|template| template.repository == reading.repository);
        reading.is_first = Some(!is_known);
    }
    reading.runs = found.runs;
    reading.questions = found.questions;
    reading.is_ambiguous = found.is_ambiguous;
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use super::test_support::{
        BUILD, DEPLOY, GitHub, ID, LATER, MERGE, OTHER_ID, OTHER_PULL, PULL, add, at, follow, job,
        pull, queue_of, run, set,
    };
    use super::*;

    fn succeeded_jobs(from: i64) -> Vec<JobFacts> {
        vec![
            job(
                1,
                "Build",
                "completed",
                Some("success"),
                Some(from),
                Some(from + 60),
            ),
            job(
                2,
                "Ship",
                "completed",
                Some("success"),
                Some(from + 61),
                Some(from + 90),
            ),
        ]
    }

    /// A merge whose build succeeded.
    fn deployed() -> GitHub {
        GitHub {
            pulls: vec![(42, pull(MERGE, 1))],
            runs: vec![run(3, BUILD, "push", MERGE, "completed", Some("success"))],
            jobs: vec![(3, succeeded_jobs(3))],
            ..GitHub::default()
        }
    }

    fn kind(readings: &DeployReadings, id: &str) -> Option<StandingKind> {
        let standing = readings.standing_of(readings.entries.get(id)?, false)?;
        Some(standing.kind)
    }

    #[test]
    fn a_read_that_tells_nothing_new_leaves_the_readings_the_same() {
        let queue = queue_of(PULL);
        let read = |readings: &mut DeployReadings, second, outcome, remaining| {
            let round = readings.begin_round(&queue, at(second));
            let reset = at(3600);
            let count = Some(Count { remaining, reset });
            readings.record(&round.reads[0].request, outcome, count, at(second));
            readings.settle(&queue, at(second));
        };
        let open = PullFacts {
            is_open: true,
            merged_at: None,
            ..pull(MERGE, 1)
        };
        let mut first = DeployReadings::default();
        let answered = Outcome::Answered(Answer::Pull(open));
        read(&mut first, 1, answered, 4000);
        assert!(!first.says_the_same_as(&DeployReadings::default()));

        for (outcome, remaining, is_same) in [
            (Outcome::Unchanged, 3999, true),
            (Outcome::Unchanged, 1999, false),
            (Outcome::Failed(Failure::Timeout), 4000, false),
            (Outcome::Answered(Answer::Pull(pull(MERGE, 1))), 3999, false),
        ] {
            let mut second = first.clone();
            read(&mut second, 61, outcome.clone(), remaining);
            assert_ne!(first, second);
            let told = second.says_the_same_as(&first);
            assert_eq!(told, is_same, "{outcome:?} {remaining}");
        }
    }

    #[test]
    fn a_deployment_that_ended_well_teaches_the_next_one() {
        let mut queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        follow(&mut readings, &queue, &deployed(), 5..=100);
        assert_eq!(kind(&readings, ID), Some(StandingKind::Deploying));
        assert!(readings.templates.is_empty(), "a new run may still appear");
        follow(&mut readings, &queue, &deployed(), 101..=200);
        assert_eq!(kind(&readings, ID), Some(StandingKind::Done));
        assert_eq!(readings.templates.len(), 1);
        assert_eq!(readings.entries[ID].is_first, Some(true), "it stays so");

        set(&mut queue, ID, RowState::Succeeded, 201);
        add(
            &mut queue,
            "https://github.com/example-org/shop/pull/43",
            202,
        );
        let mut github = deployed();
        github.pulls.push((43, pull(LATER, 210)));
        github
            .runs
            .push(run(212, BUILD, "push", LATER, "in_progress", None));
        follow(&mut readings, &queue, &github, 203..=280);
        let next = &readings.entries["deploy-example-org-shop-43"];
        assert_eq!(next.is_first, Some(false));
    }

    #[test]
    fn a_deployment_the_hub_ended_otherwise_teaches_nothing() {
        for state in [RowState::Failed, RowState::Cancelled] {
            let mut queue = queue_of(PULL);
            let mut readings = DeployReadings::default();
            follow(&mut readings, &queue, &deployed(), 5..=100);
            set(&mut queue, ID, state, 101);
            follow(&mut readings, &queue, &deployed(), 102..=300);
            assert!(readings.templates.is_empty(), "{state}");
        }
    }

    /// A pull request merged at second 310, in a repository whose last deployment was a build and the
    /// deploy run that build started.
    fn second_deployment() -> (DeployQueue, DeployReadings, GitHub, String) {
        let mut queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        let mut github = deployed();
        github.runs.push(run(
            65,
            DEPLOY,
            "workflow_run",
            MERGE,
            "completed",
            Some("success"),
        ));
        github.jobs.push((65, succeeded_jobs(65)));
        // The first time only the hub knows that it belongs.
        follow(&mut readings, &queue, &github, 5..=60);
        assert_eq!(readings.entries[ID].runs.len(), 1);
        super::test_support::hub_run(&mut queue, ID, 65);
        follow(&mut readings, &queue, &github, 61..=300);
        assert_eq!(readings.templates.len(), 2);
        set(&mut queue, ID, RowState::Succeeded, 301);

        let id = add(
            &mut queue,
            "https://github.com/example-org/shop/pull/43",
            302,
        );
        github.pulls.push((43, pull(LATER, 310)));
        // Another merge comes between, so that a deploy run can have a commit after the merge commit.
        github.contains.push((LATER.to_owned(), tip()));
        (queue, readings, github, id)
    }

    fn tip() -> String {
        "f".repeat(40)
    }

    /// The build of the second deployment, from second 312.
    fn build_until(end: Option<i64>) -> RunFacts {
        let (status, conclusion) = match end {
            Some(_) => ("completed", Some("success")),
            None => ("in_progress", None),
        };
        RunFacts {
            updated_at: end.map(at),
            ..run(312, BUILD, "push", LATER, status, conclusion)
        }
    }

    fn deploy_run(id: u64, commit: &str) -> RunFacts {
        run(id, DEPLOY, "workflow_run", commit, "in_progress", None)
    }

    fn found_runs(readings: &DeployReadings, id: &str) -> Vec<(u64, Option<AttachedBy>)> {
        readings.entries[id]
            .runs
            .iter()
            .map(|run| (run.key.id, run.attached_by))
            .collect()
    }

    /// Follows as [`follow`] does and returns the first second at which the entry was done.
    fn done_at(
        readings: &mut DeployReadings,
        queue: &DeployQueue,
        github: &GitHub,
        id: &str,
        mut seconds: RangeInclusive<i64>,
    ) -> Option<i64> {
        seconds.find(|&second| {
            follow(readings, queue, github, second..=second);
            kind(readings, id) == Some(StandingKind::Done)
        })
    }

    #[test]
    fn a_run_another_run_started_is_found_by_the_template_and_its_answers() {
        let (queue, mut readings, mut github, id) = second_deployment();
        github
            .runs
            .extend([build_until(Some(322)), deploy_run(380, &tip())]);
        follow(&mut readings, &queue, &github, 303..=500);
        assert_eq!(
            found_runs(&readings, &id),
            [
                (312, Some(AttachedBy::Commit)),
                (380, Some(AttachedBy::Guess))
            ]
        );
    }

    /// Has a build of three minutes end at second 500, which the read of second 543 tells, and a
    /// deploy run start at the second of its id.
    fn assert_waits_for_the_deploy_run(deploy: u64, commit: &str) {
        let (queue, mut readings, github, id) = second_deployment();
        let start = i64::try_from(deploy).unwrap();
        for (runs, seconds) in [
            (vec![build_until(None)], 303..=499),
            (vec![build_until(Some(500))], 500..=start - 1),
            (
                vec![build_until(Some(500)), deploy_run(deploy, commit)],
                start..=700,
            ),
        ] {
            let mut github = github.clone();
            github.runs.extend(runs);
            let done = done_at(&mut readings, &queue, &github, &id, seconds);
            assert_eq!(done, None);
        }
        assert_eq!(
            found_runs(&readings, &id),
            [
                (312, Some(AttachedBy::Commit)),
                (deploy, Some(AttachedBy::Guess))
            ]
        );
    }

    #[test]
    fn a_run_on_a_later_commit_is_waited_for_after_a_long_build() {
        assert_waits_for_the_deploy_run(502, &tip());
    }

    #[test]
    fn a_run_on_the_merge_commit_is_waited_for_after_a_long_build() {
        assert_waits_for_the_deploy_run(545, LATER);
    }

    #[test]
    fn a_comparison_without_an_answer_is_waited_for() {
        let (queue, mut readings, mut github, id) = second_deployment();
        github
            .runs
            .extend([build_until(Some(342)), deploy_run(344, &tip())]);
        github.refuses_comparisons = true;
        let done = done_at(&mut readings, &queue, &github, &id, 303..=520);
        assert_eq!(done, None, "the two minutes were over at second 462");
        github.refuses_comparisons = false;
        let done = done_at(&mut readings, &queue, &github, &id, 521..=600);
        assert_eq!(done, None);
        assert_eq!(
            found_runs(&readings, &id),
            [
                (312, Some(AttachedBy::Commit)),
                (344, Some(AttachedBy::Guess))
            ]
        );
    }

    #[test]
    fn a_comparison_that_is_never_answered_does_not_keep_it_from_done() {
        let (queue, mut readings, mut github, id) = second_deployment();
        github
            .runs
            .extend([build_until(Some(342)), deploy_run(344, &tip())]);
        github.refuses_comparisons = true;
        let done = done_at(&mut readings, &queue, &github, &id, 303..=900).unwrap();
        // Five minutes after the end of the build, with the next read of the runs.
        assert!((642..702).contains(&done), "{done}");
        assert_eq!(found_runs(&readings, &id).len(), 1);
        let asked = follow(&mut readings, &queue, &github, done + 1..=done + 200);
        assert_eq!(asked, []);
    }

    #[test]
    fn a_reading_ends_with_its_entry_and_begins_anew_with_a_new_request() {
        let mut queue = queue_of(PULL);
        add(&mut queue, OTHER_PULL, 0);
        let mut readings = DeployReadings::default();
        follow(&mut readings, &queue, &deployed(), 5..=30);
        assert_eq!(readings.entries.len(), 2);
        assert_eq!(readings.runs.len(), 1);

        set(&mut queue, ID, RowState::Cancelled, 31);
        readings.settle(&queue, at(31));
        assert_eq!(readings.runs.len(), 1, "a finished entry keeps its runs");
        super::test_support::request(&mut queue, PULL, 32);
        readings.settle(&queue, at(32));
        assert_eq!(readings.entries[ID].pull, None);
        assert_eq!(readings.runs, []);
        assert!(readings.entries.contains_key(OTHER_ID));

        readings.settle(&DeployQueue::default(), at(33));
        assert_eq!(
            readings,
            DeployReadings {
                starts: readings.starts.clone(),
                marks: readings.marks.clone(),
                ..DeployReadings::default()
            }
        );
    }

    #[test]
    fn settling_twice_changes_nothing_more() {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        follow(&mut readings, &queue, &deployed(), 5..=300);
        let settled = readings.clone();
        readings.settle(&queue, at(301));
        assert_eq!(readings.entries, settled.entries);
        assert_eq!(readings.templates, settled.templates);
        assert_eq!(readings.runs, settled.runs);
    }
}
