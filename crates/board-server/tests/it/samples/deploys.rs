//! The answer that tells the deploy queue.

use super::board::show_title;
use super::{check, replace};
use crate::common::Harness;
use crate::common::deploy_hub::{DeployHub, HubDesk, PULL, done, mark_of};
use crate::common::followed_desk::{
    FollowedDesk, comparison_address, jobs_address, pull_address, run_url,
};
use crate::common::github::until;
use axum::http::Method;
use serde_json::{Value, json};
use std::time::Duration;

const DEPOT: &str = "https://github.com/example-org/depot/pull/7";
const HARBOR: &str = "https://github.com/example-org/harbor/pull/3";
const OFFERED: &str = "https://github.com/example-org/harbor/pull/4";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";
/// The time that stands for every one the server takes from its clock.
const NOW: &str = "2026-03-02T10:00:00.000Z";
const TIMES: [&str; 9] = [
    "at",
    "since",
    "requestedAt",
    "startedAt",
    "finishedAt",
    "mergedAt",
    "readAt",
    "eta",
    "until",
];

/// Puts [`NOW`] in place of every time in the answer.
fn fix_times(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields.iter_mut() {
                if TIMES.contains(&name.as_str()) && value.is_string() {
                    *value = NOW.into();
                } else {
                    fix_times(value);
                }
            }
        }
        Value::Array(entries) => entries.iter_mut().for_each(fix_times),
        _ => {}
    }
}

/// Requests a deployment, and waits until the hub has read its line, the `count`th typed into it.
async fn request(desk: &HubDesk, hub: &DeployHub, body: &Value, count: usize) {
    done(&desk.request(body).await);
    confirm(desk, hub, count).await;
}

async fn confirm(desk: &HubDesk, hub: &DeployHub, count: usize) {
    let typed = hub.until_typed_count(count).await;
    desk.prompt(hub, &[mark_of(&typed[count - 1])]).await;
}

/// The hub's work on the pull request in `shop`, which it held once and deploys now.
async fn deploy_shop(desk: &HubDesk, hub: &DeployHub) {
    let note = "Wait for the migration.\nThen go on.";
    request(desk, hub, &json!({"url": PULL, "note": note}), 1).await;
    desk.hub_does(hub, "hold", &json!({"before": "production"}))
        .await;
    desk.press("go-on", &json!({})).await;
    confirm(desk, hub, 2).await;
    let state = json!({"state": "deploying", "note": "The second gate is next"});
    desk.hub_does(hub, "state", &state).await;
    let run = json!({"url": RUN, "label": "Deploy", "state": "running", "stage": "production"});
    desk.hub_does(hub, "run", &run).await;
}

#[tokio::test]
async fn full_deploys() {
    let desk = HubDesk::new();
    let by_hand = desk.session("by-hand");
    show_title(&desk.board, "by-hand", "Deploys by hand").await;
    let pull = |title: &str, url: &str| {
        json!({
            "kind": "pr", "status": "open", "title": title, "url": url, "deployReady": true,
        })
    };
    let items = json!({"cart": pull("Add a cart", PULL), "quay": pull("Add a quay", OFFERED)});
    let _shop = desk.session_with("shop", &items);
    let gate = json!({"gate": {"kind": "decision", "status": "open", "title": "Go on?"}});
    let hub = desk.session_with("hub", &gate);
    desk.declare(&hub, true).await;
    desk.accept(&hub).await;

    deploy_shop(&desk, &hub).await;
    request(&desk, &hub, &json!({"url": DEPOT}), 3).await;
    let hold = json!({"before": "staging"});
    done(
        &desk
            .hub_post(&hub, "/deploy-example-org-depot-7/hold", &hold)
            .await,
    );
    request(&desk, &hub, &json!({"url": HARBOR}), 4).await;
    let asks = json!({"state": "needs_you", "question": "gate"});
    done(
        &desk
            .hub_post(&hub, "/deploy-example-org-harbor-3/state", &asks)
            .await,
    );
    let run = json!({"url": RUN, "title": "Nightly build"});
    let added = done(&desk.hub_post(&hub, "", &run).await);
    let finished = format!("/{}/state", added["id"].as_str().expect("an id"));
    let state = json!({"state": "succeeded"});
    done(&desk.hub_post(&hub, &finished, &state).await);
    desk.declare(&by_hand, true).await;

    let mut sample = desk.deploys().await;
    fix_times(&mut sample);
    replace(&mut sample, "/stamp", "stamp-1");
    check("deploys.ts", "DeploysReply", &sample);
}

