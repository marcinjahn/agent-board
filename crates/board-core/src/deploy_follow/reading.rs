//! What is kept of a queue entry and of a workflow run.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::facts::{
    JobFacts, JobState, PullFacts, Repository, RunFacts, is_full_commit, job_state, run_state,
};
use crate::deployments::RunState;
use crate::time;
use crate::workflow_run::WorkflowRun;

/// The address of a workflow run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RunKey {
    pub repository: Repository,
    pub id: u64,
}

impl RunKey {
    pub fn from_url(url: &str) -> Option<Self> {
        WorkflowRun::from_url(url).map(|run| Self {
            repository: Repository {
                owner: run.owner().to_owned(),
                name: run.repository().to_owned(),
            },
            id: run.id(),
        })
    }

    pub fn url(&self) -> String {
        let Repository { owner, name } = &self.repository;
        format!("https://github.com/{owner}/{name}/actions/runs/{}", self.id)
    }
}

/// How a run was found to belong to an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachedBy {
    /// It is a run of the merge commit.
    Commit,
    /// It took the place of a run that was cancelled before it started.
    Replacement,
    Hub,
    /// Its workflow was part of the last deployment and its commit contains the merge commit.
    Guess,
}

/// A run that belongs to an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct FoundRun {
    pub key: RunKey,
    /// Not there for the run an entry is itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_by: Option<AttachedBy>,
}

/// What GitHub has to be asked before it is known which runs belong.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Questions {
    /// The workflows whose next run is looked for.
    pub next_runs: Vec<u64>,
    /// The commits of which it is not known whether they contain the merge commit.
    pub contains: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Merged,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PullReading {
    pub state: PullState,
    /// The branch it is merged into.
    pub base: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<Merge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Merge {
    pub commit: String,
    #[serde(with = "time::millis")]
    pub at: Timestamp,
}

impl From<PullFacts> for PullReading {
    fn from(facts: PullFacts) -> Self {
        let merge = facts
            .merged_at
            .zip(facts.merge_commit.filter(|commit| is_full_commit(commit)))
            .map(|(at, commit)| Merge { commit, at });
        Self {
            state: match (facts.merged_at, facts.is_open) {
                (Some(_), _) => PullState::Merged,
                (None, true) => PullState::Open,
                (None, false) => PullState::Closed,
            },
            base: facts.base,
            merge,
        }
    }
}

/// What is known of one entry of the queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct EntryReading {
    pub repository: Repository,
    /// Not there for an entry that is a workflow run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    /// An entry that is requested anew is followed anew.
    #[serde(with = "time::millis")]
    pub requested_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<PullReading>,
    pub runs: Vec<FoundRun>,
    pub questions: Questions,
    /// Of each commit that was asked about, whether it contains the merge commit.
    pub contains: BTreeMap<String, bool>,
    /// When a run was last found that was not known before.
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub grew_at: Option<Timestamp>,
    /// When the runs of the merge commit were last read.
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub looked_at: Option<Timestamp>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub read_at: Option<Timestamp>,
    /// Since when its standing and the hub's state contradict each other.
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub differs_since: Option<Timestamp>,
    /// Whether the repository had no run template when the first run was found. It is not known
    /// before that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_first: Option<bool>,
    pub is_ambiguous: bool,
    /// Whether the templates were learned from it.
    pub has_taught: bool,
    /// The last answered look for the next run of each workflow. It is not kept over a restart: the
    /// looks are made again then.
    #[serde(skip)]
    pub looks: BTreeMap<u64, Look>,
}

/// A look for the next run of a workflow that GitHub answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    pub at: Timestamp,
    /// Whether it saw all of the runs there were.
    pub is_whole: bool,
}

impl EntryReading {
    /// The reading of something of which nothing was read yet.
    pub fn begin(repository: Repository, number: Option<u64>, requested_at: Timestamp) -> Self {
        Self {
            repository,
            number,
            requested_at,
            pull: None,
            runs: Vec::new(),
            questions: Questions::default(),
            contains: BTreeMap::new(),
            grew_at: None,
            looked_at: None,
            read_at: None,
            differs_since: None,
            is_first: None,
            is_ambiguous: false,
            has_taught: false,
            looks: BTreeMap::new(),
        }
    }

    pub fn is_of(&self, repository: &Repository, number: Option<u64>) -> bool {
        self.repository == *repository && self.number == number
    }

    pub fn merge(&self) -> Option<&Merge> {
        self.pull.as_ref()?.merge.as_ref()
    }

    /// Whether a commit contains the merge commit, if that is known.
    pub fn is_in(&self, commit: &str) -> Option<bool> {
        if self.merge().is_some_and(|merge| merge.commit == commit) {
            return Some(true);
        }
        self.contains.get(commit).copied()
    }

