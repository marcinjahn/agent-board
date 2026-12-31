//! What a session says it waits for, and what is typed into it then.

use std::fs::File;
use std::time::{Duration, SystemTime};

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::common::Reply;
use crate::common::deploy_hub::{
    DeployHub, ENTRY, HubDesk, Keys, PULL, assert_refused, done, mark_of, running_board,
    without_marks,
};
use crate::common::followed_desk::{FollowedDesk, jobs_address, runs_address};
use crate::common::github::until;

const SWEEP: Duration = Duration::from_millis(20);
const A_FORTNIGHT: Duration = Duration::from_hours(14 * 24);
const FIVE_MINUTES: Duration = Duration::from_mins(5);

fn address(number: u64) -> String {
    format!("https://github.com/example-org/shop/pull/{number}")
}

fn waits_path(sid: &str) -> String {
    format!("/api/sessions/{sid}/deployment-waits")
}

async fn post_wait(desk: &HubDesk, hub: &DeployHub, body: &Value) -> Reply {
    let path = waits_path(&hub.sid);
    desk.as_hub(hub, Method::POST, &path, Some(body)).await
}

async fn wait_for(desk: &HubDesk, hub: &DeployHub, number: u64, point: &str) -> Value {
    let body = json!({"url": address(number), "for": point});
    done(&post_wait(desk, hub, &body).await)
}

fn waits_of(desk: &HubDesk, sid: &str) -> Value {
    desk.board.read_board(sid)["deploymentWaits"].clone()
}

async fn confirm_all(desk: &HubDesk, hub: &DeployHub) {
    let typed = hub.typed();
    let marks: Vec<&str> = typed.iter().map(|text| mark_of(text)).collect();
    desk.prompt(hub, &marks).await;
}

fn typed_lines(hub: &DeployHub) -> Vec<String> {
    let mut lines: Vec<String> = without_marks(&hub.typed())
        .into_iter()
        .map(str::to_owned)
        .collect();
    lines.sort();
    lines
}

/// Serves the pull request 42, merged, with its one run and job in `state`.
fn serve_merged(site: &FollowedDesk, state: &str) {
    site.gh
        .answers(42, &json!({"state": "MERGED", "title": "A title"}));
    site.serve_pull(42, Some(0));
    site.serve_runs(42, &[site.run(9, 1, 42, state)]);
    site.serve_jobs(9, &[site.job(1, "Build", state)]);
}

/// How the pull request 42 is shown to stand, which is outside the queue.
async fn followed_standing(site: &FollowedDesk) -> Value {
    site.desk.deploys().await["followed"][0]["standing"]["kind"].clone()
}

#[tokio::test]
async fn a_session_says_what_it_waits_for_and_takes_it_back() {
    let desk = HubDesk::new();
    let hub = desk.session("s");
    let _deploy_hub = desk.accepted("hub").await;
    desk.request_pull().await;
    let is_told = || {
        desk.stored_queue()
            .is_some_and(|queue| queue.contains("\"sent\""))
    };
    until(is_told, "the hub told of the request").await;
    let queue = desk.stored_queue();
    let before = desk.board.read_board("s");

    let taken = json!({"waiting": true, "typed": true});
    assert_eq!(wait_for(&desk, &hub, 42, "merged").await, taken);
    let once = desk.board.read_board("s");
    assert_eq!(wait_for(&desk, &hub, 42, "merged").await, taken);
    assert_eq!(desk.board.read_board("s"), once, "the same wait");
    assert_eq!(wait_for(&desk, &hub, 42, "deployed").await, taken);
    assert_eq!(waits_of(&desk, "s").as_array().map(Vec::len), Some(2));
    let entry = desk.entry("deploy-example-org-shop-42").await;
    assert_eq!(entry["waiting"][0]["sid"], "s");
    assert_eq!(entry["waiting"][1]["for"], "deployed");

    let mut rest = desk.board.read_board("s");
    rest.as_object_mut()
        .expect("a board")
        .remove("deploymentWaits");
    assert_eq!(rest["version"], before["version"], "an old board reads it");
    assert_eq!(rest["items"], before["items"]);
    assert_eq!(rest["session"], before["session"]);
    assert_eq!(rest["link"], before["link"]);

    let none = json!({"url": PULL, "none": true});
    assert_eq!(
        done(&post_wait(&desk, &hub, &none).await),
        json!({"waiting": false, "typed": true})
    );
    assert_eq!(waits_of(&desk, "s"), Value::Null);
    assert_eq!(
        desk.entry("deploy-example-org-shop-42").await["waiting"],
        Value::Null
    );
    assert_eq!(desk.stored_queue(), queue);
}

