//! Where a deployment stands by what was read, beside what the hub says of it.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::facts::JobState;
use super::reading::{AttachedBy, EntryReading, JobReading, PullState, RunReading};
use crate::deploy_queue::EntryState;
use crate::deployments::{RowState, RunState};
use crate::time;

/// How long no new run may have appeared before a deployment is done.
const QUIET_FOR: SignedDuration = SignedDuration::from_mins(2);

/// How long it takes instead while it is not known whether a run that was found belongs. GitHub may
/// never say so.
const COMPARED_WITHIN: SignedDuration = SignedDuration::from_mins(5);

/// Two rounds of the slowest reads. The hub is given that long to say what GitHub already does.
const HUB_MAY_LAG: SignedDuration = SignedDuration::from_mins(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StandingKind {
    NotMerged,
    /// It is merged and no run is under way yet.
    Merged,
    Deploying,
    /// A person has to let a run go on.
    Gate,
    Failed,
    Done,
}

/// Why a run does not go on by itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopKind {
    Failed,
    /// It waits to be let into this environment.
    Gate(String),
}

/// Where a deployment stands by what was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DerivedStanding {
    pub kind: StandingKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub at: Option<Timestamp>,
}

impl DerivedStanding {
    const fn of(kind: StandingKind, at: Option<Timestamp>) -> Self {
        Self {
            kind,
            job: None,
            environment: None,
            at,
        }
    }

    fn at_job(kind: StandingKind, job: Option<&JobReading>, at: Option<Timestamp>) -> Self {
        Self {
            job: job.map(|job| job.name.clone()),
            ..Self::of(kind, at)
        }
    }
}

/// `runs` are those that belong to the entry, `None` for one that was not read yet. The answer is
/// `None` before anything is known.
pub(super) fn standing(
    reading: &EntryReading,
    runs: &[Option<&RunReading>],
    is_finished: bool,
) -> Option<DerivedStanding> {
    use StandingKind::{Deploying, Done, Merged, NotMerged};
    let is_pull = reading.number.is_some();
    if is_pull && reading.pull.as_ref()?.state != PullState::Merged {
        return Some(DerivedStanding::of(NotMerged, None));
    }
    let known: Vec<&RunReading> = runs.iter().copied().flatten().collect();
    if !is_pull && known.is_empty() {
        return None;
    }
    let counted = counted(reading, &known);
    if let Some(stopped) = failure(&counted)
        .or_else(|| gate(&counted))
        .or_else(|| progress(&counted))
    {
        return Some(stopped);
    }
    let has_open_place = counted.len() < known.len() && !is_replaced(reading, &known);
    if counted.is_empty() || has_open_place {
        let merged_at = reading.merge().map(|merge| merge.at);
        return Some(DerivedStanding::of(Merged, merged_at));
    }
    let end = last_end(counted);
    let is_quiet = !is_pull || is_finished || is_quiet(reading, end);
    if known.len() < runs.len() || !is_quiet {
        return Some(DerivedStanding::of(Deploying, None));
    }
    Some(DerivedStanding::of(Done, end))
}

/// The runs that decide the standing. One that never started is no failure while another can take its
/// place, which only that of a pull request has.
fn counted<'a>(reading: &EntryReading, known: &[&'a RunReading]) -> Vec<&'a RunReading> {
    let is_pull = reading.number.is_some();
    known
        .iter()
        .copied()
        .filter(|run| !(is_pull && run.never_started()))
        .collect()
}

pub(super) fn last_end<'a>(runs: impl IntoIterator<Item = &'a RunReading>) -> Option<Timestamp> {
    runs.into_iter().filter_map(|run| run.finished_at).max()
}

/// The runs a deployment stands still at, with why: each that failed, and each that waits at a gate
/// whose name was read.
pub(super) fn stops<'a>(
    reading: &EntryReading,
    runs: &[Option<&'a RunReading>],
) -> Vec<(&'a RunReading, StopKind)> {
    let known: Vec<&RunReading> = runs.iter().copied().flatten().collect();
    counted(reading, &known)
        .into_iter()
        .filter_map(|run| {
            let kind = if has_failed(run) {
                // Only its jobs tell whether a cancelled run had started.
                let is_known = run.state == RunState::Failed || run.jobs_are_final;
                is_known.then_some(StopKind::Failed)?
            } else if run.waits() {
                // More than one gate can wait. The next one follows once this one is passed.
                StopKind::Gate(run.gates.first()?.clone())
            } else {
                return None;
            };
            Some((run, kind))
        })
        .collect()
}

