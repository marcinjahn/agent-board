//! How the server follows its deploy queue on a stand-in GitHub.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{Value, json};

use crate::common::deploy_hub::{DeployHub, HubDesk, done};
use crate::common::followed_desk::{
    FollowedDesk, READINGS_FILE, comparison_address, entry_id, jobs_address, merge_commit,
    pull_address, run_address, run_url, runs_address,
};
use crate::common::github::{LEAK, LIMIT, until};
use crate::common::{capture_logs, logged};

const TEN_MINUTES: Duration = Duration::from_mins(10);

/// What an entry has only when it is followed.
const NEW_MEMBERS: [&str; 8] = [
    "pull",
    "standing",
    "disagrees",
    "eta",
    "firstDeployment",
    "ambiguous",
    "readAt",
    "notRead",
];

/// A desk on which the pull request 42 was merged at the second 0, with the run 9 and its job.
fn deploying() -> FollowedDesk {
    let site = FollowedDesk::new();
    site.serve_pull(42, Some(0));
    site.serve_runs(42, &[site.run(9, 1, 42, "in_progress")]);
    site.serve_jobs(9, &[site.job(1, "Build", "in_progress")]);
    site
}

/// Has the run 9 and its job succeed.
fn succeed(site: &FollowedDesk) {
    site.serve_runs(42, &[site.run(9, 1, 42, "success")]);
    site.serve_jobs(9, &[site.job(1, "Build", "success")]);
}

/// Starts the accepted hub, which knows of the pull request 42 and deploys it.
async fn hub_that_deploys(site: &FollowedDesk) -> DeployHub {
    let hub = site.desk.accepted("hub").await;
    site.request_from(&hub, 42).await;
    let state = json!({"state": "deploying"});
    site.desk.hub_does(&hub, "state", &state).await;
    hub
}

/// The stamp as the board and as the deploys tell it, once no read is under way.
async fn stamps(site: &FollowedDesk) -> (Value, Value) {
    site.until_taken_in().await;
    let page = done(&site.desk.board.get("/api/board").await);
    (
        page["deploys"]["stamp"].clone(),
        site.desk.deploys().await["stamp"].clone(),
    )
}

fn urls(entry: &Value) -> Vec<&str> {
    let runs = entry["runs"].as_array().into_iter().flatten();
    runs.filter_map(|run| run["url"].as_str()).collect()
}

fn is_conditional(read: &[String]) -> bool {
    read.iter().any(|argument| argument == "-H")
}

fn lines_with(text: &str) -> Vec<String> {
    let log = logged();
    let lines = log.lines().filter(|line| line.contains(text));
    lines.map(str::to_owned).collect()
}

#[tokio::test]
async fn a_deployment_is_followed_from_its_request_to_its_end() {
    let mut site = FollowedDesk::new();
    site.serve_pull(42, None);
    site.start();
    site.advance(TEN_MINUTES).await;
    site.request(42).await;
    let queue = site.desk.stored_queue().expect("a queue");
    let entry = site.until_stands(42, "not_merged").await;
    assert_eq!(entry["pull"], json!({"state": "open"}));
    assert_eq!(site.gh.reads().len(), 1, "nothing was asked before");
    let (_, unmerged) = stamps(&site).await;

    let merged_at = 600;
    site.serve_pull(42, Some(merged_at));
    site.serve_runs(42, &[]);
    site.looks_again(&pull_address(42)).await;
    let entry = site.until_stands(42, "merged").await;
    let merged_at = site.told_time(merged_at);
    assert_eq!(
        entry["pull"],
        json!({"state": "merged", "mergeCommit": merge_commit(42), "mergedAt": merged_at})
    );
    let (on_page, merged) = stamps(&site).await;
    assert_eq!(on_page, merged);
    assert_ne!(merged, unmerged);

    let mut job = site.job(1, "Build", "in_progress");
    job["steps"] = json!([
        {"name": "Fetch", "status": "completed", "conclusion": "success", "number": 1},
        {"name": "Compile", "status": "in_progress", "conclusion": null, "number": 2},
    ]);
    site.serve_runs(42, &[site.run(9, 1, 42, "in_progress")]);
    site.serve_jobs(9, &[job]);
    site.looks_again(&runs_address(42)).await;
    let entry = site
        .until_entry(42, "running", |entry| entry["standing"]["job"] == "Build")
        .await;
    let (created, began) = (site.told_time(5), site.told_time(10));
    assert_eq!(
        entry["standing"],
        json!({"kind": "deploying", "job": "Build", "at": began})
    );
    let url = run_url(9);
    assert_eq!(
        entry["runs"],
        json!([{
            "url": url, "state": "running", "name": "Release", "attachedBy": "commit",
            "startedAt": created,
            "jobs": [{
                "name": "Build", "state": "running", "url": format!("{url}/job/1"),
                "startedAt": began, "step": "Compile",
            }],
        }])
    );
    assert_eq!(entry["firstDeployment"], true);

    succeed(&site);
    let entry = site.until_done(42).await;
    assert_eq!(
        entry["standing"],
        json!({"kind": "done", "at": site.told_time(60)})
    );
    assert_eq!(entry["state"], "requested", "only the hub changes it");
    assert_eq!(site.desk.stored_queue().expect("a queue"), queue);

    let reads = site.gh.reads().len();
    site.serve_pull(43, None);
    site.advance(TEN_MINUTES).await;
    site.request(43).await;
    site.until_stands(43, "not_merged").await;
    assert_eq!(site.gh.reads().len(), reads + 1, "it is done");
}

