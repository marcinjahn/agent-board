//! The readings in the answer of the queue.

use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;

use super::facts::JobState;
use super::reading::{AttachedBy, EntryReading, FoundRun, JobReading, RunKey, RunReading};
use super::record::Why;
use super::standing::{DerivedStanding, StandingKind, disagrees};
use super::template::{RunTemplate, TemplateJob, estimated_end};
use super::{DeployReadings, PullState};
use crate::board::Fields;
use crate::deploy_queue::{DeploysAnswer, EntryState, EntryView};
use crate::deployment_wait::{Waiter, WaitingView};
use crate::pull_request::PullRequest;
use crate::time;

/// What the readings add to an entry beside its runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Followed {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<PullView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standing: Option<DerivedStanding>,
    /// Whether the standing contradicts the entry's state for more than a moment.
    #[serde(skip_serializing_if = "is_false")]
    pub disagrees: bool,
    /// When it should end.
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub eta: Option<Timestamp>,
    /// Whether nothing was known of the repository's deployments when it began.
    #[serde(skip_serializing_if = "is_false")]
    pub first_deployment: bool,
    /// Whether one of its runs may be another entry's.
    #[serde(skip_serializing_if = "is_false")]
    pub ambiguous: bool,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub read_at: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_read: Option<NotRead>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullView {
    pub state: PullState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_commit: Option<String>,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub merged_at: Option<Timestamp>,
}

/// Why there is no newer reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NotRead {
    pub why: Why,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub until: Option<Timestamp>,
}

/// A pull request that is waited for and followed without the queue holding it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowedPullView {
    pub url: String,
    pub owner: String,
    pub repo: String,
    pub number: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub waiting: Vec<WaitingView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<Value>,
    /// `None` while nothing was read of it.
    #[serde(flatten)]
    pub followed: Option<Followed>,
}

/// What the readings add to a run.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RunView<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    attached_by: Option<AttachedBy>,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    started_at: Option<Timestamp>,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    finished_at: Option<Timestamp>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    jobs: Vec<JobView<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JobView<'a> {
    name: &'a str,
    state: JobState,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    started_at: Option<Timestamp>,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    finished_at: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<&'a str>,
    /// That of the gate it waits at.
    #[serde(skip_serializing_if = "Option::is_none")]
    environment: Option<&'a str>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde hands over a reference"
)]
const fn is_false(is_so: &bool) -> bool {
    !*is_so
}

impl DeploysAnswer {
    /// The answer with what was read of its entries. Without a reading it is the same.
    #[must_use]
    pub fn with_readings(self, readings: &DeployReadings, now: Timestamp) -> Self {
        let entries = self
            .entries
            .into_iter()
            .map(|entry| entry.with_readings(readings, now))
            .collect();
        Self { entries, ..self }.stamped()
    }

    /// The answer with who waits for what: on the entries, and in a list of its own for the merged
    /// pull requests waited for until deployed that no entry is of. Without a wait it is the same.
    #[must_use]
    pub fn with_waiting(
        mut self,
        waiters: &[Waiter],
        readings: &DeployReadings,
        now: Timestamp,
    ) -> Self {
        let mut waiters: Vec<&Waiter> = waiters.iter().collect();
        waiters.sort_by(|a, b| (a.view.since, &a.view.sid).cmp(&(b.view.since, &b.view.sid)));
        for entry in &mut self.entries {
            entry.waiting = waiting_for(&waiters, &entry.url);
        }
        for waiter in &waiters {
            let url = waiter.pull.url();
            let is_listed = |known: &str| known.eq_ignore_ascii_case(&url);
            if !waiter.is_followed_outside_queue()
                || self.entries.iter().any(|entry| is_listed(&entry.url))
                || self.followed.iter().any(|known| is_listed(&known.url))
            {
                continue;
            }
            let title = waiters
                .iter()
                .filter(|other| is_listed(&other.pull.url()))
                .find_map(|other| other.pull_title.clone());
            let followed = readings.pull_view(&waiter.pull, waiting_for(&waiters, &url), now);
            self.followed.push(FollowedPullView { title, ..followed });
        }
        self.stamped()
    }
}

