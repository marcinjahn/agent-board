//! Taking what a read gave.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::belonging::is_deploying_event;
use super::facts::{
    Answer, Count, Failure, Outcome, Read, Repository, Request, RunFacts, is_full_commit,
};
use super::reading::{EntryReading, Look, RunKey, RunReading};
use super::schedule::{MINUTE, later};
use super::{DeployReadings, PullState};
use crate::time;

/// After so many refusals in a row the wait does not get longer.
const LONGEST_WAIT_AFTER: u32 = 5;

/// Why there is no newer reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Too little of the hourly limit is left.
    Limit,
    /// GitHub asked for fewer reads.
    Slowed,
    Refused,
    Timeout,
    NoLogin,
    Failed,
}

/// The last read of an address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mark {
    pub request: Request,
    /// When it was started, or ended if it did.
    #[serde(with = "time::millis")]
    pub at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Why>,
}

/// A time in which nothing is read because GitHub asked for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pause {
    #[serde(with = "time::millis")]
    pub until: Timestamp,
    /// How many there were in a row.
    pub tries: u32,
}

impl DeployReadings {
    /// Takes what the read of `request` gave, and the count that came with it. A read somebody else
    /// made is taken as well, so that it is not made twice.
    pub fn record(
        &mut self,
        request: &Request,
        outcome: Outcome,
        count: Option<Count>,
        now: Timestamp,
    ) {
        if let Some(count) = count {
            self.note_count(count);
        }
        let failure = match outcome {
            Outcome::Answered(answer) => (!self.take(request, answer, now)).then_some(Why::Failed),
            Outcome::Unchanged => {
                self.starts.note_unchanged(request);
                (!self.take_unchanged(request, now)).then_some(Why::Failed)
            }
            Outcome::Failed(failure) => Some(self.note_failure(failure, now)),
        };
        self.mark(request, now).failure = failure;
        if failure.is_none() {
            self.note_success(request, now);
        }
    }

    pub(super) fn mark(&mut self, request: &Request, at: Timestamp) -> &mut Mark {
        let index = self
            .marks
            .iter()
            .position(|mark| mark.request == *request)
            .unwrap_or_else(|| {
                self.marks.push(Mark {
                    request: request.clone(),
                    at,
                    failure: None,
                });
                self.marks.len() - 1
            });
        let mark = &mut self.marks[index];
        mark.at = at;
        mark
    }

    /// Answers overtake each other, and within an hour the count only falls.
    pub(super) fn note_count(&mut self, count: Count) {
        let known = self
            .counts
            .iter_mut()
            .find(|known| known.reset == count.reset);
        if let Some(known) = known {
            known.remaining = known.remaining.min(count.remaining);
        } else {
            self.counts.push(count);
        }
    }

    fn note_success(&mut self, request: &Request, now: Timestamp) {
        // Another read that was under way when GitHub refused one does not end the pause.
        self.pause = self.pause.filter(|pause| pause.until > now);
        for reading in self.entries.values_mut() {
            if reading.is_about(request) {
                reading.read_at = Some(now);
            }
        }
    }

    fn note_failure(&mut self, failure: Failure, now: Timestamp) -> Why {
        match failure {
            Failure::Limit { until } => {
                self.note_count(Count {
                    remaining: 0,
                    reset: until.unwrap_or_else(|| later(now, MINUTE)),
                });
                Why::Limit
            }
            Failure::Slowed { until } => {
                self.pause_reads(until, now);
                Why::Slowed
            }
            Failure::Refused => Why::Refused,
            Failure::Timeout => Why::Timeout,
            Failure::NoLogin => Why::NoLogin,
            Failure::Failed => Why::Failed,
        }
    }

    /// Without a word on how long, the wait doubles each time.
    fn pause_reads(&mut self, until: Option<Timestamp>, now: Timestamp) {
        let running = self.pause.filter(|pause| pause.until > now);
        let tries = self.pause.map_or(0, |pause| pause.tries);
        let tries = if running.is_some() {
            tries
        } else {
            tries.saturating_add(1)
        };
        let until = until.unwrap_or_else(|| {
            let doubled = tries.saturating_sub(1).min(LONGEST_WAIT_AFTER);
            later(now, SignedDuration::from_mins(1 << doubled))
        });
        self.pause = Some(Pause {
            until: running.map_or(until, |running| running.until.max(until)),
            tries,
        });
    }

