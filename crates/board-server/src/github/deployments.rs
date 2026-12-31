//! What GitHub says of a deployment: the merge of its pull request, its workflow runs, their jobs
//! and the gates they wait at.
//!
//! Names and words come from GitHub and are only ever text to show or to compare. Addresses are
//! built from ids, never taken from an answer.

use board_core::pull_request::PullRequest;
use board_core::task_changes::CommitId;
use board_core::time::parse;
use board_core::workflow_run::WorkflowRun;
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::Github;
use super::call::{Call, Repository, Resource, WorkflowId};
use super::response::{Cause, Reply, Tag};

/// The most characters kept of a text from GitHub, more than it allows for a branch.
const MAX_TEXT_CHARS: usize = 255;

const IN_PROGRESS: &str = "in_progress";
const COMPLETED: &str = "completed";

/// A pull request with where its merge stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pull {
    pub is_open: bool,
    /// The branch it is merged into.
    pub base_branch: String,
    pub merge: Option<Merge>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    pub at: Timestamp,
    pub commit: CommitId,
}

/// A page of a list, which GitHub cuts off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed<T> {
    pub items: Vec<T>,
    /// How many there are, those left out included.
    pub total: u64,
}

/// A workflow run. `event`, `status` and `conclusion` are GitHub's words, which can be new ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub address: WorkflowRun,
    pub workflow: WorkflowId,
    /// The name of its workflow.
    pub name: String,
    pub event: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub head: Option<CommitId>,
    pub head_branch: Option<String>,
    pub attempt: u64,
    pub created_at: Option<Timestamp>,
    /// When the present attempt started.
    pub started_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// A job of a workflow run. `status` and `conclusion` are GitHub's words, which can be new ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub url: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub attempt: u64,
    /// Only of a job that has started: GitHub gives a queued one a start time as well.
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    /// In the order they run in; none before it has started.
    pub steps: Vec<Step>,
}

/// A step of a job. `status` and `conclusion` are GitHub's words, which can be new ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
}

/// A gate a run waits at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingGate {
    pub environment: String,
    /// Whether the user of `gh` may approve it.
    pub can_approve: bool,
    /// How long it holds a run by itself, 0 for one that waits for an approval alone.
    pub wait_minutes: u64,
    pub waiting_since: Option<Timestamp>,
}

/// What a reviewer said at the gates of a run. `state` is GitHub's word, `approved` for a gate
/// that was passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub state: String,
    pub environments: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Containment {
    Contained,
    NotContained,
    /// GitHub told it in a word that is not known here.
    Unknown,
}

impl Github {
    /// The pull request at `address`.
    pub async fn pull(&self, address: &PullRequest, last: Option<&Tag>) -> Reply<Pull> {
        let repository = Repository::of_pull_request(address);
        let resource = Resource::PullRequest(address.number());
        self.read(repository.as_ref(), resource, last, |_, answer| {
            PullAnswer::read(answer)
        })
        .await
    }

    /// The newest runs, at most 100, whose head is `commit`.
    pub async fn runs_of_commit(
        &self,
        repository: &Repository,
        commit: &CommitId,
        last: Option<&Tag>,
    ) -> Reply<Listed<Run>> {
        let resource = Resource::RunsOfCommit(commit);
        self.read(Some(repository), resource, last, RunsAnswer::read)
            .await
    }

    /// The newest runs of `workflow`, at most 100, that were created at `since` or later, on any
    /// branch.
    pub async fn runs_of_workflow(
        &self,
        repository: &Repository,
        workflow: WorkflowId,
        since: Timestamp,
        last: Option<&Tag>,
    ) -> Reply<Listed<Run>> {
        let resource = Resource::RunsOfWorkflow { workflow, since };
        self.read(Some(repository), resource, last, RunsAnswer::read)
            .await
    }

    /// The run at `address`.
    pub async fn run(&self, address: &WorkflowRun, last: Option<&Tag>) -> Reply<Run> {
        let repository = Repository::of_run(address);
        let resource = Resource::Run(address.id());
        self.read(repository.as_ref(), resource, last, RunAnswer::read)
            .await
    }