fn waiting_for(waiters: &[&Waiter], url: &str) -> Vec<WaitingView> {
    waiters
        .iter()
        .filter(|waiter| waiter.pull.url().eq_ignore_ascii_case(url))
        .map(|waiter| waiter.view.clone())
        .collect()
}

impl EntryView {
    /// The entry with what was read of it. Without a reading it is the same.
    #[must_use]
    pub fn with_readings(mut self, readings: &DeployReadings, now: Timestamp) -> Self {
        let Some(reading) = readings.entries.get(&self.id) else {
            return self;
        };
        let followed = readings.followed(reading, Some(self.state), now);
        if followed.read_at.is_none() && followed.not_read.is_none() {
            return self;
        }
        readings.add_runs(reading, &mut self.runs);
        self.followed = Some(followed);
        self
    }
}

/// Adds what was read to the run of the address, or the run if the hub did not write one. What the
/// hub wrote stays.
fn add_run(
    runs: &mut Vec<Value>,
    found: &FoundRun,
    run: &RunReading,
    template: Option<&RunTemplate>,
) {
    let Ok(Value::Object(read)) = serde_json::to_value(run_view(found, run, template)) else {
        return;
    };
    let known = runs
        .iter_mut()
        .filter_map(Value::as_object_mut)
        .find(|known| {
            known
                .get("url")
                .and_then(Value::as_str)
                .and_then(RunKey::from_url)
                .as_ref()
                == Some(&found.key)
        });
    if let Some(known) = known {
        known.extend(read);
    } else {
        let mut added = Fields::new();
        added.insert("url".to_owned(), found.key.url().into());
        added.insert("state".to_owned(), run.shown_state().as_str().into());
        added.extend(read);
        runs.push(Value::Object(added));
    }
}

fn run_view<'a>(
    found: &FoundRun,
    run: &'a RunReading,
    template: Option<&'a RunTemplate>,
) -> RunView<'a> {
    let url = found.key.url();
    let expected = template
        .into_iter()
        .flat_map(|template| template.expected(run))
        .map(expected_job);
    RunView {
        name: &run.name,
        attached_by: found.attached_by,
        started_at: run.started_at,
        finished_at: run.finished_at,
        jobs: run
            .jobs
            .iter()
            .map(|job| listed_job(job, &url))
            .chain(expected)
            .collect(),
    }
}

fn listed_job<'a>(job: &'a JobReading, run_url: &str) -> JobView<'a> {
    JobView {
        name: &job.name,
        state: job.state,
        url: Some(format!("{run_url}/job/{}", job.id)),
        started_at: job.started_at,
        finished_at: job.finished_at,
        step: job.step.as_deref(),
        environment: job
            .environment
            .as_deref()
            .filter(|_| job.state == JobState::WaitingApproval),
    }
}

fn expected_job(job: &TemplateJob) -> JobView<'_> {
    JobView {
        name: &job.name,
        state: JobState::Expected,
        url: None,
        started_at: None,
        finished_at: None,
        step: None,
        environment: None,
    }
}

impl DeployReadings {
    fn template_of(&self, run: &RunReading) -> Option<&RunTemplate> {
        self.templates.iter().find(|template| template.is_of(run))
    }

    fn add_runs(&self, reading: &EntryReading, runs: &mut Vec<Value>) {
        for found in &reading.runs {
            if let Some(run) = self.run(&found.key) {
                add_run(runs, found, run, self.template_of(run));
            }
        }
    }