#[tokio::test]
async fn every_run_a_push_of_the_merge_commit_started_belongs() {
    let mut site = deploying();
    let mut nightly = site.run(11, 3, 42, "in_progress");
    nightly["event"] = "schedule".into();
    let runs = [
        site.run(9, 1, 42, "in_progress"),
        site.run(10, 2, 42, "in_progress"),
        nightly,
    ];
    site.serve_runs(42, &runs);
    site.serve_jobs(10, &[site.job(2, "Ship", "in_progress")]);
    site.start();
    site.request(42).await;
    let entry = site
        .until_entry(42, "jobs of both", |entry| {
            (0..2).all(|index| entry["runs"][index]["jobs"][0]["state"] == "running")
        })
        .await;
    assert_eq!(urls(&entry), [run_url(9), run_url(10)]);
    assert_eq!(entry["runs"][1]["attachedBy"], "commit");
    assert_eq!(site.reads_of(&jobs_address(11)), 0);
}

#[tokio::test]
async fn a_gate_is_told_with_its_environment_until_it_opens() {
    let mut site = deploying();
    site.serve_runs(42, &[site.run(9, 1, 42, "waiting")]);
    site.serve_jobs(9, &[site.job(1, "Ship", "waiting")]);
    site.serve_gate(9, "production");
    site.start();
    site.request(42).await;
    let entry = site
        .until_entry(42, "at a named gate", |entry| {
            entry["standing"]["environment"].is_string()
        })
        .await;
    assert_eq!(
        entry["standing"],
        json!({"kind": "gate", "job": "Ship", "environment": "production"})
    );
    let run = &entry["runs"][0];
    assert_eq!(run["state"], "waiting_approval");
    assert_eq!(run["jobs"][0]["state"], "waiting_approval");
    assert_eq!(run["jobs"][0]["environment"], "production");

    site.serve_runs(42, &[site.run(9, 1, 42, "in_progress")]);
    site.serve_jobs(9, &[site.job(1, "Ship", "in_progress")]);
    site.looks_again(&runs_address(42)).await;
    site.until_stands(42, "deploying").await;
}

#[tokio::test]
async fn a_failure_names_its_job_and_leaves_the_entry_to_the_hub() {
    let mut site = deploying();
    site.start();
    let hub = hub_that_deploys(&site).await;
    let entry = site
        .until_entry(42, "at its job", |entry| {
            entry["standing"]["job"] == "Build"
        })
        .await;
    assert_eq!(entry["state"], "deploying");
    let queue = site.desk.stored_queue();

    site.serve_runs(42, &[site.run(9, 1, 42, "failure")]);
    site.serve_jobs(9, &[site.job(1, "Build", "failure")]);
    site.looks_again(&runs_address(42)).await;
    let entry = site
        .until_entry(42, "failed at its job", |entry| {
            entry["standing"]["kind"] == "failed" && entry["standing"]["job"] == "Build"
        })
        .await;
    assert_eq!(entry["standing"]["at"], site.told_time(40));
    assert_eq!(entry["state"], "deploying");
    assert_eq!(entry["disagrees"], Value::Null, "the hub may lag");

    site.advance(Duration::from_mins(3)).await;
    let entry = site
        .until_entry(42, "in disagreement", |entry| entry["disagrees"] == true)
        .await;
    assert_eq!(entry["state"], "deploying");
    assert_eq!(site.desk.stored_queue(), queue);
    assert_eq!(hub.typed().len(), 1, "only the request was typed");
}

