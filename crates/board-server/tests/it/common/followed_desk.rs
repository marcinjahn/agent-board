//! A board that follows its deploy queue on a stand-in GitHub, by a clock a test advances.

use std::time::Duration;

use board_core::time::format_millis;
use board_server::test_support::WallClockByHand;
use board_server::{GithubSettings, PullRequestRefreshSettings};
use jiff::{Timestamp, TimestampRound, Unit};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::deploy_hub::{DeployHub, HubDesk, done, mark_of};
use super::github::{Gh, until};
use super::{capture_logs, logged};

const PATIENCE: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(10);

/// Longer than the slowest pace of the reads.
const A_ROUND: Duration = Duration::from_secs(61);
/// More than it takes until the runs that succeeded count as done.
const LOOKS: usize = 6;

const REPOSITORY: &str = "repos/example-org/shop";

/// Where the readings are stored below the state directory.
pub const READINGS_FILE: &str = "private/deploy-readings.json";

pub struct FollowedDesk {
    pub desk: HubDesk,
    pub gh: Gh,
    clock: WallClockByHand,
    /// The second 0 of the times on this GitHub.
    began: Timestamp,
    background: Option<JoinHandle<()>>,
    /// How many more reads there were than the log tells of when the server started: those a stop
    /// cut off, less the calls of the desks before this one.
    untold: isize,
}

fn untold(gh: &Gh) -> isize {
    gh.reads().len().cast_signed() - told_calls().cast_signed()
}

/// How many calls the rounds logged so far.
fn told_calls() -> usize {
    logged()
        .split_whitespace()
        .filter_map(|word| word.strip_prefix("calls=")?.parse::<usize>().ok())
        .sum()
}

impl FollowedDesk {
    pub fn new() -> Self {
        Self::with_github(|_| {})
    }

    pub fn with_github(adjust: impl FnOnce(&mut GithubSettings)) -> Self {
        Self::over(PullRequestRefreshSettings::default().pause, adjust)
    }

    /// One whose board asks `gh` about the state of pull requests again and again.
    pub fn refreshing_often() -> Self {
        Self::over(POLL, |_| {})
    }

    fn over(pause: Duration, adjust: impl FnOnce(&mut GithubSettings)) -> Self {
        capture_logs();
        let gh = Gh::new();
        let clock = WallClockByHand::new();
        let mut settings = gh.settings();
        adjust(&mut settings);
        let whole_seconds = TimestampRound::new()
            .smallest(Unit::Second)
            .mode(jiff::RoundMode::Trunc);
        Self {
            desk: HubDesk::following(settings, &clock, pause),
            began: clock.now().round(whole_seconds).expect("a time"),
            untold: untold(&gh),
            gh,
            clock,
            background: None,
        }
    }

    /// Starts to follow.
    pub fn start(&mut self) {
        self.background = self.desk.board.app.spawn_background();
    }

    /// Stops the background tasks of the server between two rounds and waits for their end.
    pub async fn stop(&mut self) {
        self.until_taken_in().await;
        self.desk.board.app.shutdown().cancel();
        if let Some(background) = self.background.take() {
            background.await.expect("tasks that ended well");
        }
    }

    /// The same desk with a server that was started anew and does not follow yet.
    pub async fn restarted(mut self) -> Self {
        self.stop().await;
        let desk = self.desk.restarted();
        let untold = untold(&self.gh);
        Self {
            desk,
            untold,
            ..self
        }
    }

    pub fn second(&self, second: i64) -> i64 {
        self.began.as_second() + second
    }

    pub fn time(&self, second: i64) -> String {
        let time = Timestamp::from_second(self.second(second)).expect("a time");
        time.to_string()
    }

    /// The second as the board tells it.
    pub fn told_time(&self, second: i64) -> String {
        format_millis(Timestamp::from_second(self.second(second)).expect("a time"))
    }

    /// Lets `time` pass once every read made so far was taken in, so that none of them counts as
    /// made after it.
    pub async fn advance(&self, time: Duration) {
        self.until_taken_in().await;
        self.clock.advance(&self.desk.board.app, time);
    }

    /// Waits until a round has ended that took in every read made so far.
    pub async fn until_taken_in(&self) {
        let is_taken_in =
            || self.gh.reads().len() <= told_calls().saturating_add_signed(self.untold);
        until(is_taken_in, "the end of a round").await;
    }

    pub fn reads_of(&self, address: &str) -> usize {
        self.gh
            .reads()
            .iter()
            .filter(|read| read.last().is_some_and(|last| last == address))
            .count()
    }

    /// Lets the slowest pace pass and waits until `address` was asked for again.
    pub async fn looks_again(&self, address: &str) {
        self.looks_again_after(A_ROUND, address).await;
    }