    /// Whether the answer is one to the request and somebody needed it.
    fn take(&mut self, request: &Request, answer: Answer, now: Timestamp) -> bool {
        let repository = &request.repository;
        let key = |id: u64| RunKey {
            repository: repository.clone(),
            id,
        };
        match (&request.read, answer) {
            (Read::Pull { .. }, Answer::Pull(facts)) => self.for_each_about(request, |reading| {
                reading.pull = Some(facts.clone().into());
            }),
            (Read::Runs { .. }, Answer::Runs(list)) => {
                self.take_runs(repository, list.runs);
                self.for_each_about(request, |reading| reading.looked_at = Some(now))
            }
            (Read::NextRuns { workflow, .. }, Answer::Runs(list)) => {
                self.take_runs(repository, list.runs);
                let look = Look {
                    at: now,
                    is_whole: list.is_whole,
                };
                self.for_each_about(request, |reading| {
                    reading.looks.insert(*workflow, look);
                });
                true
            }
            (Read::Run { run }, Answer::Run(facts)) if facts.id == *run => {
                is_full_commit(&facts.commit) && {
                    self.take_run(repository, facts);
                    true
                }
            }
            (Read::Jobs { run }, Answer::Jobs(jobs)) => self
                .run_mut(&key(*run))
                .map(|run| run.set_jobs(jobs))
                .is_some(),
            (Read::Gates { run }, Answer::Gates(gates)) => self
                .run_mut(&key(*run))
                .map(|run| run.set_gates(gates))
                .is_some(),
            (Read::PastGates { run }, Answer::PastGates(gates)) => self
                .run_mut(&key(*run))
                .map(|run| run.set_past_gates(gates))
                .is_some(),
            (Read::Contains { head, .. }, Answer::Contains(is_in)) => {
                self.for_each_about(request, |reading| {
                    reading.contains.insert(head.clone(), is_in);
                })
            }
            _ => false,
        }
    }

    /// Whether the last answer is still there for GitHub to say that it did not change.
    fn take_unchanged(&mut self, request: &Request, now: Timestamp) -> bool {
        if let Read::NextRuns { workflow, .. } = &request.read {
            return self.take_unchanged_look(request, *workflow, now);
        }
        if !self.has_answer(request) {
            return false;
        }
        match &request.read {
            Read::Runs { .. } => {
                self.for_each_about(request, |reading| reading.looked_at = Some(now))
            }
            Read::Jobs { run } => {
                let key = RunKey {
                    repository: request.repository.clone(),
                    id: *run,
                };
                self.run_mut(&key).map(RunReading::note_jobs_read).is_some()
            }
            _ => true,
        }
    }

    /// One look serves all entries merged at the same time. One of them can come to share it while
    /// it is under way, which is no failure: the next look is read whole.
    fn take_unchanged_look(&mut self, request: &Request, workflow: u64, now: Timestamp) -> bool {
        let mut is_seen = false;
        self.for_each_about(request, |reading| {
            if let Some(look) = reading.looks.get_mut(&workflow) {
                look.at = now;
                is_seen = true;
            }
        });
        is_seen
    }

    /// Whether what the last read gave is still known. An address that was read for an entry which
    /// began anew since then has to be read whole.
    pub(super) fn has_answer(&self, request: &Request) -> bool {
        let run = |id: u64| {
            self.run(&RunKey {
                repository: request.repository.clone(),
                id,
            })
        };
        let mut about = self
            .entries
            .values()
            .filter(|reading| reading.is_about(request))
            .peekable();
        let is_needed = about.peek().is_some();
        match &request.read {
            Read::Pull { .. } => is_needed && about.all(|reading| reading.pull.is_some()),
            Read::Runs { .. } => is_needed && about.all(|reading| reading.looked_at.is_some()),
            Read::NextRuns { workflow, .. } => {
                is_needed && about.all(|reading| reading.looks.contains_key(workflow))
            }
            Read::Run { run: id } => run(*id).is_some(),
            Read::Jobs { run: id } => run(*id).is_some_and(|run| !run.jobs.is_empty()),
            Read::Gates { run: id } => run(*id).is_some_and(|run| !run.gates.is_empty()),
            Read::PastGates { .. } | Read::Contains { .. } => false,
        }
    }

    fn for_each_about(
        &mut self,
        request: &Request,
        mut change: impl FnMut(&mut EntryReading),
    ) -> bool {
        let mut has_any = false;
        for reading in self.entries.values_mut() {
            if reading.is_about(request) {
                change(reading);
                has_any = true;
            }
        }
        has_any
    }