#[tokio::test]
async fn a_run_cancelled_for_a_newer_one_is_followed_to_that() {
    let mut site = deploying();
    let mut job = site.job(1, "Build", "cancelled");
    job["started_at"] = Value::Null;
    let cancelled = site.run(9, 1, 42, "cancelled");
    let mut newer = site.run(12, 1, 43, "in_progress");
    newer["created_at"] = site.time(30).into();
    site.serve_runs(42, std::slice::from_ref(&cancelled));
    site.serve_jobs(9, &[job]);
    site.serve_next_runs(1, 0, &[newer.clone(), cancelled]);
    site.serve_run(&newer);
    site.serve_jobs(12, &[site.job(2, "Build", "in_progress")]);
    site.gh
        .serves(&comparison_address(42, 43), &json!({"status": "ahead"}));
    site.start();
    site.request(42).await;
    let entry = site
        .until_entry(42, "at the newer run", |entry| {
            entry["standing"]["job"] == "Build"
        })
        .await;
    assert_eq!(entry["standing"]["kind"], "deploying");
    assert_eq!(urls(&entry), [run_url(9), run_url(12)]);
    assert_eq!(entry["runs"][0]["state"], "cancelled");
    assert_eq!(entry["runs"][1]["attachedBy"], "replacement");
}

#[tokio::test]
async fn a_run_the_hub_attached_keeps_what_the_hub_wrote() {
    let mut site = deploying();
    site.serve_runs(42, &[]);
    let mut run = site.run(9001, 7, 42, "in_progress");
    run["event"] = "workflow_dispatch".into();
    site.serve_run(&run);
    site.serve_jobs(9001, &[site.job(1, "Ship", "in_progress")]);
    site.start();
    let hub = hub_that_deploys(&site).await;
    let written = json!({
        "url": run_url(9001), "label": "Deploy", "state": "queued", "stage": "production",
    });
    site.desk.hub_does(&hub, "run", &written).await;
    let entry = site
        .until_entry(42, "with the jobs of the run", |entry| {
            entry["runs"][0]["jobs"][0]["name"] == "Ship"
        })
        .await;
    assert_eq!(urls(&entry), [run_url(9001)]);
    let run = &entry["runs"][0];
    assert_eq!(run["attachedBy"], "hub");
    assert_eq!(run["name"], "Release");
    for (name, value) in written.as_object().expect("the run") {
        assert_eq!(run[name], *value, "{name}");
    }
    assert_eq!(entry["standing"]["job"], "Ship");
}

#[tokio::test]
async fn a_run_that_only_an_earlier_deployment_tells_of_is_a_guess() {
    let mut site = deploying();
    site.start();
    site.learn().await;
    let mut run = site.run(20, 8, 42, "in_progress");
    run["event"] = "workflow_run".into();
    site.serve_next_runs(8, 0, &[run.clone()]);
    site.serve_run(&run);
    site.serve_jobs(20, &[site.job(3, "Build", "in_progress")]);
    site.request(42).await;
    let entry = site
        .until_entry(42, "with a guess", |entry| {
            entry["runs"][1]["attachedBy"] == "guess"
        })
        .await;
    assert_eq!(urls(&entry), [run_url(9), run_url(20)]);
    assert_eq!(entry["runs"][0]["attachedBy"], "commit");
    assert_eq!(entry["ambiguous"], Value::Null);
}