/// Whether the runs of the merge commit were read long enough after the last new one was found and
/// after the last one ended, as the end of a run can start another.
fn is_quiet(reading: &EntryReading, last_end: Option<Timestamp>) -> bool {
    let wait = if reading.questions.contains.is_empty() {
        QUIET_FOR
    } else {
        COMPARED_WITHIN
    };
    reading
        .looked_at
        .zip(reading.grew_at.max(last_end))
        .is_some_and(|(looked, since)| looked.duration_since(since) >= wait)
}

/// Whether each run that never started has a later one of its workflow that did, by which it was
/// replaced.
fn is_replaced(reading: &EntryReading, runs: &[&RunReading]) -> bool {
    runs.iter().filter(|run| run.never_started()).all(|run| {
        runs.iter().any(|other| {
            other.workflow == run.workflow
                && !other.never_started()
                && other.created_at >= run.created_at
                && reading.runs.iter().any(|found| {
                    found.key == other.key && found.attached_by != Some(AttachedBy::Guess)
                })
        })
    })
}

/// Whether the run failed, or was cancelled in the middle.
const fn has_failed(run: &RunReading) -> bool {
    matches!(run.state, RunState::Failed | RunState::Cancelled)
}

fn failure(runs: &[&RunReading]) -> Option<DerivedStanding> {
    let run = runs.iter().find(|run| has_failed(run))?;
    let job = [JobState::Failed, JobState::Cancelled]
        .into_iter()
        .find_map(|state| run.jobs.iter().find(|job| job.state == state));
    let at = job.and_then(|job| job.finished_at).or(run.finished_at);
    Some(DerivedStanding::at_job(StandingKind::Failed, job, at))
}

fn gate(runs: &[&RunReading]) -> Option<DerivedStanding> {
    let run = runs.iter().find(|run| run.waits())?;
    let job = run
        .jobs
        .iter()
        .find(|job| job.state == JobState::WaitingApproval);
    let environment = job
        .and_then(|job| job.environment.as_ref())
        .or_else(|| run.gates.first())
        .cloned();
    Some(DerivedStanding {
        environment,
        ..DerivedStanding::at_job(StandingKind::Gate, job, None)
    })
}

/// A run that has not ended, and of its jobs the one that began last.
fn progress(runs: &[&RunReading]) -> Option<DerivedStanding> {
    let mut open = runs.iter().filter(|run| !run.state.has_ended()).peekable();
    open.peek()?;
    let job = open
        .flat_map(|run| &run.jobs)
        .filter(|job| job.state == JobState::Running)
        .max_by_key(|job| job.started_at);
    let at = job.and_then(|job| job.started_at);
    Some(DerivedStanding::at_job(StandingKind::Deploying, job, at))
}

/// Which standing contradicts which state of the hub. An entry the hub finished is soon not read any
/// more, so what was still on its way at the last reading says nothing against it.
const fn contradicts(standing: StandingKind, hub: EntryState) -> bool {
    use StandingKind::{Deploying, Done, Failed, Gate, NotMerged};
    match hub {
        EntryState::Requested | EntryState::Taken(RowState::Queued | RowState::Merging) => {
            !matches!(standing, NotMerged)
        }
        EntryState::Taken(RowState::Deploying) => matches!(standing, NotMerged | Failed | Done),
        EntryState::Taken(RowState::NeedsYou | RowState::Cancelled) => matches!(standing, Done),
        EntryState::Taken(RowState::Succeeded) => matches!(standing, Failed),
        EntryState::Taken(RowState::Failed) => matches!(standing, Deploying | Gate | Done),
    }
}

