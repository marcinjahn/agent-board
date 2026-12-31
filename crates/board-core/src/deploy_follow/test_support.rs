use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use jiff::Timestamp;

use super::DeployReadings;
use super::facts::{Answer, JobFacts, Outcome, PullFacts, Read, Repository, Request, RunFacts};
use super::reading::{EntryReading, PullReading};
use crate::deploy_queue::{
    DeployQueue, DeployRequest, DeploysAnswer, DeploysSummary, Facts, HubFacts,
};
use crate::deployments::{RowState, RunReport, RunState};

pub(super) const PULL: &str = "https://github.com/example-org/shop/pull/42";
pub(super) const OTHER_PULL: &str = "https://github.com/example-org/depot/pull/7";
pub(super) const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";
pub(super) const ID: &str = "deploy-example-org-shop-42";
pub(super) const OTHER_ID: &str = "deploy-example-org-depot-7";

pub(super) const MERGE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub(super) const LATER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
pub(super) const OTHER: &str = "cccccccccccccccccccccccccccccccccccccccc";

pub(super) const BUILD: u64 = 10;
pub(super) const DEPLOY: u64 = 20;

pub(super) fn at(second: i64) -> Timestamp {
    Timestamp::new(1_900_000_000 + second, 0).unwrap()
}

pub(super) fn repository() -> Repository {
    Repository {
        owner: "example-org".to_owned(),
        name: "shop".to_owned(),
    }
}

/// A run that was created at the second of its id and changed last ten seconds after.
pub(super) fn run(
    id: u64,
    workflow: u64,
    event: &str,
    commit: &str,
    status: &str,
    conclusion: Option<&str>,
) -> RunFacts {
    let created = i64::try_from(id).unwrap();
    RunFacts {
        id,
        workflow,
        name: format!("Workflow {workflow}"),
        event: event.to_owned(),
        status: status.to_owned(),
        conclusion: conclusion.map(str::to_owned),
        commit: commit.to_owned(),
        branch: Some("main".to_owned()),
        attempt: 1,
        created_at: at(created),
        started_at: Some(at(created)),
        updated_at: Some(at(created + 10)),
    }
}

pub(super) fn job(
    id: u64,
    name: &str,
    status: &str,
    conclusion: Option<&str>,
    started: Option<i64>,
    finished: Option<i64>,
) -> JobFacts {
    JobFacts {
        id,
        name: name.to_owned(),
        status: status.to_owned(),
        conclusion: conclusion.map(str::to_owned),
        started_at: started.map(at),
        finished_at: finished.map(at),
        steps: Vec::new(),
    }
}

/// A pull request that was merged at the second.
pub(super) fn pull(commit: &str, second: i64) -> PullFacts {
    PullFacts {
        is_open: false,
        merged_at: Some(at(second)),
        merge_commit: Some(commit.to_owned()),
        base: "main".to_owned(),
    }
}

pub(super) fn merged(commit: &str, second: i64) -> PullReading {
    pull(commit, second).into()
}

/// The reading of a pull request that was not read yet.
pub(super) fn reading_of(number: u64) -> EntryReading {
    let url = format!("https://github.com/example-org/shop/pull/{number}");
    EntryReading::new(&queue_of(&url).entries()[0])
}

pub(super) fn queue_of(url: &str) -> DeployQueue {
    let mut queue = DeployQueue::default();
    add(&mut queue, url, 0);
    queue
}

/// Adds an entry as the hub does and returns its id.
pub(super) fn add(queue: &mut DeployQueue, url: &str, second: i64) -> String {
    queue.add(url, None, at(second)).unwrap().value.id
}

pub(super) fn request(queue: &mut DeployQueue, url: &str, second: i64) {
    let request = DeployRequest {
        url: Some(url),
        ..DeployRequest::default()
    };
    assert!(
        queue
            .request(&request, &owners(), at(second))
            .unwrap()
            .changed
    );
}

pub(super) fn set(queue: &mut DeployQueue, id: &str, state: RowState, second: i64) {
    assert!(
        queue
            .set_state(id, state, None, at(second))
            .unwrap()
            .changed
    );
}

