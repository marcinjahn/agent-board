//! What the caller is told to read from GitHub, and how it hands over what came back.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::deployments::RunState;
use crate::time;

/// A repository. GitHub takes its owner and name in any letter case.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repository {
    pub owner: String,
    pub name: String,
}

impl PartialEq for Repository {
    fn eq(&self, other: &Self) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
    }
}

impl Eq for Repository {}

/// One address of GitHub. It has no text in it that GitHub returned: numbers and full commit ids
/// only, beside the repository of the queue's own entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub repository: Repository,
    pub read: Read,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Read {
    Pull {
        number: u64,
    },
    /// The runs whose head is a commit.
    Runs {
        commit: String,
    },
    Run {
        run: u64,
    },
    Jobs {
        run: u64,
    },
    /// The environments a run waits for.
    Gates {
        run: u64,
    },
    /// The environments a run was let into.
    PastGates {
        run: u64,
    },
    /// The runs of a workflow created since a merge.
    NextRuns {
        workflow: u64,
        #[serde(with = "time::millis")]
        since: Timestamp,
    },
    /// Whether the commit `head` contains `base`.
    Contains {
        base: String,
        head: String,
    },
}

/// What a read gave. Each kind of [`Read`] has the answer of its name; the runs of a commit and
/// those of a workflow are both `Runs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Pull(PullFacts),
    Runs(RunList),
    Run(RunFacts),
    Jobs(Vec<JobFacts>),
    Gates(Vec<String>),
    PastGates(Vec<String>),
    Contains(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunList {
    pub runs: Vec<RunFacts>,
    /// Whether GitHub has no more of them than these.
    pub is_whole: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Answered(Answer),
    /// GitHub said that nothing changed since the last answer.
    Unchanged,
    Failed(Failure),
}

/// Why a read gave nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The hourly limit is used up until its reset.
    Limit {
        until: Option<Timestamp>,
    },
    /// GitHub asks for fewer reads, for as long as it says if it does.
    Slowed {
        until: Option<Timestamp>,
    },
    Refused,
    Timeout,
    NoLogin,
    Failed,
}

/// How many reads GitHub still answers until a reset, as an answer's headers say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Count {
    pub remaining: u64,
    #[serde(with = "time::millis")]
    pub reset: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullFacts {
    pub is_open: bool,
    pub merged_at: Option<Timestamp>,
    /// GitHub names one before the merge as well, which is that of a trial.
    pub merge_commit: Option<String>,
    /// The branch it is merged into.
    pub base: String,
}

/// A workflow run in GitHub's own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFacts {
    pub id: u64,
    pub workflow: u64,
    /// The workflow's name.
    pub name: String,
    pub event: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub commit: String,
    pub branch: Option<String>,
    pub attempt: u64,
    pub created_at: Timestamp,
    pub started_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// A job of a run in GitHub's own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFacts {
    pub id: u64,
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub steps: Vec<StepFacts>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepFacts {
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
}

/// How far a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// The run template has it and GitHub does not list it yet.
    Expected,
    Queued,
    Running,
    WaitingApproval,
    Succeeded,
    Failed,
    Skipped,
    Cancelled,
}

impl JobState {
    #[must_use]
    pub const fn has_ended(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Skipped | Self::Cancelled
        )
    }
}

/// The state GitHub's two words stand for. A word that is not known never makes a job succeed: an
/// unknown end is a failure, and anything else is not over.
pub(super) fn job_state(status: &str, conclusion: Option<&str>) -> JobState {
    match (status, conclusion) {
        ("completed", Some("success" | "neutral")) => JobState::Succeeded,
        ("completed", Some("skipped")) => JobState::Skipped,
        ("completed", Some("cancelled")) => JobState::Cancelled,
        ("completed", Some(_)) => JobState::Failed,
        ("completed", None) | ("in_progress", _) => JobState::Running,
        ("waiting", _) => JobState::WaitingApproval,
        _ => JobState::Queued,
    }
}

/// The state of a run by the same words. One that was skipped had nothing to do, which is no
/// obstacle to the deployment.
pub(super) fn run_state(status: &str, conclusion: Option<&str>) -> RunState {
    match job_state(status, conclusion) {
        JobState::Expected | JobState::Queued => RunState::Queued,
        JobState::Running => RunState::Running,
        JobState::WaitingApproval => RunState::WaitingApproval,
        JobState::Succeeded | JobState::Skipped => RunState::Succeeded,
        JobState::Failed => RunState::Failed,
        JobState::Cancelled => RunState::Cancelled,
    }
}

/// Whether `text` is a commit id of full length. GitHub answers a shortened one with an empty list.
pub(super) fn is_full_commit(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_github_give_the_states() {
        use JobState as Job;
        use RunState as Run;
        for (status, conclusion, job, run) in [
            ("queued", None, Job::Queued, Run::Queued),
            ("requested", None, Job::Queued, Run::Queued),
            ("pending", None, Job::Queued, Run::Queued),
            ("in_progress", None, Job::Running, Run::Running),
            ("waiting", None, Job::WaitingApproval, Run::WaitingApproval),
            ("completed", Some("success"), Job::Succeeded, Run::Succeeded),
            ("completed", Some("neutral"), Job::Succeeded, Run::Succeeded),
            ("completed", Some("skipped"), Job::Skipped, Run::Succeeded),
            (
                "completed",
                Some("cancelled"),
                Job::Cancelled,
                Run::Cancelled,
            ),
            ("completed", Some("failure"), Job::Failed, Run::Failed),
            ("completed", Some("timed_out"), Job::Failed, Run::Failed),
            (
                "completed",
                Some("action_required"),
                Job::Failed,
                Run::Failed,
            ),
            ("completed", Some("new_word"), Job::Failed, Run::Failed),
            ("completed", None, Job::Running, Run::Running),
            ("new_word", None, Job::Queued, Run::Queued),
            ("new_word", Some("success"), Job::Queued, Run::Queued),
        ] {
            let told = (job_state(status, conclusion), run_state(status, conclusion));
            assert_eq!(told, (job, run), "{status} {conclusion:?}");
        }
    }

    #[test]
    fn only_a_commit_id_of_full_length_is_one() {
        assert!(is_full_commit(&"a1".repeat(20)));
        for text in ["", "a1b2c3d", &"A1".repeat(20), &"g1".repeat(20)] {
            assert!(!is_full_commit(text), "{text}");
        }
    }
}
