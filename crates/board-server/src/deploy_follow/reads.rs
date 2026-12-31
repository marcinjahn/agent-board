//! Makes a read that the rules of following ask for, and tells what came back in their words.

use board_core::deploy_follow::{
    Answer, Count, Failure, JobFacts, Outcome, PullFacts, Read, Request, RunFacts, RunList,
    StepFacts,
};
use board_core::task_changes::CommitId;
use jiff::Timestamp;

use crate::github::{
    Answered, Budget, Cause, Containment, Github, Job, Listed, Pull, RUNS_PAGE, Reply, Repository,
    Review, Run, Step, Tag, WaitingGate, WorkflowId,
};

/// GitHub's word for a gate that was passed.
const APPROVED: &str = "approved";

/// What one read gave.
#[derive(Debug)]
pub(super) struct Told {
    pub outcome: Outcome,
    pub count: Option<Count>,
    /// The tag of a new answer, by which GitHub can be asked for changes since then.
    pub tag: Option<Tag>,
    /// Why there is no answer.
    pub cause: Option<Cause>,
}

/// Makes the read. With the tag of the last answer GitHub may say that nothing changed. `clock`
/// tells when the answer came.
pub(super) async fn read(
    github: &Github,
    request: &Request,
    last: Option<&Tag>,
    clock: impl Fn() -> Timestamp,
) -> Told {
    ask(github, request, last, &clock)
        .await
        .unwrap_or_else(|| Told::failed(Cause::Refused, None, clock()))
}

/// `None` for an address that GitHub cannot have.
async fn ask(
    github: &Github,
    request: &Request,
    last: Option<&Tag>,
    clock: impl Fn() -> Timestamp,
) -> Option<Told> {
    let repository = Repository::new(&request.repository.owner, &request.repository.name)?;
    Some(match &request.read {
        Read::Pull { number } => {
            let pull = repository.pull_request(*number)?;
            Told::new(github.pull(&pull, last).await, clock(), pull_answer)
        }
        Read::Runs { commit } => {
            let commit = CommitId::from_text(commit)?;
            let reply = github.runs_of_commit(&repository, &commit, last).await;
            Told::new(reply, clock(), runs_answer)
        }
        Read::NextRuns { workflow, since } => {
            let workflow = WorkflowId(*workflow);
            let reply = github
                .runs_of_workflow(&repository, workflow, *since, last)
                .await;
            Told::new(reply, clock(), runs_answer)
        }
        Read::Run { run } => {
            let run = repository.run(*run)?;
            Told::new(github.run(&run, last).await, clock(), |run| {
                run_facts(run).map(Answer::Run)
            })
        }
        Read::Jobs { run } => {
            let run = repository.run(*run)?;
            Told::new(github.jobs(&run, last).await, clock(), jobs_answer)
        }
        Read::Gates { run } => {
            let run = repository.run(*run)?;
            let reply = github.waiting_gates(&run, last).await;
            Told::new(reply, clock(), gates_answer)
        }
        Read::PastGates { run } => {
            let run = repository.run(*run)?;
            Told::new(github.gate_reviews(&run).await, clock(), reviews_answer)
        }
        Read::Contains { base, head } => {
            let (base, head) = (CommitId::from_text(base)?, CommitId::from_text(head)?);
            let reply = github.contains(&repository, &head, &base).await;
            Told::new(reply, clock(), containment_answer)
        }
    })
}

impl Told {
    /// `answer` gives `None` for a value that cannot be used, which counts as a failed read.
    fn new<T>(reply: Reply<T>, now: Timestamp, answer: impl FnOnce(T) -> Option<Answer>) -> Self {
        let count = reply.budget.map(count);
        match reply.outcome {
            Ok(Answered::Fresh { value, tag }) => match answer(value) {
                Some(answer) => Self {
                    outcome: Outcome::Answered(answer),
                    count,
                    tag,
                    cause: None,
                },
                None => Self::failed(Cause::Failed, count, now),
            },
            Ok(Answered::Unchanged) => Self {
                outcome: Outcome::Unchanged,
                count,
                tag: None,
                cause: None,
            },
            Err(cause) => Self::failed(cause, count, now),
        }
    }