/// Since when the two contradict each other, given since when they did before.
pub(super) fn differs_since(
    before: Option<Timestamp>,
    standing: Option<&DerivedStanding>,
    hub: EntryState,
    now: Timestamp,
) -> Option<Timestamp> {
    standing
        .filter(|standing| contradicts(standing.kind, hub))
        .map(|_| before.unwrap_or(now))
}

/// Whether the two contradict each other for more than two rounds.
pub(super) fn disagrees(
    since: Option<Timestamp>,
    standing: &DerivedStanding,
    hub: EntryState,
    now: Timestamp,
) -> bool {
    contradicts(standing.kind, hub)
        && since.is_some_and(|since| now.duration_since(since) > HUB_MAY_LAG)
}

#[cfg(test)]
mod tests {
    use super::super::facts::JobFacts;
    use super::super::reading::FoundRun;
    use super::super::test_support::{MERGE, at, job, merged, reading_of, repository, run};
    use super::*;

    fn reading() -> EntryReading {
        let mut reading = reading_of(42);
        reading.pull = Some(merged(MERGE, 1));
        reading.grew_at = Some(at(100));
        reading.looked_at = Some(at(220));
        reading
    }

    fn with_jobs(
        id: u64,
        status: &str,
        conclusion: Option<&str>,
        jobs: Vec<JobFacts>,
    ) -> RunReading {
        let mut run = RunReading::new(
            &repository(),
            run(id, 10, "push", MERGE, status, conclusion),
        );
        run.set_jobs(jobs);
        run
    }

    fn succeeded(id: u64) -> RunReading {
        with_jobs(id, "completed", Some("success"), vec![])
    }

    fn told(reading: &EntryReading, runs: &[RunReading]) -> DerivedStanding {
        let runs: Vec<_> = runs.iter().map(Some).collect();
        standing(reading, &runs, false).unwrap()
    }

    #[test]
    fn an_entry_that_is_not_merged_says_so_and_an_unread_one_nothing() {
        let mut reading = reading();
        for state in [PullState::Open, PullState::Closed] {
            let pull = reading.pull.as_mut().unwrap();
            (pull.state, pull.merge) = (state, None);
            assert_eq!(told(&reading, &[]).kind, StandingKind::NotMerged);
        }
        reading.pull = None;
        assert_eq!(standing(&reading, &[], false), None);
        reading.number = None;
        assert_eq!(standing(&reading, &[None], false), None);
    }

    #[test]
    fn the_runs_tell_where_it_stands() {
        let running = |id, name, from| job(id, name, "in_progress", None, Some(from), None);
        let built = job(1, "Build", "completed", Some("success"), Some(1), Some(5));
        let broken = job(2, "Tests", "completed", Some("failure"), Some(5), Some(9));
        let stopped = job(2, "Tests", "completed", Some("cancelled"), Some(5), Some(9));
        let waiting = job(3, "Ship", "waiting", None, None, None);
        let started = |jobs| with_jobs(1, "in_progress", None, jobs);
        let failed = with_jobs(2, "completed", Some("failure"), vec![broken.clone()]);
        for (runs, kind, job, second) in [
            (vec![], StandingKind::Merged, None, Some(1)),
            (
                vec![with_jobs(1, "queued", None, vec![])],
                StandingKind::Deploying,
                None,
                None,
            ),
            (
                vec![started(vec![
                    running(1, "Build", 5),
                    running(2, "Tests", 7),
                ])],
                StandingKind::Deploying,
                Some("Tests"),
                Some(7),
            ),
            (
                vec![started(vec![built.clone(), broken])],
                StandingKind::Deploying,
                None,
                None,
            ),
            (
                vec![started(vec![running(1, "Build", 5), waiting.clone()])],
                StandingKind::Gate,
                Some("Ship"),
                None,
            ),
            (
                vec![started(vec![waiting]), failed],
                StandingKind::Failed,
                Some("Tests"),
                Some(9),
            ),
            (
                vec![with_jobs(
                    1,
                    "completed",
                    Some("cancelled"),
                    vec![built, stopped],
                )],
                StandingKind::Failed,
                Some("Tests"),
                Some(9),
            ),
        ] {
            let told = told(&reading(), &runs);
            assert_eq!(told.kind, kind, "{runs:?}");
            assert_eq!(told.job.as_deref(), job);
            assert_eq!(told.at, second.map(at));
        }
    }