/// Has the hub report a run of the shop.
pub(super) fn hub_run(queue: &mut DeployQueue, id: &str, run: u64) {
    let url = format!("https://github.com/example-org/shop/actions/runs/{run}");
    let report = RunReport {
        url: &url,
        state: RunState::Queued,
        label: Some("Told by the hub"),
        stage: None,
    };
    assert!(queue.report_run(id, &report, at(0)).unwrap().changed);
}

fn owners() -> BTreeSet<String> {
    BTreeSet::from(["example-org".to_owned()])
}

pub(super) fn answer(queue: &DeployQueue, second: i64) -> DeploysAnswer {
    queue.answer(&facts(&owners(), second))
}

pub(super) fn summary(queue: &DeployQueue, answer: &DeploysAnswer, second: i64) -> DeploysSummary {
    queue.summary_of(answer, &facts(&owners(), second)).unwrap()
}

fn facts(owners: &BTreeSet<String>, second: i64) -> Facts<'_> {
    Facts {
        hub: HubFacts::default(),
        owners,
        offers: &[],
        open_questions: &[],
        now: at(second),
    }
}

/// What GitHub knows of the shop. Everything else is refused.
#[derive(Clone, Default)]
pub(super) struct GitHub {
    pub pulls: Vec<(u64, PullFacts)>,
    pub runs: Vec<RunFacts>,
    pub jobs: Vec<(u64, Vec<JobFacts>)>,
    pub gates: Vec<String>,
    /// The pairs of commits of which the second contains the first.
    pub contains: Vec<(String, String)>,
    pub refuses_comparisons: bool,
}

impl GitHub {
    fn outcome(&self, request: &Request) -> Outcome {
        use super::facts::Failure;
        if request.repository != repository() {
            return Outcome::Failed(Failure::Refused);
        }
        self.answer(&request.read)
            .map_or(Outcome::Failed(Failure::Refused), Outcome::Answered)
    }

    fn answer(&self, read: &Read) -> Option<Answer> {
        let runs = |is_asked: &dyn Fn(&RunFacts) -> bool| {
            self.runs
                .iter()
                .filter(|run| is_asked(run))
                .cloned()
                .collect()
        };
        Some(match read {
            Read::Pull { number } => {
                let (_, pull) = self.pulls.iter().find(|(known, _)| known == number)?;
                Answer::Pull(pull.clone())
            }
            Read::Runs { commit } => Answer::Runs(runs(&|run| run.commit == *commit)),
            Read::Run { run } => {
                Answer::Run(self.runs.iter().find(|known| known.id == *run)?.clone())
            }
            Read::Jobs { run } => {
                let jobs = self.jobs.iter().find(|(known, _)| known == run);
                Answer::Jobs(jobs.map_or_default(|(_, jobs)| jobs.clone()))
            }
            Read::Gates { .. } => Answer::Gates(self.gates.clone()),
            Read::PastGates { .. } => Answer::PastGates(self.gates.clone()),
            Read::NextRuns { workflow, since } => Answer::Runs(runs(&|run| {
                run.workflow == *workflow && run.created_at >= *since
            })),
            Read::Contains { .. } if self.refuses_comparisons => return None,
            Read::Contains { base, head } => {
                Answer::Contains(self.contains.contains(&(base.clone(), head.clone())))
            }
        })
    }
}

/// Follows the queue as the server does, with a round each second, and returns what was asked.
pub(super) fn follow(
    readings: &mut DeployReadings,
    queue: &DeployQueue,
    github: &GitHub,
    seconds: RangeInclusive<i64>,
) -> Vec<Request> {
    let mut asked = Vec::new();
    for second in seconds {
        loop {
            let round = readings.begin_round(queue, at(second));
            if round.reads.is_empty() {
                break;
            }
            for read in round.reads {
                let outcome = github.outcome(&read.request);
                readings.record(&read.request, outcome, None, at(second));
                asked.push(read.request);
            }
        }
        readings.settle(queue, at(second));
    }
    asked
}