    /// The jobs, at most 100, of the present attempt of the run at `address`.
    pub async fn jobs(&self, address: &WorkflowRun, last: Option<&Tag>) -> Reply<Listed<Job>> {
        let repository = Repository::of_run(address);
        let resource = Resource::Jobs(address.id());
        self.read(repository.as_ref(), resource, last, |_, answer| {
            Some(JobsAnswer::read(answer, address))
        })
        .await
    }

    /// The gates the run at `address` waits at, none once it has ended.
    pub async fn waiting_gates(
        &self,
        address: &WorkflowRun,
        last: Option<&Tag>,
    ) -> Reply<Vec<WaitingGate>> {
        let repository = Repository::of_run(address);
        let resource = Resource::WaitingGates(address.id());
        self.read(
            repository.as_ref(),
            resource,
            last,
            |_, answer: Vec<GateAnswer>| Some(answer.into_iter().map(GateAnswer::read).collect()),
        )
        .await
    }

    /// What was said so far at the gates of the run at `address`.
    pub async fn gate_reviews(&self, address: &WorkflowRun) -> Reply<Vec<Review>> {
        let repository = Repository::of_run(address);
        let resource = Resource::PassedGates(address.id());
        self.read(
            repository.as_ref(),
            resource,
            None,
            |_, answer: Vec<ReviewAnswer>| {
                Some(answer.into_iter().map(ReviewAnswer::read).collect())
            },
        )
        .await
    }

    /// Whether `commit` is `head` or one of the commits before it.
    pub async fn contains(
        &self,
        repository: &Repository,
        head: &CommitId,
        commit: &CommitId,
    ) -> Reply<Containment> {
        let resource = Resource::Comparison { base: commit, head };
        self.read(Some(repository), resource, None, |_, answer| {
            Some(ComparisonAnswer::read(&answer))
        })
        .await
    }

    /// Reads `resource` and makes a value of its answer. A repository GitHub cannot have is not
    /// asked for.
    async fn read<A: DeserializeOwned, T>(
        &self,
        repository: Option<&Repository>,
        resource: Resource<'_>,
        last: Option<&Tag>,
        value: impl FnOnce(&Repository, A) -> Option<T>,
    ) -> Reply<T> {
        let Some(repository) = repository else {
            return Reply::not_read(Cause::Refused);
        };
        let call = Call::Rest {
            repository,
            resource,
            last,
        };
        let finished = self.ask(&call).await;
        Reply::new(finished, last.is_some(), |body| {
            value(repository, serde_json::from_slice(body).ok()?)
        })
    }
}

fn cut(text: String) -> String {
    match text.char_indices().nth(MAX_TEXT_CHARS) {
        Some((end, _)) => text[..end].to_owned(),
        None => text,
    }
}

fn time(text: Option<&String>) -> Option<Timestamp> {
    parse(text?).ok()
}

#[derive(Deserialize)]
struct PullAnswer {
    state: String,
    merged_at: Option<String>,
    merge_commit_sha: Option<String>,
    base: BaseAnswer,
}

#[derive(Deserialize)]
struct BaseAnswer {
    #[serde(rename = "ref")]
    branch: String,
}

impl PullAnswer {
    /// Before the merge GitHub names the commit of a trial one, so the commit counts only with a
    /// time of the merge.
    fn read(self) -> Option<Pull> {
        let merge = match &self.merged_at {
            Some(at) => Some(Merge {
                at: parse(at).ok()?,
                commit: CommitId::from_text(self.merge_commit_sha.as_deref()?)?,
            }),
            None => None,
        };
        Some(Pull {
            is_open: self.state == "open",
            base_branch: cut(self.base.branch),
            merge,
        })
    }
}

#[derive(Deserialize)]
struct RunsAnswer {
    total_count: u64,
    workflow_runs: Vec<RunAnswer>,
}

impl RunsAnswer {
    fn read(repository: &Repository, answer: Self) -> Option<Listed<Run>> {
        let runs = answer.workflow_runs.into_iter();
        Some(Listed {
            items: runs
                .map(|run| RunAnswer::read(repository, run))
                .collect::<Option<_>>()?,
            total: answer.total_count,
        })
    }
}