    /// The workflows whose next run is looked for and of which no look saw all runs after the last
    /// one ended.
    pub fn unanswered_looks(&self, last_end: Option<Timestamp>) -> impl Iterator<Item = u64> {
        self.questions.next_runs.iter().copied().filter(move |id| {
            !self
                .looks
                .get(id)
                .is_some_and(|look| look.is_whole && Some(look.at) >= last_end)
        })
    }

    /// Whether no reading can take back that the deployment is done, given when its last run ended.
    pub fn is_settled(&self, last_end: Option<Timestamp>) -> bool {
        !self.is_ambiguous
            && self.questions.contains.is_empty()
            && self.unanswered_looks(last_end).next().is_none()
    }

    pub fn has_run(&self, key: &RunKey) -> bool {
        self.runs.iter().any(|run| run.key == *key)
    }
}

/// What is known of one workflow run. It is kept once, as it can belong to several entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RunReading {
    pub key: RunKey,
    pub workflow: u64,
    pub name: String,
    pub event: String,
    pub commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub attempt: u64,
    pub state: RunState,
    #[serde(with = "time::millis")]
    pub created_at: Timestamp,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub started_at: Option<Timestamp>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub finished_at: Option<Timestamp>,
    pub jobs: Vec<JobReading>,
    /// Whether the jobs were read after the run ended, so that they do not change any more.
    pub jobs_are_final: bool,
    /// The environments it waits for.
    pub gates: Vec<String>,
    pub has_waited: bool,
    /// The environments it was let into, once they were asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub past_gates: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct JobReading {
    pub id: u64,
    pub name: String,
    pub state: JobState,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub started_at: Option<Timestamp>,
    #[serde(
        default,
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub finished_at: Option<Timestamp>,
    /// The step it stands at, or the one it failed at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Whether any of its steps ran.
    pub has_run: bool,
    pub has_waited: bool,
    /// The environment of the gate it waits or waited at, where that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
}

impl RunReading {
    pub fn new(repository: &Repository, facts: RunFacts) -> Self {
        let mut run = Self {
            key: RunKey {
                repository: repository.clone(),
                id: facts.id,
            },
            workflow: facts.workflow,
            name: String::new(),
            event: String::new(),
            commit: String::new(),
            branch: None,
            attempt: facts.attempt,
            state: RunState::Queued,
            created_at: facts.created_at,
            started_at: None,
            finished_at: None,
            jobs: Vec::new(),
            jobs_are_final: false,
            gates: Vec::new(),
            has_waited: false,
            past_gates: None,
        };
        run.update(facts);
        run
    }

    pub fn update(&mut self, facts: RunFacts) {
        let state = run_state(&facts.status, facts.conclusion.as_deref());
        let has_begun_anew =
            facts.attempt != self.attempt || (self.state.has_ended() && !state.has_ended());
        if has_begun_anew {
            self.jobs_are_final = false;
            self.finished_at = None;
            self.has_waited = false;
            self.past_gates = None;
        }
        self.name = facts.name;
        self.event = facts.event;
        self.commit = facts.commit;
        self.branch = facts.branch;
        self.attempt = facts.attempt;
        self.state = state;
        self.started_at = facts.started_at.filter(|_| state != RunState::Queued);
        if state.has_ended() {
            // GitHub has no time of the end, and that of the last change can move after it.
            self.finished_at = self.finished_at.or(facts.updated_at);
        }
        self.note_waiting();
    }

    pub fn set_jobs(&mut self, facts: Vec<JobFacts>) {
        self.jobs = facts
            .into_iter()
            .map(|facts| {
                let known = self.jobs.iter().find(|job| job.id == facts.id);
                JobReading::new(facts, known)
            })
            .collect();
        self.note_jobs_read();
        self.note_waiting();
        self.name_gates();
    }

    /// Notes that the jobs that are known are those GitHub has now.
    pub fn note_jobs_read(&mut self) {
        self.jobs_are_final =
            self.state.has_ended() && self.jobs.iter().all(|job| job.state.has_ended());
    }

    pub fn set_gates(&mut self, gates: Vec<String>) {
        self.gates = gates;
        self.name_gates();
    }

    /// Takes the environments it was let into. One that no job is known to have waited for is that
    /// of the only job whose gate has no name.
    pub fn set_past_gates(&mut self, gates: Vec<String>) {
        let unnamed: Vec<&String> = gates
            .iter()
            .filter(|gate| {
                !self
                    .jobs
                    .iter()
                    .any(|job| job.environment.as_ref() == Some(gate))
            })
            .collect();
        let mut jobs = self
            .jobs
            .iter_mut()
            .filter(|job| job.has_waited && job.environment.is_none());
        if let ([gate], Some(job), None) = (unnamed.as_slice(), jobs.next(), jobs.next()) {
            job.environment = Some((*gate).clone());
        }
        self.past_gates = Some(gates);
    }