    /// As [`FollowedDesk::looks_again`], for what is read less often than the rest.
    pub async fn looks_again_after(&self, time: Duration, address: &str) {
        self.until_taken_in().await;
        let before = self.reads_of(address);
        self.advance(time).await;
        until(|| self.reads_of(address) > before, address).await;
    }

    /// Requests the deployment of the pull request `number` from a hub that ends once it knows.
    pub async fn request(&self, number: u64) {
        let hub = self.desk.accepted("asked").await;
        self.request_from(&hub, number).await;
        self.desk.end(hub).await;
    }

    /// Requests the deployment of the pull request `number` and has the accepted `hub` take note.
    pub async fn request_from(&self, hub: &DeployHub, number: u64) {
        let before = hub.typed().len();
        let url = format!("https://github.com/example-org/shop/pull/{number}");
        done(&self.desk.request(&json!({"url": url})).await);
        let typed = hub.until_typed_count(before + 1).await;
        self.desk.prompt(hub, &[mark_of(&typed[before])]).await;
    }

    /// The entry of the pull request `number` once `holds` is true of it.
    pub async fn until_entry(
        &self,
        number: u64,
        what: &str,
        holds: impl Fn(&Value) -> bool,
    ) -> Value {
        self.until_entry_of(&entry_id(number), what, holds).await
    }

    /// As [`FollowedDesk::until_entry`], for the entry with the id.
    pub async fn until_entry_of(
        &self,
        id: &str,
        what: &str,
        holds: impl Fn(&Value) -> bool,
    ) -> Value {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let entry = self.desk.entry(id).await;
            if holds(&entry) {
                return entry;
            }
            assert!(Instant::now() < deadline, "never {what}: {entry:#}");
            tokio::time::sleep(POLL).await;
        }
    }

    /// The entry once it stands as `kind` says.
    pub async fn until_stands(&self, number: u64, kind: &str) -> Value {
        self.until_entry(number, kind, |entry| entry["standing"]["kind"] == kind)
            .await
    }

    /// Looks until long enough no new run came, once the runs of the pull request succeed. They end
    /// up to a minute after the first look, and two minutes have to pass after that.
    pub async fn until_done(&self, number: u64) -> Value {
        for _ in 0..3 {
            self.looks_again(&runs_address(number)).await;
            self.until_taken_in().await;
            let entry = self.desk.entry(&entry_id(number)).await;
            if entry["standing"]["kind"] == "done" {
                return entry;
            }
        }
        self.until_stands(number, "done").await
    }

    /// Has the pull request 41 end with a run of the workflow 8, from which the next is known.
    pub async fn learn(&self) {
        let mut ship = self.job(2, "Ship", "success");
        ship["started_at"] = self.time(40).into();
        ship["completed_at"] = self.time(70).into();
        self.serve_pull(41, Some(0));
        self.serve_runs(41, &[self.run(8, 8, 41, "success")]);
        self.serve_jobs(8, &[self.job(1, "Build", "success"), ship]);
        self.request(41).await;
        self.until_entry(41, "with its jobs", |entry| {
            entry["runs"][0]["jobs"][1]["state"] == "succeeded"
        })
        .await;
        let entry = self.until_done(41).await;
        assert_eq!(entry["firstDeployment"], true);
    }

    /// Serves a pull request that is open, or was merged at the second.
    pub fn serve_pull(&self, number: u64, merged_at: Option<i64>) {
        let pull = json!({
            "state": if merged_at.is_some() { "closed" } else { "open" },
            "merged_at": merged_at.map(|second| self.time(second)),
            "merge_commit_sha": merge_commit(number),
            "base": {"ref": "main"},
        });
        self.gh.serves(&pull_address(number), &pull);
    }

    /// Serves the runs of the merge commit of a pull request, made by [`FollowedDesk::run`].
    pub fn serve_runs(&self, number: u64, runs: &[Value]) {
        self.gh.serves(&runs_address(number), &listed(runs));
    }

    /// Serves the runs of a workflow since the second.
    pub fn serve_next_runs(&self, workflow: u64, since: i64, runs: &[Value]) {
        self.gh
            .serves(&self.next_runs_address(workflow, since), &listed(runs));
    }

    pub fn next_runs_address(&self, workflow: u64, since: i64) -> String {
        let since = self.time(since);
        format!(
            "{REPOSITORY}/actions/workflows/{workflow}/runs?created=>={since}&per_page=100\
             &exclude_pull_requests=true"
        )
    }

    /// Once [`FollowedDesk::learn`] ran: serves the pull request `number` as merged, its own run as
    /// succeeded, and of the runs among which the next one is expected only a part, which holds
    /// none. So it comes to be shown as done, and a run found later can still take that back.
    pub fn serve_unsettled_done(&self, number: u64) {
        self.serve_pull(number, Some(0));
        self.serve_runs(number, &[self.own_run(number)]);
        self.serve_jobs(number, &[self.job(1, "Test", "success")]);
        let part = json!({"total_count": 101, "workflow_runs": []});
        self.gh.serves(&self.next_runs_address(8, 0), &part);
    }

    fn own_run(&self, number: u64) -> Value {
        self.run(number, 1, number, "success")
    }

    /// Serves the run that was expected next after [`FollowedDesk::serve_unsettled_done`], in the
    /// whole list of its workflow and among the runs of the merge commit.
    pub fn serve_expected_run(&self, number: u64, id: u64, state: &str) {
        let mut run = self.run(id, 8, number, state);
        run["event"] = "workflow_run".into();
        self.serve_next_runs(8, 0, std::slice::from_ref(&run));
        self.serve_runs(number, &[self.own_run(number), run]);
        self.serve_jobs(id, &[self.job(3, "Ship", state)]);
    }

    /// Lets the slowest pace pass, again and again, until `holds`, and at most about as often as it
    /// takes until runs that succeeded count as done.
    pub async fn looks_until(&self, what: &str, holds: impl Fn() -> bool) {
        for _ in 0..LOOKS {
            self.until_taken_in().await;
            if holds() {
                return;
            }
            let before = self.gh.reads().len();
            self.advance(A_ROUND).await;
            until(|| holds() || self.gh.reads().len() > before, what).await;
        }
        until(holds, what).await;
    }

    /// Serves a run by itself.
    pub fn serve_run(&self, run: &Value) {
        self.gh.serves(&run_address(&run["id"]), run);
    }

    pub fn serve_jobs(&self, run: u64, jobs: &[Value]) {
        let jobs = json!({"total_count": jobs.len(), "jobs": jobs});
        self.gh.serves(&jobs_address(run), &jobs);
    }

    /// Has a run wait for an approval of the environment.
    pub fn serve_gate(&self, run: u64, environment: &str) {
        let gate = json!({"environment": {"id": 1, "name": environment}, "reviewers": []});
        self.gh.serves(&gates_address(run), &json!([gate]));
    }

    /// A run that a push of the merge commit of `number` started. A `state` that is no conclusion
    /// is a status.
    pub fn run(&self, id: u64, workflow: u64, number: u64, state: &str) -> Value {
        let (status, conclusion) = status_of(state);
        json!({
            "id": id, "workflow_id": workflow, "name": "Release", "event": "push",
            "status": status, "conclusion": conclusion, "head_sha": merge_commit(number),
            "head_branch": "main", "run_attempt": 1, "created_at": self.time(5),
            "run_started_at": self.time(5), "updated_at": self.time(60),
        })
    }

    /// A job that ran from the second 10 to 40, as far as `state` says so.
    pub fn job(&self, id: u64, name: &str, state: &str) -> Value {
        let (status, conclusion) = status_of(state);
        json!({
            "id": id, "name": name, "status": status, "conclusion": conclusion,
            "started_at": self.time(10), "completed_at": conclusion.map(|_| self.time(40)),
            "steps": [],
        })
    }

    pub fn stored_readings(&self) -> Option<String> {
        std::fs::read_to_string(self.desk.board.path(READINGS_FILE)).ok()
    }
}