#[derive(Deserialize)]
struct RunAnswer {
    id: u64,
    workflow_id: u64,
    // GitHub names it as null for a run whose workflow has no name.
    name: Option<String>,
    event: String,
    status: Option<String>,
    conclusion: Option<String>,
    head_sha: Option<String>,
    head_branch: Option<String>,
    run_attempt: Option<u64>,
    created_at: Option<String>,
    run_started_at: Option<String>,
    updated_at: Option<String>,
}

impl RunAnswer {
    fn read(repository: &Repository, answer: Self) -> Option<Run> {
        Some(Run {
            address: repository.run(answer.id)?,
            workflow: WorkflowId(answer.workflow_id),
            name: cut(answer.name.unwrap_or_default()),
            event: cut(answer.event),
            status: cut(answer.status.unwrap_or_default()),
            conclusion: answer.conclusion.map(cut),
            head: answer.head_sha.as_deref().and_then(CommitId::from_text),
            head_branch: answer.head_branch.map(cut),
            attempt: answer.run_attempt.unwrap_or(1),
            created_at: time(answer.created_at.as_ref()),
            started_at: time(answer.run_started_at.as_ref()),
            updated_at: time(answer.updated_at.as_ref()),
        })
    }
}

#[derive(Deserialize)]
struct JobsAnswer {
    total_count: u64,
    jobs: Vec<JobAnswer>,
}

impl JobsAnswer {
    fn read(self, run: &WorkflowRun) -> Listed<Job> {
        Listed {
            items: self.jobs.into_iter().map(|job| job.read(run)).collect(),
            total: self.total_count,
        }
    }
}

#[derive(Deserialize)]
struct JobAnswer {
    id: u64,
    name: String,
    status: String,
    conclusion: Option<String>,
    run_attempt: Option<u64>,
    started_at: Option<String>,
    completed_at: Option<String>,
    steps: Option<Vec<StepAnswer>>,
}

#[derive(Deserialize)]
struct StepAnswer {
    name: String,
    status: String,
    conclusion: Option<String>,
}

impl JobAnswer {
    fn read(self, run: &WorkflowRun) -> Job {
        let has_started = matches!(self.status.as_str(), IN_PROGRESS | COMPLETED);
        Job {
            id: self.id,
            url: format!("{}/job/{}", run.url(), self.id),
            name: cut(self.name),
            conclusion: self.conclusion.map(cut),
            attempt: self.run_attempt.unwrap_or(1),
            started_at: time(self.started_at.as_ref()).filter(|_| has_started),
            finished_at: time(self.completed_at.as_ref()),
            steps: self
                .steps
                .into_iter()
                .flatten()
                .map(StepAnswer::read)
                .collect(),
            status: cut(self.status),
        }
    }
}

impl StepAnswer {
    fn read(self) -> Step {
        Step {
            name: cut(self.name),
            status: cut(self.status),
            conclusion: self.conclusion.map(cut),
        }
    }
}

#[derive(Deserialize)]
struct EnvironmentAnswer {
    name: String,
}

#[derive(Deserialize)]
struct GateAnswer {
    environment: EnvironmentAnswer,
    wait_timer: Option<u64>,
    wait_timer_started_at: Option<String>,
    #[serde(default)]
    current_user_can_approve: bool,
}

impl GateAnswer {
    fn read(self) -> WaitingGate {
        WaitingGate {
            environment: cut(self.environment.name),
            can_approve: self.current_user_can_approve,
            wait_minutes: self.wait_timer.unwrap_or(0),
            waiting_since: time(self.wait_timer_started_at.as_ref()),
        }
    }
}

#[derive(Deserialize)]
struct ReviewAnswer {
    state: String,
    environments: Vec<EnvironmentAnswer>,
}

impl ReviewAnswer {
    fn read(self) -> Review {
        let environments = self.environments.into_iter();
        Review {
            state: cut(self.state),
            environments: environments.map(|own| cut(own.name)).collect(),
        }
    }
}

#[derive(Deserialize)]
struct ComparisonAnswer {
    status: String,
}

impl ComparisonAnswer {
    fn read(&self) -> Containment {
        match self.status.as_str() {
            "ahead" | "identical" => Containment::Contained,
            "behind" | "diverged" => Containment::NotContained,
            _ => Containment::Unknown,
        }
    }
}