fn check_followed(name: &str, mut sample: Value) {
    fix_times(&mut sample);
    replace(&mut sample, "/stamp", "stamp-1");
    check(name, "DeploysReply", &sample);
}

/// Requests 43 to 47: one that is open, one merged without a run yet, one at a gate, one that
/// failed while the hub says that it deploys, and one that cannot be read.
async fn follow_each_standing(site: &FollowedDesk, hub: &DeployHub) {
    site.serve_pull(43, None);
    site.serve_pull(44, Some(100));
    site.serve_runs(44, &[]);
    site.serve_next_runs(8, 100, &[]);
    site.serve_pull(45, Some(0));
    site.serve_runs(45, &[site.run(45, 8, 45, "waiting")]);
    let jobs = [
        site.job(1, "Build", "success"),
        site.job(2, "Ship", "waiting"),
    ];
    site.serve_jobs(45, &jobs);
    site.serve_gate(45, "production");
    site.serve_pull(46, Some(0));
    site.serve_runs(46, &[site.run(46, 8, 46, "failure")]);
    site.serve_jobs(46, &[site.job(1, "Build", "failure")]);
    site.gh
        .responds(&pull_address(47), "502 Bad Gateway", &[], "");
    for number in 43..=47 {
        site.request_from(hub, number).await;
    }
    let failed = "/deploy-example-org-shop-46";
    let state = json!({"state": "deploying"});
    done(
        &site
            .desk
            .hub_post(hub, &format!("{failed}/state"), &state)
            .await,
    );
    let run =
        json!({"url": run_url(46), "label": "Deploy", "state": "running", "stage": "production"});
    done(
        &site
            .desk
            .hub_post(hub, &format!("{failed}/run"), &run)
            .await,
    );

    site.until_stands(43, "not_merged").await;
    site.until_stands(44, "merged").await;
    site.until_entry(45, "at a named gate", |entry| {
        entry["standing"]["environment"].is_string()
    })
    .await;
    site.until_entry(46, "failed at its job", |entry| {
        entry["standing"]["job"] == "Build"
    })
    .await;
    site.until_entry(47, "failing", |entry| entry["notRead"].is_object())
        .await;
}

/// Requests 48 and 49, to both of which the one run that an earlier deployment tells of may belong.
async fn follow_a_shared_guess(site: &FollowedDesk, hub: &DeployHub) {
    let mut guess = site.run(50, 8, 48, "in_progress");
    guess["event"] = "workflow_run".into();
    site.serve_next_runs(8, 0, std::slice::from_ref(&guess));
    site.serve_run(&guess);
    site.serve_jobs(50, &[site.job(1, "Build", "in_progress")]);
    site.gh
        .serves(&comparison_address(49, 48), &json!({"status": "ahead"}));
    for number in [48, 49] {
        site.serve_pull(number, Some(0));
        site.serve_runs(number, &[site.run(number, 1, number, "success")]);
        site.serve_jobs(number, &[site.job(1, "Test", "success")]);
        site.request_from(hub, number).await;
    }
    for number in [48, 49] {
        site.until_entry(number, "with a shared guess", |entry| {
            entry["ambiguous"] == true
                && (0..2).all(|index| entry["runs"][index]["jobs"].is_array())
        })
        .await;
    }
}

#[tokio::test]
async fn followed_deploys() {
    let mut site = FollowedDesk::new();
    site.start();
    site.learn().await;
    let hub = site.desk.accepted("hub").await;
    // It is told of the queue it takes over.
    hub.until_typed_count(1).await;
    follow_each_standing(&site, &hub).await;
    site.advance(Duration::from_mins(1)).await;
    follow_a_shared_guess(&site, &hub).await;
    site.advance(Duration::from_mins(2)).await;

    let mut build = site.job(1, "Build", "in_progress");
    // About now, so that its end is still to come.
    build["started_at"] = site.time(300).into();
    build["steps"] = json!([{"name": "Compile", "status": "in_progress", "number": 1}]);
    site.serve_pull(42, Some(0));
    site.serve_runs(42, &[site.run(9, 8, 42, "in_progress")]);
    site.serve_jobs(9, &[build]);
    site.request_from(&hub, 42).await;
    site.until_entry(42, "with an end", |entry| entry["eta"].is_string())
        .await;
    site.until_entry(46, "in disagreement", |entry| entry["disagrees"] == true)
        .await;
    site.until_taken_in().await;
    check_followed("deploys-followed.ts", site.desk.deploys().await);
}