    #[test]
    fn a_gate_names_its_environment() {
        let mut run = with_jobs(
            1,
            "waiting",
            None,
            vec![job(3, "Ship", "waiting", None, None, None)],
        );
        run.set_gates(vec!["production".to_owned()]);
        let environment = told(&reading(), &[run]).environment;
        assert_eq!(environment.as_deref(), Some("production"));
    }

    #[test]
    fn it_is_done_when_every_run_succeeded_and_none_appeared_for_two_minutes() {
        let runs = [succeeded(1), succeeded(2)];
        assert_eq!(told(&reading(), &runs).kind, StandingKind::Done);
        assert_eq!(told(&reading(), &runs).at, runs[1].finished_at);

        let mut early = reading();
        early.looked_at = Some(at(219));
        assert_eq!(told(&early, &runs).kind, StandingKind::Deploying);
        let refs = [Some(&runs[0]), None];
        let unread = standing(&reading(), &refs, false).unwrap();
        assert_eq!(unread.kind, StandingKind::Deploying);

        early.number = None;
        let own = standing(&early, &[Some(&runs[0])], false).unwrap();
        assert_eq!(own.kind, StandingKind::Done, "nothing else is looked for");
    }

    #[test]
    fn a_run_that_never_started_waits_for_the_one_that_takes_its_place() {
        let never = with_jobs(1, "completed", Some("cancelled"), vec![]);
        let mut reading = reading();
        let runs = [never.clone(), succeeded(2)];
        reading.runs = vec![FoundRun {
            key: runs[1].key.clone(),
            attached_by: Some(AttachedBy::Replacement),
        }];
        assert_eq!(told(&reading, &runs[..1]).kind, StandingKind::Merged);
        assert_eq!(told(&reading, &runs).kind, StandingKind::Done);
        let mut unrelated = runs.clone();
        unrelated[1].workflow = 11;
        assert_eq!(told(&reading, &unrelated).kind, StandingKind::Merged);

        reading.number = None;
        assert_eq!(told(&reading, &runs[..1]).kind, StandingKind::Failed);
    }

    #[test]
    fn one_table_says_what_contradicts_what() {
        use StandingKind::{Deploying, Done, Failed, Gate, Merged, NotMerged};
        let taken = EntryState::Taken;
        let all = [NotMerged, Merged, Deploying, Gate, Failed, Done];
        for (hub, contradicting) in [
            (
                EntryState::Requested,
                &[Merged, Deploying, Gate, Failed, Done][..],
            ),
            (
                taken(RowState::Queued),
                &[Merged, Deploying, Gate, Failed, Done],
            ),
            (
                taken(RowState::Merging),
                &[Merged, Deploying, Gate, Failed, Done],
            ),
            (taken(RowState::Deploying), &[NotMerged, Failed, Done]),
            (taken(RowState::NeedsYou), &[Done]),
            (taken(RowState::Succeeded), &[Failed]),
            (taken(RowState::Failed), &[Deploying, Gate, Done]),
            (taken(RowState::Cancelled), &[Done]),
        ] {
            for kind in all {
                assert_eq!(
                    contradicts(kind, hub),
                    contradicting.contains(&kind),
                    "{kind:?} {hub:?}"
                );
            }
        }
    }

    #[test]
    fn they_disagree_after_more_than_two_rounds() {
        let hub = EntryState::Taken(RowState::Deploying);
        let done = DerivedStanding::of(StandingKind::Done, None);
        let since = differs_since(None, Some(&done), hub, at(0));
        assert_eq!(since, Some(at(0)));
        assert_eq!(differs_since(since, Some(&done), hub, at(50)), since);
        for (second, expected) in [(0, false), (120, false), (121, true)] {
            assert_eq!(disagrees(since, &done, hub, at(second)), expected);
        }
        let agreed = EntryState::Taken(RowState::Succeeded);
        assert_eq!(differs_since(since, Some(&done), agreed, at(121)), None);
        assert!(!disagrees(since, &done, agreed, at(121)));
    }
}