    /// Takes the runs of a list. One of an event that never deploys is only taken when it belongs
    /// to an entry already: a commit can carry a hundred of them.
    fn take_runs(&mut self, repository: &Repository, runs: Vec<RunFacts>) {
        for facts in runs {
            let key = RunKey {
                repository: repository.clone(),
                id: facts.id,
            };
            let is_wanted = is_deploying_event(&facts.event) || self.run(&key).is_some();
            if is_wanted && is_full_commit(&facts.commit) && key.is_sound() {
                self.take_run(repository, facts);
            }
        }
    }

    fn take_run(&mut self, repository: &Repository, facts: RunFacts) {
        let key = RunKey {
            repository: repository.clone(),
            id: facts.id,
        };
        if let Some(run) = self.run_mut(&key) {
            run.update(facts);
        } else {
            self.runs.push(RunReading::new(repository, facts));
        }
    }
}

impl EntryReading {
    /// Whether the read tells something of this entry.
    pub(super) fn is_about(&self, request: &Request) -> bool {
        let is_merge = |commit: &str| self.merge().is_some_and(|merge| merge.commit == commit);
        match &request.read {
            Read::Run { run }
            | Read::Jobs { run }
            | Read::Gates { run }
            | Read::PastGates { run } => self.has_run(&RunKey {
                repository: request.repository.clone(),
                id: *run,
            }),
            _ if self.repository != request.repository => false,
            Read::Pull { number } => self.number == Some(*number),
            Read::Runs { commit } => is_merge(commit),
            Read::Contains { base, .. } => is_merge(base),
            Read::NextRuns { since, .. } => {
                self.is_merged() && self.merge().is_some_and(|merge| merge.at == *since)
            }
        }
    }

    pub(super) fn is_merged(&self) -> bool {
        self.pull
            .as_ref()
            .is_some_and(|pull| pull.state == PullState::Merged)
    }
}

#[cfg(test)]
mod tests {
    use super::super::facts::PullFacts;
    use super::super::test_support::{
        BUILD, ID, LATER, MERGE, PULL, at, job, pull, queue_of, repository, run, runs_answer,
    };
    use super::*;

    fn asking(read: Read) -> Request {
        Request {
            repository: repository(),
            read,
        }
    }

    fn pull_read() -> Request {
        asking(Read::Pull { number: 42 })
    }

    fn runs_read() -> Request {
        asking(Read::Runs {
            commit: MERGE.to_owned(),
        })
    }

    /// Readings of the pull request, merged when there is a commit.
    fn readings(facts: PullFacts) -> DeployReadings {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        readings.settle(&queue, at(0));
        readings.record(
            &pull_read(),
            Outcome::Answered(Answer::Pull(facts)),
            None,
            at(1),
        );
        readings.settle(&queue, at(1));
        readings
    }

    #[test]
    fn a_merge_commit_counts_only_when_it_is_merged_and_whole() {
        let trial = PullFacts {
            merged_at: None,
            is_open: true,
            ..pull(MERGE, 1)
        };
        let closed = PullFacts {
            is_open: false,
            ..trial.clone()
        };
        for (facts, state, commit) in [
            (pull(MERGE, 1), PullState::Merged, Some(MERGE)),
            (pull("abc1234", 1), PullState::Merged, None),
            (trial, PullState::Open, None),
            (closed, PullState::Closed, None),
        ] {
            let readings = readings(facts);
            let reading = &readings.entries[ID];
            assert_eq!(reading.pull.as_ref().unwrap().state, state);
            assert_eq!(reading.merge().map(|merge| merge.commit.as_str()), commit);
            assert_eq!(reading.read_at, Some(at(1)));
        }
    }

    #[test]
    fn runs_that_can_never_belong_are_not_kept() {
        let mut readings = readings(pull(MERGE, 1));
        let runs = vec![
            run(3, BUILD, "push", MERGE, "in_progress", None),
            run(4, BUILD, "schedule", MERGE, "in_progress", None),
            run(5, BUILD, "release", MERGE, "in_progress", None),
            run(6, BUILD, "push", "abc1234", "in_progress", None),
        ];
        readings.record(
            &runs_read(),
            Outcome::Answered(runs_answer(runs)),
            None,
            at(4),
        );
        let kept: Vec<u64> = readings.runs.iter().map(|run| run.key.id).collect();
        assert_eq!(kept, [3, 5]);
        assert_eq!(readings.entries[ID].looked_at, Some(at(4)));
    }