fn status_of(state: &str) -> (&str, Option<&str>) {
    match state {
        "success" | "failure" | "cancelled" | "skipped" => ("completed", Some(state)),
        status => (status, None),
    }
}

fn listed(runs: &[Value]) -> Value {
    json!({"total_count": runs.len(), "workflow_runs": runs})
}

pub fn entry_id(number: u64) -> String {
    format!("deploy-example-org-shop-{number}")
}

pub fn merge_commit(number: u64) -> String {
    format!("{number:040x}")
}

pub fn run_url(run: u64) -> String {
    format!("https://github.com/example-org/shop/actions/runs/{run}")
}

pub fn pull_address(number: u64) -> String {
    format!("{REPOSITORY}/pulls/{number}")
}

pub fn runs_address(number: u64) -> String {
    format!(
        "{REPOSITORY}/actions/runs?head_sha={}&per_page=100&exclude_pull_requests=true",
        merge_commit(number)
    )
}

pub fn run_address(run: &Value) -> String {
    format!("{REPOSITORY}/actions/runs/{run}?exclude_pull_requests=true")
}

pub fn jobs_address(run: u64) -> String {
    format!("{REPOSITORY}/actions/runs/{run}/jobs?per_page=100")
}

pub fn gates_address(run: u64) -> String {
    format!("{REPOSITORY}/actions/runs/{run}/pending_deployments")
}

/// Asks whether the commit of `later` contains that of `number`.
pub fn comparison_address(number: u64, later: u64) -> String {
    let (base, head) = (merge_commit(number), merge_commit(later));
    format!("{REPOSITORY}/compare/{base}...{head}?per_page=1")
}