    /// Gives the waiting jobs the environments the run waits for. GitHub does not say which job is
    /// whose, so with several of them only one that a job's name has in it is taken.
    fn name_gates(&mut self) {
        let gates = &self.gates;
        for job in &mut self.jobs {
            if job.state != JobState::WaitingApproval {
                continue;
            }
            let name = job.name.to_lowercase();
            job.environment = match gates.as_slice() {
                [only] => Some(only.clone()),
                several => several
                    .iter()
                    .find(|gate| name.contains(&gate.to_lowercase()))
                    .cloned(),
            };
        }
    }

    fn note_waiting(&mut self) {
        if self.waits() {
            self.has_waited = true;
        } else {
            self.gates.clear();
        }
    }

    pub fn waits(&self) -> bool {
        !self.state.has_ended()
            && (self.state == RunState::WaitingApproval
                || self
                    .jobs
                    .iter()
                    .any(|job| job.state == JobState::WaitingApproval))
    }

    /// Whether it ended well after a gate and was not asked yet which gates it passed.
    pub fn lacks_past_gates(&self) -> bool {
        self.state == RunState::Succeeded && self.has_waited && self.past_gates.is_none()
    }

    /// The state with what the jobs tell, which are read more often than the run.
    pub fn shown_state(&self) -> RunState {
        if self.waits() {
            RunState::WaitingApproval
        } else if self.state == RunState::Queued
            && self
                .jobs
                .iter()
                .any(|job| job.state == JobState::Running || job.state.has_ended())
        {
            RunState::Running
        } else {
            self.state
        }
    }

    /// Whether it was cancelled before any of its jobs ran.
    pub fn never_started(&self) -> bool {
        self.state == RunState::Cancelled
            && self.jobs_are_final
            && !self.jobs.iter().any(|job| job.has_run)
    }
}

impl JobReading {
    fn new(facts: JobFacts, known: Option<&Self>) -> Self {
        let state = job_state(&facts.status, facts.conclusion.as_deref());
        // GitHub gives a job that is still queued a time of its start.
        let started_at = facts
            .started_at
            .filter(|_| state == JobState::Running || state.has_ended());
        let has_run = matches!(
            state,
            JobState::Running | JobState::Succeeded | JobState::Failed
        ) || facts.steps.iter().any(|step| {
            step.status == "in_progress"
                || matches!(step.conclusion.as_deref(), Some("success" | "failure"))
        });
        let step = facts
            .steps
            .into_iter()
            .find(|step| match state {
                JobState::Running => step.status == "in_progress",
                JobState::Failed => step.conclusion.as_deref() == Some("failure"),
                _ => false,
            })
            .map(|step| step.name);
        Self {
            id: facts.id,
            name: facts.name,
            state,
            started_at,
            finished_at: facts.finished_at.filter(|_| state.has_ended()),
            step,
            has_run,
            has_waited: state == JobState::WaitingApproval
                || known.is_some_and(|job| job.has_waited),
            environment: known.and_then(|job| job.environment.clone()),
        }
    }

    /// How long it ran.
    pub fn seconds(&self) -> Option<i64> {
        let (start, end) = self.started_at.zip(self.finished_at)?;
        Some(end.duration_since(start).as_secs().max(0))
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{BUILD, MERGE, at, job, repository, run};
    use super::*;

    fn reading(status: &str, jobs: Vec<JobFacts>) -> RunReading {
        let facts = run(3, BUILD, "push", MERGE, status, None);
        let mut run = RunReading::new(&repository(), facts);
        run.set_jobs(jobs);
        run
    }

    #[test]
    fn a_job_has_a_start_only_when_it_started() {
        for (status, conclusion, started) in [
            ("queued", None, None),
            ("waiting", None, None),
            ("in_progress", None, Some(at(5))),
            ("completed", Some("success"), Some(at(5))),
        ] {
            let jobs = vec![job(1, "Build", status, conclusion, Some(5), Some(9))];
            let job = reading("in_progress", jobs).jobs.remove(0);
            assert_eq!(job.started_at, started, "{status}");
        }
    }

    #[test]
    fn a_run_is_shown_as_far_as_its_jobs_are() {
        for (status, job_status, shown) in [
            ("queued", "queued", RunState::Queued),
            ("queued", "in_progress", RunState::Running),
            ("in_progress", "queued", RunState::Running),
            ("in_progress", "waiting", RunState::WaitingApproval),
            ("waiting", "queued", RunState::WaitingApproval),
        ] {
            let jobs = vec![job(1, "Build", job_status, None, None, None)];
            let run = reading(status, jobs);
            assert_eq!(run.shown_state(), shown, "{status} {job_status}");
            assert_eq!(run.has_waited, shown == RunState::WaitingApproval);
        }
    }
}