#[tokio::test]
async fn a_wait_that_is_none_and_one_too_many_are_refused() {
    let desk = HubDesk::new();
    let hub = desk.session("s");
    let shape = "give `url` and either `for`, which is merged or deployed, or `none: true`";
    for body in [
        json!({"url": PULL}),
        json!({"url": PULL, "for": "merged", "none": true}),
        json!({"url": PULL, "for": "shipped"}),
        json!({"url": PULL, "for": "merged", "note": "soon"}),
        json!({"url": PULL, "none": false}),
    ] {
        let reply = post_wait(&desk, &hub, &body).await;
        assert_refused(&reply, StatusCode::BAD_REQUEST, shape);
    }
    let elsewhere = json!({"url": "https://github.com/example-org/shop", "for": "merged"});
    assert_refused(
        &post_wait(&desk, &hub, &elsewhere).await,
        StatusCode::BAD_REQUEST,
        "only the address of a pull request can be waited for",
    );
    assert_eq!(waits_of(&desk, "s"), Value::Null);

    for number in 1..=20 {
        wait_for(&desk, &hub, number, "merged").await;
    }
    let one_more = json!({"url": address(21), "for": "merged"});
    assert_refused(
        &post_wait(&desk, &hub, &one_more).await,
        StatusCode::BAD_REQUEST,
        "this session already waits for 20 answers; take one back with `--none` first",
    );
}

#[tokio::test]
async fn only_the_session_of_the_tab_says_what_it_waits_for() {
    let desk = HubDesk::new();
    let hub = desk.session("s");
    desk.session("other");
    let body = json!({"url": PULL, "for": "merged"});

    let path = waits_path("other");
    let from_another = desk.as_hub(&hub, Method::POST, &path, Some(&body)).await;
    assert_refused(
        &from_another,
        StatusCode::FORBIDDEN,
        "this is for the session of this tab alone",
    );
    let without_key = desk.board.post(&waits_path("s"), &body).await;
    assert_eq!(without_key.status, StatusCode::UNAUTHORIZED);

    assert_eq!(waits_of(&desk, "s"), Value::Null);
    assert_eq!(waits_of(&desk, "other"), Value::Null);
}

#[tokio::test]
async fn a_session_the_board_cannot_type_into_is_told_so() {
    let desk = HubDesk::new();
    let mut board = running_board("s", &json!({}));
    board["link"]["takesDeliveries"] = false.into();
    desk.board.write_board("s", &board);
    let hub = desk.run("s", Keys::Answers);

    assert_eq!(
        wait_for(&desk, &hub, 42, "merged").await,
        json!({"waiting": true, "typed": false})
    );
}

#[tokio::test]
async fn a_merge_and_a_close_are_typed_once_and_dropped_with_their_marks() {
    let mut site = FollowedDesk::refreshing_often();
    site.gh.answers(42, &json!({"state": "MERGED"}));
    site.gh.answers(43, &json!({"state": "CLOSED"}));
    let hub = site.desk.session("s");
    site.start();

    wait_for(&site.desk, &hub, 42, "merged").await;
    wait_for(&site.desk, &hub, 43, "deployed").await;
    hub.until_typed_count(2).await;

    assert_eq!(
        typed_lines(&hub),
        [
            format!("Board: merged: {}", address(42)),
            format!("Board: will not be deployed: {} (closed)", address(43)),
        ]
    );
    confirm_all(&site.desk, &hub).await;
    until(|| waits_of(&site.desk, "s").is_null(), "the waits gone").await;
    assert_eq!(hub.typed().len(), 2);
}

#[tokio::test]
async fn an_answer_is_typed_once_across_restarts() {
    let desk = HubDesk::new();
    let waiter = desk.session("s");
    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    done(&desk.request(&json!({"url": address(43)})).await);
    wait_for(&desk, &waiter, 42, "deployed").await;
    desk.hub_does(&hub, "state", &json!({"state": "succeeded"}))
        .await;

    let desk = desk.restarted();
    let background = desk.board.app.spawn_background();
    waiter.until_typed_count(1).await;
    desk.board.app.shutdown().cancel();
    if let Some(background) = background {
        background.await.expect("tasks that ended well");
    }

    let desk = desk.restarted().sweeping_every(SWEEP);
    drop(desk.board.app.spawn_background());
    wait_for(&desk, &waiter, 43, "deployed").await;
    let succeeded = json!({"state": "succeeded"});
    done(
        &desk
            .hub_post(&hub, "/deploy-example-org-shop-43/state", &succeeded)
            .await,
    );
    waiter.until_typed_count(2).await;

    assert_eq!(
        without_marks(&waiter.typed()),
        [
            format!("Board: deployed: {PULL}"),
            format!("Board: deployed: {}", address(43)),
        ]
    );
}