#[tokio::test]
async fn expected_steps_come_after_the_listed_ones() {
    let mut site = deploying();
    site.start();
    site.learn().await;
    let mut build = site.job(1, "Build", "in_progress");
    // About now, after the wait for the end of the earlier deployment.
    build["started_at"] = site.time(180).into();
    site.serve_runs(42, &[site.run(9, 8, 42, "in_progress")]);
    site.serve_jobs(9, &[build]);
    site.request(42).await;
    let entry = site
        .until_entry(42, "at its first job with an end", |entry| {
            entry["runs"][0]["jobs"][0]["state"] == "running" && entry["eta"].is_string()
        })
        .await;
    assert!(entry["eta"].as_str() > entry["readAt"].as_str());
    let jobs = &entry["runs"][0]["jobs"];
    assert_eq!(jobs[0]["name"], "Build");
    assert_eq!(jobs[0]["state"], "running");
    assert_eq!(jobs[1], json!({"name": "Ship", "state": "expected"}));
    assert_eq!(entry["firstDeployment"], Value::Null);
}

#[tokio::test]
async fn a_run_that_was_queued_by_itself_is_followed() {
    let mut site = FollowedDesk::new();
    site.serve_run(&site.run(9001, 7, 42, "in_progress"));
    site.serve_jobs(9001, &[site.job(1, "Ship", "in_progress")]);
    site.start();
    let hub = site.desk.accepted("hub").await;
    let run = json!({"url": run_url(9001), "title": "Nightly build"});
    let added = done(&site.desk.hub_post(&hub, "", &run).await);
    let id = added["id"].as_str().expect("an id");
    let entry = site
        .until_entry_of(id, "at its job", |entry| entry["standing"]["job"] == "Ship")
        .await;
    assert_eq!(entry["pull"], Value::Null);
    assert_eq!(urls(&entry), [run_url(9001)]);
    assert_eq!(entry["runs"][0]["attachedBy"], Value::Null);
}

#[tokio::test]
async fn reads_slow_down_and_stop_with_the_hourly_limit() {
    let mut site = deploying();
    for number in 43..=46 {
        site.serve_pull(number, None);
    }
    let jobs = jobs_address(9);
    site.start();
    site.request(42).await;
    site.until_entry(42, "at its job", |entry| {
        entry["standing"]["job"] == "Build"
    })
    .await;

    site.gh.resets_at(site.second(3600));
    site.gh.leaves(1500);
    site.advance(Duration::from_secs(21)).await;
    until(|| site.reads_of(&jobs) == 2, "the fastest pace").await;
    site.request(43).await;
    site.until_stands(43, "not_merged").await;
    site.advance(Duration::from_secs(30)).await;
    site.request(44).await;
    site.until_stands(44, "not_merged").await;
    assert_eq!(site.reads_of(&jobs), 2, "under 2000 once a minute");

    site.gh.leaves(400);
    site.advance(Duration::from_secs(31)).await;
    let stopped = json!({"why": "limit", "until": site.told_time(3600)});
    site.until_entry(42, "stopped", |entry| entry["notRead"] == stopped)
        .await;
    assert_eq!(site.reads_of(&jobs), 3);
    let reads = site.gh.reads().len();
    site.advance(TEN_MINUTES).await;
    site.request(45).await;
    site.until_entry(45, "stopped", |entry| entry["notRead"] == stopped)
        .await;
    assert_eq!(site.gh.reads().len(), reads, "none under 500");

    site.gh.resets_at(site.second(7200));
    site.gh.leaves(LIMIT);
    site.advance(Duration::from_hours(1)).await;
    site.until_stands(45, "not_merged").await;
    site.until_entry(42, "read again", |entry| entry["notRead"].is_null())
        .await;
}