    fn failed(cause: Cause, count: Option<Count>, now: Timestamp) -> Self {
        Self {
            outcome: Outcome::Failed(failure(cause, now)),
            count,
            tag: None,
            cause: Some(cause),
        }
    }
}

fn failure(cause: Cause, now: Timestamp) -> Failure {
    match cause {
        Cause::Limit { until } => Failure::Limit { until },
        Cause::Slowed { wait } => Failure::Slowed {
            until: wait.and_then(|wait| now.checked_add(wait).ok()),
        },
        Cause::Refused => Failure::Refused,
        Cause::Timeout => Failure::Timeout,
        Cause::NoLogin => Failure::NoLogin,
        Cause::Failed => Failure::Failed,
    }
}

const fn count(budget: Budget) -> Count {
    Count {
        remaining: budget.remaining,
        reset: budget.resets_at,
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the makers of answers share one form"
)]
fn pull_answer(pull: Pull) -> Option<Answer> {
    let (merged_at, merge_commit) = pull
        .merge
        .map(|merge| (merge.at, merge.commit.as_str().to_owned()))
        .unzip();
    Some(Answer::Pull(PullFacts {
        is_open: pull.is_open,
        merged_at,
        merge_commit,
        base: pull.base_branch,
    }))
}

/// Without the runs that lack a commit or a time to tell by whose they are.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the makers of answers share one form"
)]
fn runs_answer(listed: Listed<Run>) -> Option<Answer> {
    let is_whole = is_whole_list(listed.items.len(), listed.total);
    let runs = listed.items.into_iter().filter_map(run_facts).collect();
    Some(Answer::Runs(RunList { runs, is_whole }))
}

/// A full page is not taken for all of them, whatever GitHub counts.
const fn is_whole_list(listed: usize, total: u64) -> bool {
    listed < RUNS_PAGE && total <= listed as u64
}

fn run_facts(run: Run) -> Option<RunFacts> {
    Some(RunFacts {
        id: run.address.id(),
        workflow: run.workflow.0,
        name: run.name,
        event: run.event,
        status: run.status,
        conclusion: run.conclusion,
        commit: run.head?.as_str().to_owned(),
        branch: run.head_branch,
        attempt: run.attempt,
        created_at: run.created_at?,
        started_at: run.started_at,
        updated_at: run.updated_at,
    })
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the makers of answers share one form"
)]
fn jobs_answer(jobs: Listed<Job>) -> Option<Answer> {
    let jobs = jobs.items.into_iter().map(|job| JobFacts {
        id: job.id,
        name: job.name,
        status: job.status,
        conclusion: job.conclusion,
        started_at: job.started_at,
        finished_at: job.finished_at,
        steps: job.steps.into_iter().map(step_facts).collect(),
    });
    Some(Answer::Jobs(jobs.collect()))
}

fn step_facts(step: Step) -> StepFacts {
    StepFacts {
        name: step.name,
        status: step.status,
        conclusion: step.conclusion,
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the makers of answers share one form"
)]
fn gates_answer(gates: Vec<WaitingGate>) -> Option<Answer> {
    let environments = gates.into_iter().map(|gate| gate.environment);
    Some(Answer::Gates(environments.collect()))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the makers of answers share one form"
)]
fn reviews_answer(reviews: Vec<Review>) -> Option<Answer> {
    let passed = reviews
        .into_iter()
        .filter(|review| review.state == APPROVED)
        .flat_map(|review| review.environments);
    Some(Answer::PastGates(passed.collect()))
}

const fn containment_answer(containment: Containment) -> Option<Answer> {
    match containment {
        Containment::Contained => Some(Answer::Contains(true)),
        Containment::NotContained => Some(Answer::Contains(false)),
        Containment::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::is_whole_list;

    #[test]
    fn a_full_page_of_runs_is_not_all_of_them() {
        assert!(is_whole_list(99, 99));
        assert!(!is_whole_list(100, 100));
        assert!(!is_whole_list(20, 21));
    }
}