#[tokio::test]
async fn an_entry_the_hub_cancels_answers_the_wait_and_a_failed_one_does_not() {
    let desk = HubDesk::new();
    drop(desk.board.app.spawn_background());
    let waiter = desk.session("s");
    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    wait_for(&desk, &waiter, 42, "deployed").await;
    desk.hub_does(&hub, "state", &json!({"state": "failed"}))
        .await;
    assert_eq!(waiter.typed().len(), 0, "somebody has to act on it");

    desk.hub_does(&hub, "state", &json!({"state": "cancelled"}))
        .await;
    waiter.until_typed_count(1).await;

    assert_eq!(
        without_marks(&waiter.typed()),
        [format!("Board: will not be deployed: {PULL} (cancelled)")]
    );
}

#[tokio::test]
async fn waits_go_where_a_cleared_session_goes() {
    let desk = HubDesk::new();
    let waiter = desk.session("s");
    wait_for(&desk, &waiter, 42, "deployed").await;

    // The stand-in session hosts name one program, so the `/clear` comes before a second one.
    let waiter = desk.clear(waiter, "s2").await;
    assert_eq!(waits_of(&desk, "s2").as_array().map(Vec::len), Some(1));
    let hub = desk.accepted("hub").await;
    desk.request_pull().await;
    assert_eq!(
        desk.entry("deploy-example-org-shop-42").await["waiting"][0]["sid"],
        "s2"
    );
    drop(desk.board.app.spawn_background());
    desk.hub_does(&hub, "state", &json!({"state": "succeeded"}))
        .await;
    waiter.until_typed_count(1).await;

    assert_eq!(
        without_marks(&waiter.typed()),
        [format!("Board: deployed: {PULL}")]
    );
}

#[tokio::test]
async fn the_waits_of_a_cleaned_up_session_are_gone() {
    let desk = HubDesk::new();
    let waiter = desk.session("s");
    let _hub = desk.accepted("hub").await;
    desk.request_pull().await;
    wait_for(&desk, &waiter, 42, "deployed").await;
    desk.end(waiter).await;
    for file in ["boards/s.json", "lifelines/s"] {
        File::open(desk.board.path(file))
            .expect(file)
            .set_modified(SystemTime::now() - Duration::from_hours(24))
            .expect("a time that can be set");
    }

    let cleanup = json!({
        "stateDir": desk.board.dir.path(),
        "olderThanSeconds": 0,
        "remove": ["session/s"],
    });
    let reply = desk
        .board
        .post_over_owners_channel("/api/cleanup", &cleanup)
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert!(
        !desk.board.path("boards/s.json").exists(),
        "{}",
        reply.text()
    );
    assert_eq!(
        desk.entry("deploy-example-org-shop-42").await["waiting"],
        Value::Null
    );
}

#[tokio::test]
async fn a_wait_ends_after_fourteen_days_whether_the_queue_is_followed_or_not() {
    for is_following in [true, false] {
        let mut site = FollowedDesk::refreshing_often();
        site.desk.switch_following(is_following);
        let mut site = site.restarted().await;
        site.desk = site.desk.sweeping_every(SWEEP);
        site.gh.answers(42, &json!({"state": "OPEN"}));
        site.gh.answers(43, &json!({"state": "CLOSED"}));
        let hub = site.desk.session("s");
        site.start();

        wait_for(&site.desk, &hub, 42, "deployed").await;
        wait_for(&site.desk, &hub, 43, "merged").await;
        hub.until_typed_count(1).await;
        confirm_all(&site.desk, &hub).await;
        site.advance(A_FORTNIGHT).await;
        hub.until_typed_count(2).await;

        assert_eq!(
            without_marks(&hub.typed()),
            [
                format!("Board: will not be merged: {} (closed)", address(43)),
                format!("Board: no longer waiting after 14 days: {}", address(42)),
            ],
            "following: {is_following}"
        );
        assert_eq!(site.gh.reads().len(), 0, "nothing to follow");
    }
}

#[tokio::test]
async fn a_pull_request_outside_the_queue_is_followed_from_its_merge_to_its_deployment() {
    let mut site = FollowedDesk::refreshing_often();
    serve_merged(&site, "in_progress");
    let hub = site.desk.session("s");
    site.start();

    wait_for(&site.desk, &hub, 42, "deployed").await;
    site.until_taken_in().await;
    until(|| site.reads_of(&runs_address(42)) > 0, "the runs read").await;
    site.until_taken_in().await;
    let deploys = site.desk.deploys().await;
    assert_eq!(deploys["followed"][0]["url"], PULL);
    assert_eq!(deploys["followed"][0]["waiting"][0]["sid"], "s");

    serve_merged(&site, "success");
    site.looks_until("an answer", || !hub.typed().is_empty())
        .await;

    assert_eq!(
        without_marks(&hub.typed()),
        [format!("Board: deployed: {PULL}")]
    );
    assert_eq!(site.desk.stored_queue(), None);
    assert_eq!(site.desk.deploys().await["followed"], Value::Null);
}