/// Follows a pull request that cannot be read for `why`, and then can.
async fn fails_and_recovers(mut site: FollowedDesk, why: &str) {
    site.start();
    site.request(42).await;
    let entry = site
        .until_entry(42, why, |entry| entry["notRead"]["why"] == why)
        .await;
    assert_eq!(entry["standing"], Value::Null, "{why}");
    assert_eq!(entry["readAt"], Value::Null, "{why}");
    let is_paused = matches!(why, "limit" | "slowed");
    assert_eq!(entry["notRead"]["until"].is_string(), is_paused, "{why}");
    site.advance(TEN_MINUTES).await;
    let address = pull_address(42);
    until(|| site.reads_of(&address) == 2, "another try").await;

    site.gh.release();
    site.gh.leaves(LIMIT);
    site.serve_pull(42, None);
    // The second read may still be on its way to fail.
    let recovers = async {
        while site.desk.entry(&entry_id(42)).await["standing"].is_null() {
            site.advance(TEN_MINUTES).await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let recovered = tokio::time::timeout(Duration::from_secs(20), recovers).await;
    assert!(recovered.is_ok(), "{why} never ended");
    let entry = site.until_stands(42, "not_merged").await;
    assert_eq!(entry["notRead"], Value::Null, "{why}");
    site.stop().await;
    let line = format!("cannot follow the deploy queue on GitHub: {why}");
    assert_eq!(lines_with(&line).len(), 1, "{why}");
}

#[tokio::test]
async fn each_cause_of_a_failed_read_is_told_and_logged_once() {
    capture_logs();
    let address = pull_address(42);
    fails_and_recovers(FollowedDesk::new(), "refused").await;

    let site = FollowedDesk::new();
    let wait = [("Retry-After", "120")];
    site.gh.responds(&address, "403 Forbidden", &wait, LEAK);
    fails_and_recovers(site, "slowed").await;

    let site = FollowedDesk::new();
    site.gh.responds(&address, "502 Bad Gateway", &[], LEAK);
    fails_and_recovers(site, "failed").await;

    let site = FollowedDesk::new();
    site.gh.prints(&address, 4, "");
    fails_and_recovers(site, "no_login").await;

    let site = FollowedDesk::new();
    site.gh.resets_at(site.second(300));
    site.gh.leaves(0);
    fails_and_recovers(site, "limit").await;

    let site = FollowedDesk::with_github(|github| github.timeout = Duration::from_secs(1));
    site.gh.holds_read(&address, &json!({}));
    fails_and_recovers(site, "timeout").await;
    assert!(!logged().contains(LEAK));
}

#[tokio::test]
async fn following_goes_on_after_a_restart() {
    let mut site = deploying();
    site.start();
    site.request(42).await;
    let is_at_its_job = |entry: &Value| entry["standing"]["job"] == "Build";
    let before = site.until_entry(42, "at its job", is_at_its_job).await;

    let mut site = site.restarted().await;
    let after = site.desk.entry(&entry_id(42)).await;
    assert_eq!(after, before);

    let reads = site.gh.reads().len();
    succeed(&site);
    site.start();
    site.until_done(42).await;
    let mut seen = HashSet::new();
    for read in &site.gh.reads()[reads..] {
        if seen.insert(read.last().expect("an address").clone()) {
            assert!(!is_conditional(read), "it knows no tag: {read:?}");
        }
    }
    assert!(seen.contains(&runs_address(42)));
    assert_eq!(site.reads_of(&pull_address(42)), 1, "it was merged");
}

#[tokio::test]
async fn nothing_is_read_or_told_when_following_is_switched_off() {
    let mut site = deploying();
    site.request(42).await;
    let plain = site.desk.entry(&entry_id(42)).await;
    site.start();
    let is_at_its_job = |entry: &Value| entry["standing"]["job"] == "Build";
    let followed = site.until_entry(42, "at its job", is_at_its_job).await;
    assert_ne!(followed, plain);
    site.stop().await;
    let readings = site.stored_readings().expect("a file");
    let queue = site.desk.stored_queue();
    let reads = site.gh.reads().len();

    site.desk.switch_following(false);
    let mut site = site.restarted().await;
    site.start();
    site.advance(TEN_MINUTES).await;
    assert_eq!(site.desk.entry(&entry_id(42)).await, plain);
    for member in NEW_MEMBERS {
        assert_eq!(plain[member], Value::Null, "{member}");
    }
    assert_eq!(plain["runs"], json!([]));
    assert_eq!(site.desk.stored_queue(), queue);
    site.request(43).await;
    site.stop().await;
    assert_eq!(site.gh.reads().len(), reads);
    assert_eq!(site.stored_readings().expect("a file"), readings);
}

/// A `gh` that ran would be told by another cause: it has no login, or GitHub refuses the made-up
/// repository.
#[tokio::test]
async fn a_board_that_was_given_no_stand_in_has_no_gh_to_follow_with() {
    capture_logs();
    let desk = HubDesk::new();
    let _hub = desk.accepted("hub").await;
    desk.request_pull().await;
    let _background = desk.board.app.spawn_background();
    let line = "cannot follow the deploy queue on GitHub: ";
    until(|| !lines_with(line).is_empty(), "a failed read").await;
    assert!(lines_with(line)[0].contains(&format!("{line}failed")));
}

#[tokio::test]
async fn a_round_without_news_moves_the_time_of_the_reading_only() {
    capture_logs();
    let mut site = FollowedDesk::new();
    site.serve_pull(42, None);
    site.start();
    site.request(42).await;
    let before = site.until_stands(42, "not_merged").await;
    let stamp = stamps(&site).await;
    let line = "followed the deploy queue on GitHub";
    until(|| lines_with(line).len() == 1, "the first round").await;
    let file = site.stored_readings().expect("a file");

    site.looks_again(&pull_address(42)).await;
    let mut after = site
        .until_entry(42, "read again", |entry| {
            entry["readAt"] != before["readAt"]
        })
        .await;
    assert_ne!(stamps(&site).await, stamp);
    until(|| lines_with(line).len() == 2, "the second round").await;
    assert!(is_conditional(&site.gh.reads()[1]));
    after["readAt"] = before["readAt"].clone();
    assert_eq!(after, before);
    assert_eq!(site.stored_readings().expect("a file"), file);
    let told = lines_with(line);
    for (line, unchanged) in told.iter().zip([0, 1]) {
        for count in ["calls=1", "entries=1", &format!("unchanged={unchanged}")] {
            assert!(line.contains(count), "{line}");
        }
    }
}

#[tokio::test]
async fn an_unusable_file_is_left_and_following_begins_without_it() {
    capture_logs();
    let line = "the readings of the deployments cannot be used";
    for (index, content) in ["not readings", r#"{"version": 999}"#].iter().enumerate() {
        let site = deploying();
        site.request(42).await;
        std::fs::write(site.desk.board.path(READINGS_FILE), content).expect("a file");
        let mut site = site.restarted().await;
        site.start();
        site.until_stands(42, "deploying").await;
        site.stop().await;
        assert_eq!(site.stored_readings().as_deref(), Some(*content));
        assert_eq!(lines_with(line).len(), index + 1);
    }
}

#[tokio::test]
async fn names_from_github_reach_the_answer_alone() {
    const EVIL: &str = "--method DELETE $(touch pwned) `id`; 'x' \"y\" @/etc/passwd | & < > * ?";
    capture_logs();
    let mut site = deploying();
    let named = |mut value: Value| {
        value["name"] = EVIL.into();
        value
    };
    let mut running = named(site.job(1, "", "in_progress"));
    running["steps"] = json!([{"name": EVIL, "status": "in_progress", "number": 1}]);
    let runs = [
        named(site.run(9, 1, 42, "in_progress")),
        named(site.run(10, 2, 42, "waiting")),
    ];
    site.serve_runs(42, &runs);
    site.serve_jobs(9, &[running]);
    site.serve_jobs(10, &[named(site.job(2, "", "waiting"))]);
    site.serve_gate(10, EVIL);
    site.start();
    let hub = hub_that_deploys(&site).await;
    let entry = site
        .until_entry(42, "at the gate", |entry| {
            entry["standing"]["environment"] == EVIL && entry["runs"][0]["jobs"][0]["step"] == EVIL
        })
        .await;
    assert_eq!(entry["runs"][0]["name"], EVIL);
    assert_eq!(entry["runs"][0]["jobs"][0]["name"], EVIL);
    assert_eq!(entry["runs"][1]["jobs"][0]["environment"], EVIL);
    site.looks_again(&jobs_address(9)).await;
    site.stop().await;

    let mark = "touch pwned";
    assert!(!logged().contains(mark));
    let events = Value::from(site.desk.board.events()).to_string();
    assert!(!events.contains(mark));
    assert!(!format!("{:?}", site.gh.reads()).contains(mark));
    assert!(!site.desk.stored_queue().expect("a queue").contains(mark));
    assert!(!hub.typed().concat().contains(mark));
}

#[test]
fn addresses_of_a_run_have_no_quotes() {
    assert_eq!(
        run_address(&json!(9)),
        "repos/example-org/shop/actions/runs/9?exclude_pull_requests=true"
    );
}