    /// A pull request the queue does not hold, with what was read of it.
    fn pull_view(
        &self,
        pull: &PullRequest,
        waiting: Vec<WaitingView>,
        now: Timestamp,
    ) -> FollowedPullView {
        let mut view = FollowedPullView {
            url: pull.url(),
            owner: pull.owner().to_owned(),
            repo: pull.repository().to_owned(),
            number: pull.number(),
            title: None,
            waiting,
            runs: Vec::new(),
            followed: None,
        };
        let Some(reading) = self.reading_of_pull(pull) else {
            return view;
        };
        let followed = self.followed(reading, None, now);
        if followed.read_at.is_some() || followed.not_read.is_some() {
            self.add_runs(reading, &mut view.runs);
            view.followed = Some(followed);
        }
        view
    }

    /// `state` is that of the reading's entry, `None` for a pull request the queue does not hold.
    fn followed(
        &self,
        reading: &EntryReading,
        state: Option<EntryState>,
        now: Timestamp,
    ) -> Followed {
        let is_finished = state.is_some_and(EntryState::is_finished);
        // A finished entry is soon not read any more, so what was under way at its last reading
        // would seem to be so for ever.
        let standing = self.standing_of(reading, is_finished).filter(|standing| {
            !is_finished || matches!(standing.kind, StandingKind::Failed | StandingKind::Done)
        });
        let is_moving = !is_finished
            && standing
                .as_ref()
                .is_some_and(|standing| standing.kind == StandingKind::Deploying);
        Followed {
            pull: reading.pull.as_ref().map(|pull| PullView {
                state: pull.state,
                merge_commit: pull.merge.as_ref().map(|merge| merge.commit.clone()),
                merged_at: pull.merge.as_ref().map(|merge| merge.at),
            }),
            disagrees: standing
                .as_ref()
                .zip(state)
                .is_some_and(|(standing, state)| {
                    disagrees(reading.differs_since, standing, state, now)
                }),
            eta: reading
                .read_at
                .filter(|_| is_moving)
                .and_then(|read_at| self.eta(reading, read_at, now)),
            first_deployment: reading.is_first == Some(true),
            ambiguous: reading.is_ambiguous,
            read_at: reading.read_at,
            not_read: self
                .not_read(reading, now)
                .filter(|_| !is_finished && !is_done(standing.as_ref())),
            standing,
        }
    }

    fn eta(&self, reading: &EntryReading, read_at: Timestamp, now: Timestamp) -> Option<Timestamp> {
        let runs = self.runs_of(reading).into_iter().flatten();
        estimated_end(runs, &self.templates, read_at, now)
    }

    /// Why the entry has no newer reading: nothing is read at all, or a read of it failed.
    fn not_read(&self, reading: &EntryReading, now: Timestamp) -> Option<NotRead> {
        if let Some((why, until)) = self.stopped(now) {
            return Some(NotRead {
                why,
                until: Some(until),
            });
        }
        let failed = self
            .marks
            .iter()
            .filter(|mark| reading.is_about(&mark.request))
            .filter_map(|mark| Some((mark.at, mark.failure?)));
        let (_, why) = failed.max_by_key(|(at, _)| *at)?;
        Some(NotRead { why, until: None })
    }
}