#[tokio::test]
async fn a_run_that_takes_back_a_done_of_an_entry_leaves_nothing_typed() {
    let mut site = FollowedDesk::refreshing_often();
    site.desk = site.desk.sweeping_every(SWEEP);
    site.start();
    site.learn().await;
    let hub = site.desk.accepted_for_lines("hub").await;
    let waiter = site.desk.session("s");
    site.serve_unsettled_done(42);
    site.request_from(&hub, 42).await;
    wait_for(&site.desk, &waiter, 42, "deployed").await;
    let finished = format!("Board: finished: {PULL} (deployment {ENTRY})");
    let is_told_finished = || without_marks(&hub.typed()).contains(&finished.as_str());

    let shown = site.until_done(42).await;
    assert_eq!(shown["state"], "requested", "the hub has not said so");
    site.serve_expected_run(42, 90, "in_progress");
    site.looks_again_after(FIVE_MINUTES, &site.next_runs_address(8, 0))
        .await;
    site.until_entry(42, "with its done taken back", |entry| {
        entry["standing"]["kind"] != "done"
    })
    .await;
    site.looks_again(&jobs_address(90)).await;
    site.until_taken_in().await;

    assert!(!is_told_finished(), "{:?}", hub.typed());
    assert_eq!(waiter.typed(), [""; 0]);

    site.serve_expected_run(42, 90, "success");
    site.looks_until("both told", || {
        is_told_finished() && !waiter.typed().is_empty()
    })
    .await;
    assert_eq!(
        without_marks(&waiter.typed()),
        [format!("Board: deployed: {PULL}")]
    );
}

#[tokio::test]
async fn a_run_that_takes_back_a_done_outside_the_queue_leaves_nothing_typed() {
    let mut site = FollowedDesk::refreshing_often();
    site.desk = site.desk.sweeping_every(SWEEP);
    site.start();
    site.learn().await;
    let waiter = site.desk.session("s");
    site.gh
        .answers(42, &json!({"state": "MERGED", "title": "A title"}));
    site.serve_unsettled_done(42);
    wait_for(&site.desk, &waiter, 42, "deployed").await;
    let next_runs = site.next_runs_address(8, 0);
    until(|| site.reads_of(&next_runs) > 0, "the next run looked for").await;

    site.looks_again_after(FIVE_MINUTES, &next_runs).await;
    site.until_taken_in().await;
    assert_eq!(followed_standing(&site).await, "done");
    assert_eq!(waiter.typed(), [""; 0]);
    site.serve_expected_run(42, 90, "in_progress");
    site.looks_again_after(FIVE_MINUTES, &next_runs).await;
    site.looks_again(&jobs_address(90)).await;
    site.until_taken_in().await;
    assert_ne!(followed_standing(&site).await, "done");

    assert_eq!(waiter.typed(), [""; 0]);

    site.serve_expected_run(42, 90, "success");
    site.looks_until("an answer", || !waiter.typed().is_empty())
        .await;
    assert_eq!(
        without_marks(&waiter.typed()),
        [format!("Board: deployed: {PULL}")]
    );
}

#[tokio::test]
async fn a_failure_outside_the_queue_is_typed_once_it_stands() {
    let mut site = FollowedDesk::refreshing_often();
    site.desk = site.desk.sweeping_every(SWEEP);
    serve_merged(&site, "failure");
    let hub = site.desk.session("s");
    site.start();

    wait_for(&site.desk, &hub, 42, "deployed").await;
    until(|| site.reads_of(&runs_address(42)) > 0, "the runs read").await;
    site.advance(FIVE_MINUTES).await;
    until(|| !hub.typed().is_empty(), "an answer").await;

    assert_eq!(
        without_marks(&hub.typed()),
        [format!("Board: will not be deployed: {PULL} (failed)")]
    );
}

#[tokio::test]
async fn a_followed_pull_request_that_is_queued_then_belongs_to_its_entry() {
    let mut site = FollowedDesk::refreshing_often();
    serve_merged(&site, "in_progress");
    let hub = site.desk.session("s");
    site.start();
    wait_for(&site.desk, &hub, 42, "deployed").await;
    until(|| site.reads_of(&runs_address(42)) > 0, "the runs read").await;

    site.request(42).await;
    let entry = site
        .until_entry(42, "waited for", |entry| entry["waiting"][0]["sid"] == "s")
        .await;

    assert_eq!(entry["waiting"][0]["for"], "deployed");
    assert_eq!(site.desk.deploys().await["followed"], Value::Null);
}