    #[test]
    fn an_answer_that_does_not_fit_or_was_lost_counts_as_failed() {
        let jobs = asking(Read::Jobs { run: 9 });
        let own = asking(Read::Run { run: 9 });
        let other = run(8, BUILD, "push", MERGE, "queued", None);
        for (request, outcome) in [
            (pull_read(), Outcome::Answered(runs_answer(vec![]))),
            (jobs.clone(), Outcome::Answered(Answer::Jobs(vec![]))),
            (jobs, Outcome::Unchanged),
            (own, Outcome::Answered(Answer::Run(other))),
            (runs_read(), Outcome::Unchanged),
        ] {
            let mut readings = readings(pull(MERGE, 1));
            readings.record(&request, outcome, None, at(5));
            let mark = readings
                .marks
                .iter()
                .find(|mark| mark.request == request)
                .unwrap();
            assert_eq!(mark.failure, Some(Why::Failed), "{request:?}");
            assert_eq!(readings.entries[ID].read_at, Some(at(1)));
        }
    }

    #[test]
    fn an_entry_that_joins_a_look_under_way_does_not_fail_it() {
        let mut readings = readings(pull(MERGE, 1));
        let since = readings.entries[ID].merge().expect("merged").at;
        let look = asking(Read::NextRuns {
            workflow: BUILD,
            since,
        });
        readings.record(&look, Outcome::Answered(runs_answer(vec![])), None, at(5));
        let mut joined = readings.entries[ID].clone();
        joined.looks.clear();
        readings.entries.insert("joined".to_owned(), joined);

        readings.record(&look, Outcome::Unchanged, None, at(70));

        assert_eq!(readings.mark(&look, at(70)).failure, None);
        assert!(!readings.has_answer(&look), "read whole next time");
        assert_eq!(readings.entries[ID].looks[&BUILD].at, at(70));
    }

    #[test]
    fn an_unchanged_answer_is_a_reading() {
        let mut readings = readings(pull(MERGE, 1));
        let runs = vec![run(3, BUILD, "push", MERGE, "completed", Some("success"))];
        let done = job(1, "Build", "completed", Some("success"), Some(3), Some(9));
        let jobs = asking(Read::Jobs { run: 3 });
        readings.record(
            &runs_read(),
            Outcome::Answered(runs_answer(runs)),
            None,
            at(10),
        );
        readings.settle(&queue_of(PULL), at(10));
        readings.record(
            &jobs,
            Outcome::Answered(Answer::Jobs(vec![done])),
            None,
            at(11),
        );
        readings.runs[0].jobs_are_final = false;
        for (request, second) in [(&runs_read(), 70), (&jobs, 71)] {
            readings.record(request, Outcome::Unchanged, None, at(second));
            assert_eq!(readings.entries[ID].read_at, Some(at(second)));
        }
        assert_eq!(readings.entries[ID].looked_at, Some(at(70)));
        assert!(readings.runs[0].jobs_are_final);
    }

    #[test]
    fn a_run_that_was_started_again_forgets_its_end() {
        let mut readings = readings(pull(MERGE, 1));
        let ended = run(3, BUILD, "push", MERGE, "completed", Some("failure"));
        let again = RunFacts {
            attempt: 2,
            ..run(3, BUILD, "push", MERGE, "in_progress", None)
        };
        readings.take_run(&repository(), ended);
        readings.runs[0].set_jobs(vec![]);
        assert!(readings.runs[0].jobs_are_final);
        assert!(readings.runs[0].finished_at.is_some());
        readings.take_run(&repository(), again);
        assert!(!readings.runs[0].jobs_are_final);
        assert_eq!(readings.runs[0].finished_at, None);
    }

    #[test]
    fn past_gates_name_the_only_job_whose_gate_has_no_name() {
        let mut readings = readings(pull(MERGE, 1));
        readings.take_run(
            &repository(),
            run(3, BUILD, "push", LATER, "in_progress", None),
        );
        let run = &mut readings.runs[0];
        run.set_jobs(vec![
            job(1, "Ship staging", "waiting", None, None, None),
            job(2, "Release", "waiting", None, None, None),
        ]);
        run.set_gates(vec!["staging".to_owned(), "production".to_owned()]);
        let named = |run: &RunReading| -> Vec<Option<String>> {
            run.jobs.iter().map(|job| job.environment.clone()).collect()
        };
        assert_eq!(named(run), [Some("staging".to_owned()), None]);
        run.set_past_gates(vec!["staging".to_owned(), "production".to_owned()]);
        assert_eq!(
            named(run),
            [Some("staging".to_owned()), Some("production".to_owned())]
        );
    }
}