fn is_done(standing: Option<&DerivedStanding>) -> bool {
    standing.is_some_and(|standing| standing.kind == StandingKind::Done)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::facts::{Count, Failure, JobFacts, Outcome, RunFacts, StepFacts};
    use super::super::test_support::{
        BUILD, DEPLOY, GitHub, ID, MERGE, PULL, RUN, answer, at, follow, hub_run, job, pull,
        queue_of, run, set, summary,
    };
    use super::*;
    use crate::deploy_queue::DeployQueue;
    use crate::deployments::RowState;
    use crate::time::format_millis;

    fn building(jobs: Vec<JobFacts>) -> GitHub {
        GitHub {
            pulls: vec![(42, pull(MERGE, 1))],
            runs: vec![run(3, BUILD, "push", MERGE, "in_progress", None)],
            jobs: vec![(3, jobs)],
            ..GitHub::default()
        }
    }

    fn followed(queue: &DeployQueue, readings: &DeployReadings, second: i64) -> Value {
        let answer = answer(queue, second).with_readings(readings, at(second));
        json!(answer)["entries"][0].clone()
    }

    fn time(second: i64) -> String {
        format_millis(at(second))
    }

    /// Readings that know a template: Build of 60 seconds and Ship of 30 after it.
    fn taught() -> DeployReadings {
        let mut readings = DeployReadings::default();
        let mut queue = queue_of("https://github.com/example-org/shop/pull/41");
        let past = GitHub {
            pulls: vec![(41, pull(MERGE, -999))],
            runs: vec![RunFacts {
                created_at: at(-998),
                started_at: Some(at(-998)),
                updated_at: Some(at(-890)),
                ..run(900, BUILD, "push", MERGE, "completed", Some("success"))
            }],
            jobs: vec![(
                900,
                vec![
                    job(
                        1,
                        "Build",
                        "completed",
                        Some("success"),
                        Some(-990),
                        Some(-930),
                    ),
                    job(
                        2,
                        "Ship",
                        "completed",
                        Some("success"),
                        Some(-929),
                        Some(-899),
                    ),
                ],
            )],
            ..GitHub::default()
        };
        follow(&mut readings, &queue, &past, -500..=-300);
        assert_eq!(readings.templates.len(), 1);
        let id = "deploy-example-org-shop-41";
        set(&mut queue, id, RowState::Succeeded, -299);
        readings.settle(&queue, at(-299));
        readings
    }

    #[test]
    fn an_entry_without_a_reading_has_the_bytes_it_had() {
        let queue = queue_of(PULL);
        let plain = answer(&queue, 10);
        let mut readings = DeployReadings::default();
        readings.settle(&queue, at(1));
        for readings in [DeployReadings::default(), readings] {
            let with = plain.clone().with_readings(&readings, at(10));
            assert_eq!(
                serde_json::to_string(&with).unwrap(),
                serde_json::to_string(&plain).unwrap()
            );
        }
        let entry = json!(plain)["entries"][0].clone();
        for member in [
            "pull",
            "standing",
            "disagrees",
            "readAt",
            "notRead",
            "followed",
        ] {
            assert_eq!(entry.get(member), None, "{member}");
        }
    }

    #[test]
    fn a_followed_entry_has_the_members_the_page_reads() {
        let mut queue = queue_of(PULL);
        hub_run(&mut queue, ID, 3);
        hub_run(&mut queue, ID, 77);
        let mut readings = taught();
        let running = JobFacts {
            steps: vec![
                StepFacts {
                    name: "Set up".to_owned(),
                    status: "completed".to_owned(),
                    conclusion: Some("success".to_owned()),
                },
                StepFacts {
                    name: "Compile".to_owned(),
                    status: "in_progress".to_owned(),
                    conclusion: None,
                },
            ],
            ..job(7, "Build", "in_progress", None, Some(5), None)
        };
        follow(&mut readings, &queue, &building(vec![running]), 5..=6);
        let entry = followed(&queue, &readings, 6);
        assert_eq!(
            entry["pull"],
            json!({"state": "merged", "mergeCommit": MERGE, "mergedAt": time(1)})
        );
        assert_eq!(
            entry["standing"],
            json!({"kind": "deploying", "job": "Build", "at": time(5)})
        );
        assert_eq!(entry["readAt"], json!(time(5)));
        let url = "https://github.com/example-org/shop/actions/runs/3";
        assert_eq!(
            entry["runs"][0],
            json!({
                "url": url,
                "label": "Told by the hub",
                "state": "queued",
                "name": "Workflow 10",
                "attachedBy": "commit",
                "startedAt": time(3),
                "jobs": [
                    {
                        "name": "Build",
                        "state": "running",
                        "url": format!("{url}/job/7"),
                        "startedAt": time(5),
                        "step": "Compile",
                    },
                    {"name": "Ship", "state": "expected"},
                ],
            })
        );
        assert_eq!(
            entry["runs"][1],
            json!({
                "url": "https://github.com/example-org/shop/actions/runs/77",
                "label": "Told by the hub",
                "state": "queued",
            }),
            "nobody could read it"
        );
        for member in ["disagrees", "firstDeployment", "ambiguous"] {
            assert_eq!(entry.get(member), None, "{member}");
        }
    }

    #[test]
    fn a_run_the_hub_does_not_know_is_added_and_told_as_the_first() {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        follow(&mut readings, &queue, &building(vec![]), 5..=6);
        let entry = followed(&queue, &readings, 6);
        assert_eq!(
            entry["runs"],
            json!([{
                "url": "https://github.com/example-org/shop/actions/runs/3",
                "state": "running",
                "name": "Workflow 10",
                "attachedBy": "commit",
                "startedAt": time(3),
            }])
        );
        assert_eq!(entry["firstDeployment"], json!(true));
        assert_eq!(entry.get("eta"), None);
    }

    #[test]
    fn a_waiting_job_names_its_environment_and_ends_the_estimate() {
        let queue = queue_of(PULL);
        let mut readings = taught();
        let build = job(7, "Build", "in_progress", None, Some(5), None);
        follow(&mut readings, &queue, &building(vec![build]), 5..=6);
        assert_eq!(followed(&queue, &readings, 6)["eta"], json!(time(95)));

        let waiting = GitHub {
            gates: vec!["production".to_owned()],
            ..building(vec![job(8, "Ship", "waiting", None, None, None)])
        };
        follow(&mut readings, &queue, &waiting, 7..=90);
        let entry = followed(&queue, &readings, 90);
        assert_eq!(entry.get("eta"), None);
        assert_eq!(
            entry["standing"],
            json!({"kind": "gate", "job": "Ship", "environment": "production"})
        );
        assert_eq!(entry["runs"][0]["state"], json!("waiting_approval"));
        assert_eq!(
            entry["runs"][0]["jobs"][0]["environment"],
            json!("production")
        );
    }

    #[test]
    fn nothing_the_hub_or_the_owner_decides_by_is_changed() {
        let mut queue = queue_of(PULL);
        set(&mut queue, ID, RowState::Deploying, 2);
        let mut readings = DeployReadings::default();
        let failed = GitHub {
            runs: vec![run(3, BUILD, "push", MERGE, "completed", Some("failure"))],
            ..building(vec![])
        };
        follow(&mut readings, &queue, &failed, 5..=300);
        let plain = json!(answer(&queue, 300))["entries"][0].clone();
        let entry = followed(&queue, &readings, 300);
        assert_eq!(entry["standing"]["kind"], json!("failed"));
        assert_eq!(entry["disagrees"], json!(true));
        for (member, value) in plain.as_object().unwrap() {
            if member != "runs" {
                assert_eq!(entry[member], *value, "{member}");
            }
        }
    }

    #[test]
    fn they_disagree_only_after_two_minutes_and_no_longer_than_they_do() {
        let mut queue = queue_of(PULL);
        set(&mut queue, ID, RowState::Merging, 2);
        let mut readings = DeployReadings::default();
        let disagrees = |readings: &DeployReadings, queue: &DeployQueue, second| {
            followed(queue, readings, second).get("disagrees").is_some()
        };
        follow(&mut readings, &queue, &building(vec![]), 5..=125);
        assert!(!disagrees(&readings, &queue, 125));
        assert!(disagrees(&readings, &queue, 126));
        set(&mut queue, ID, RowState::Deploying, 127);
        assert!(!disagrees(&readings, &queue, 127));
    }

    #[test]
    fn a_finished_entry_keeps_its_end_and_says_nothing_of_what_was_under_way() {
        for (status, conclusion, kind) in [
            ("in_progress", None, None),
            ("completed", Some("success"), Some("done")),
            ("completed", Some("failure"), Some("failed")),
        ] {
            let mut queue = queue_of(PULL);
            let mut readings = taught();
            let github = GitHub {
                runs: vec![run(3, BUILD, "push", MERGE, status, conclusion)],
                ..building(vec![])
            };
            follow(&mut readings, &queue, &github, 5..=30);
            set(&mut queue, ID, RowState::Succeeded, 31);
            readings.settle(&queue, at(31));
            let entry = followed(&queue, &readings, 32);
            let told = entry
                .get("standing")
                .map(|standing| standing["kind"].clone());
            assert_eq!(told, kind.map(|kind| json!(kind)));
            assert_eq!(entry.get("eta"), None);
            assert!(entry.get("readAt").is_some());
        }
    }

    #[test]
    fn a_failed_read_says_why_until_it_succeeds() {
        let queue = queue_of(PULL);
        for (failure, told) in [
            (
                Failure::Limit {
                    until: Some(at(900)),
                },
                json!({"why": "limit", "until": time(900)}),
            ),
            (
                Failure::Slowed {
                    until: Some(at(90)),
                },
                json!({"why": "slowed", "until": time(90)}),
            ),
            (Failure::Refused, json!({"why": "refused"})),
            (Failure::Timeout, json!({"why": "timeout"})),
            (Failure::NoLogin, json!({"why": "no_login"})),
            (Failure::Failed, json!({"why": "failed"})),
        ] {
            let mut readings = DeployReadings::default();
            let request = readings.begin_round(&queue, at(5)).reads.remove(0).request;
            readings.record(&request, Outcome::Failed(failure), None, at(5));
            readings.settle(&queue, at(5));
            let entry = followed(&queue, &readings, 6);
            assert_eq!(entry["notRead"], told);
            assert_eq!(entry.get("readAt"), None);

            follow(&mut readings, &queue, &building(vec![]), 900..=901);
            assert_eq!(followed(&queue, &readings, 901).get("notRead"), None);
        }
        let mut readings = DeployReadings::default();
        let request = readings.begin_round(&queue, at(5)).reads.remove(0).request;
        let low = Count {
            remaining: 499,
            reset: at(700),
        };
        readings.record(&request, Outcome::Failed(Failure::Failed), Some(low), at(5));
        assert_eq!(
            followed(&queue, &readings, 6)["notRead"],
            json!({"why": "limit", "until": time(700)})
        );
    }

    #[test]
    fn the_stamp_differs_with_the_reading_and_the_summary_has_the_same() {
        let queue = queue_of(PULL);
        let mut readings = DeployReadings::default();
        follow(&mut readings, &queue, &building(vec![]), 5..=6);
        let plain = answer(&queue, 6);
        let first = plain.clone().with_readings(&readings, at(6));
        assert_ne!(first.stamp, plain.stamp);
        assert_eq!(first, plain.clone().with_readings(&readings, at(6)));
        assert_eq!(summary(&queue, &first, 6).stamp, first.stamp);
        follow(&mut readings, &queue, &building(vec![]), 7..=70);
        assert_ne!(plain.with_readings(&readings, at(6)).stamp, first.stamp);
    }

    #[test]
    fn an_entry_that_is_a_run_shows_that_run() {
        let queue = queue_of(RUN);
        let mut readings = DeployReadings::default();
        let github = GitHub {
            runs: vec![
                run(
                    9001,
                    DEPLOY,
                    "workflow_dispatch",
                    MERGE,
                    "in_progress",
                    None,
                ),
                run(9002, BUILD, "push", MERGE, "in_progress", None),
            ],
            ..GitHub::default()
        };
        follow(&mut readings, &queue, &github, 9005..=9006);
        let entry = followed(&queue, &readings, 9006);
        assert_eq!(entry["runs"].as_array().unwrap().len(), 1);
        assert_eq!(entry["runs"][0]["url"], json!(RUN));
        assert_eq!(entry["runs"][0].get("attachedBy"), None);
        assert_eq!(entry["standing"]["kind"], json!("deploying"));
        assert_eq!(entry.get("pull"), None);
    }
}