#[tokio::test]
async fn deploys_not_read_for_now() {
    let mut site = FollowedDesk::new();
    site.serve_pull(42, Some(0));
    site.gh.resets_at(site.second(3600));
    site.gh.leaves(400);
    site.start();
    site.request(42).await;
    site.until_entry(42, "stopped", |entry| entry["notRead"]["until"].is_string())
        .await;
    check_followed("deploys-not-read.ts", site.desk.deploys().await);
}

/// A hub that read one line and not yet the next one, and then ended, so that the pull request
/// requested after it needs a hub to merge it.
#[tokio::test]
async fn deploys_told_to_the_hub() {
    let mut site = FollowedDesk::refreshing_often();
    site.start();
    let hub = site.desk.accepted_for_lines("hub").await;
    site.serve_pull(42, None);
    site.serve_pull(43, None);
    site.request_from(&hub, 42).await;
    let ready = json!({
        "state": "OPEN", "isDraft": false, "reviewDecision": "APPROVED", "statusCheckRollup": [],
    });
    site.gh.answers(42, &ready);
    let typed = hub.until_typed_count(2).await;
    site.desk.prompt(&hub, &[mark_of(&typed[1])]).await;
    site.serve_pull(42, Some(0));
    site.serve_runs(42, &[site.run(9, 8, 42, "waiting")]);
    site.serve_jobs(9, &[site.job(1, "Ship", "waiting")]);
    site.serve_gate(9, "production");
    site.looks_again(&pull_address(42)).await;
    hub.until_typed_count(3).await;
    // Long enough that the last line is given up on.
    site.advance(Duration::from_mins(10)).await;
    site.until_entry(42, "with an unconfirmed line", |entry| {
        entry["lines"][2]["state"] == "unconfirmed"
    })
    .await;
    site.desk.end(hub).await;
    // There is no hub to tell, so the request is refused, and the entry stays.
    site.desk
        .request(&json!({"url": "https://github.com/example-org/shop/pull/43"}))
        .await;
    site.gh.answers(43, &ready);
    site.until_entry(43, "ready without a hub", |entry| {
        entry["needs"] == "ready_to_merge"
    })
    .await;
    site.until_taken_in().await;
    check_followed("deploys-lines.ts", site.desk.deploys().await);
}

async fn wait_for(desk: &HubDesk, waiter: &DeployHub, number: u64, point: &str) {
    let url = format!("https://github.com/example-org/shop/pull/{number}");
    let path = format!("/api/sessions/{}/deployment-waits", waiter.sid);
    let body = json!({"url": url, "for": point});
    done(&desk.as_hub(waiter, Method::POST, &path, Some(&body)).await);
}

/// A session waiting for a queued pull request, and for two the queue does not hold: one under way
/// and one that cannot be read.
#[tokio::test]
async fn deploys_waited_for() {
    let mut site = FollowedDesk::refreshing_often();
    site.start();
    site.learn().await;
    let hub = site.desk.accepted("hub").await;
    // It is told of the queue it takes over.
    hub.until_typed_count(1).await;
    let waiter = site.desk.session("s");
    show_title(&site.desk.board, "s", "Waits for the shop").await;

    site.serve_pull(43, None);
    site.gh.answers(43, &json!({"state": "OPEN"}));
    site.request_from(&hub, 43).await;
    wait_for(&site.desk, &waiter, 43, "merged").await;
    wait_for(&site.desk, &waiter, 43, "deployed").await;

    let mut build = site.job(1, "Build", "in_progress");
    build["started_at"] = site.time(300).into();
    build["steps"] = json!([{"name": "Compile", "status": "in_progress", "number": 1}]);
    site.serve_pull(42, Some(0));
    site.serve_runs(42, &[site.run(9, 8, 42, "in_progress")]);
    site.serve_jobs(9, &[build]);
    site.gh
        .responds(&pull_address(47), "502 Bad Gateway", &[], "");
    for (number, title) in [(42, "Add a cart"), (47, "Add a quay")] {
        let pull = json!({"state": "MERGED", "title": title});
        site.gh.answers(number, &pull);
        wait_for(&site.desk, &waiter, number.into(), "deployed").await;
    }

    until(
        || site.reads_of(&jobs_address(9)) > 0 && site.reads_of(&pull_address(47)) > 0,
        "both followed",
    )
    .await;
    site.until_taken_in().await;
    check_followed("deploys-waiting.ts", site.desk.deploys().await);
}

/// A queue without an entry, an offer or a hub, so that every field shown is one the server always
/// sends.
#[tokio::test]
async fn smallest_deploys() {
    let mut sample = done(&Harness::new().get("/api/deploys").await);

    replace(&mut sample, "/stamp", "stamp-1");
    check("deploys-smallest.ts", "DeploysReply", &sample);
}
