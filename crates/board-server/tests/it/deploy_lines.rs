//! The lines typed into the deploy hub about what GitHub says of its entries.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{Value, json};

use crate::common::deploy_hub::{ENTRY, PULL, mark_of, until, without_marks};
use crate::common::followed_desk::{FollowedDesk, pull_address, run_url, runs_address};

fn line(what: &str, url: &str) -> String {
    format!("Board: {what}: {url} (deployment {ENTRY})")
}

fn ready_to_merge() -> Value {
    json!({
        "state": "OPEN", "isDraft": false, "reviewDecision": "", "statusCheckRollup": [],
    })
}

fn draft() -> Value {
    json!({
        "state": "OPEN", "isDraft": true, "reviewDecision": "", "statusCheckRollup": [],
    })
}

/// The state of the entry's line of the kind.
fn state_of<'a>(entry: &'a Value, kind: &str) -> &'a Value {
    entry["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|line| line["kind"] == kind)
        .map_or(&Value::Null, |line| &line["state"])
}

/// The names of all members of all objects in the file.
fn member_names(file: Option<String>) -> BTreeSet<String> {
    fn collect(value: &Value, names: &mut BTreeSet<String>) {
        match value {
            Value::Object(fields) => {
                for (name, value) in fields {
                    names.insert(name.clone());
                    collect(value, names);
                }
            }
            Value::Array(values) => values.iter().for_each(|value| collect(value, names)),
            _ => {}
        }
    }
    // A file that is missing or is no JSON has no names, which no expected set is.
    let content = file.and_then(|file| serde_json::from_str(&file).ok());
    let mut names = BTreeSet::new();
    collect(&content.unwrap_or(Value::Null), &mut names);
    names
}

fn names(listed: &str) -> BTreeSet<String> {
    listed.split_whitespace().map(str::to_owned).collect()
}

#[tokio::test]
async fn a_line_is_typed_once_confirmed_and_kept_over_a_restart() {
    let mut site = FollowedDesk::refreshing_often();
    site.start();
    let hub = site.desk.accepted_for_lines("hub").await;
    site.serve_pull(42, None);
    site.request_from(&hub, 42).await;

    site.gh.answers(42, &ready_to_merge());
    let typed = hub.until_typed_count(2).await;
    assert_eq!(without_marks(&typed)[1], line("ready to merge", PULL));
    site.desk.prompt(&hub, &[mark_of(&typed[1])]).await;

    site.serve_pull(42, Some(0));
    site.serve_runs(42, &[site.run(8, 8, 42, "waiting")]);
    let jobs = [
        site.job(1, "Build", "success"),
        site.job(2, "Ship", "waiting"),
    ];
    site.serve_jobs(8, &jobs);
    site.serve_gate(8, "production");
    site.looks_again(&pull_address(42)).await;
    let typed = hub.until_typed_count(3).await;
    assert_eq!(without_marks(&typed)[2], line("gate waiting", &run_url(8)));

    let mut site = site.restarted().await;
    site.start();
    site.advance(Duration::from_mins(10)).await;
    site.looks_again(&runs_address(42)).await;
    assert_eq!(hub.typed().len(), 3, "not typed again by itself");
    let entry = site.desk.entry(ENTRY).await;
    assert_eq!(state_of(&entry, "ready_to_merge"), "confirmed");
    assert_ne!(state_of(&entry, "gate_waiting"), "confirmed");

    site.desk.press("resend", &json!({})).await;
    let typed = hub.until_typed_count(4).await;
    assert_eq!(typed[3], typed[2]);
    site.desk.prompt(&hub, &[mark_of(&typed[3])]).await;
    let entry = site.desk.entry(ENTRY).await;
    assert_eq!(state_of(&entry, "gate_waiting"), "confirmed");

    // Neither file has a member for what the lines are about.
    let queue = "at declared entries hub id kind lastHub lines number order owner progress queue \
                 readsNotes ref repo requestedAt requestedBy runs sentAt seq sid signals since \
                 state stateSince title updatedAt url version";
    assert_eq!(member_names(site.desk.stored_queue()), names(queue));
    let readings = "at attachedBy attempt base branch commit contains counts createdAt \
                    deploy-example-org-shop-42 differsSince entries environment event finishedAt \
                    gates grewAt hasRun hasTaught hasWaited id isAmbiguous isFirst jobs \
                    jobsAreFinal key lookedAt marks merge name nextRuns number owner pull \
                    questions read readAt readings repository request requestedAt run runs \
                    startedAt state templates version workflow";
    assert_eq!(member_names(site.stored_readings()), names(readings));
}

#[tokio::test]
async fn a_hub_that_does_not_take_the_lines_is_typed_none() {
    let mut site = FollowedDesk::refreshing_often();
    site.start();
    let hub = site.desk.accepted("hub").await;
    site.serve_pull(42, None);
    site.request_from(&hub, 42).await;

    site.gh.answers(42, &ready_to_merge());
    site.gh.rounds_pass(42).await;

    assert_eq!(hub.typed().len(), 1);
    let answer = site.desk.deploys().await;
    assert_eq!(answer["hub"].get("lines"), None);
    assert_eq!(answer["entries"][0].get("needs"), None);
}

#[tokio::test]
async fn an_entry_of_an_ended_session_is_read_and_told_to_a_later_hub() {
    let mut site = FollowedDesk::refreshing_often();
    site.start();
    let offer = json!({"cart": {
        "kind": "pr", "status": "open", "title": "Add a cart", "url": PULL, "deployReady": true,
    }});
    let shop = site.desk.session_with("shop", &offer);
    site.desk.end(shop).await;
    site.serve_pull(42, None);
    // There is no hub to tell, so the request is refused, and the entry stays.
    site.desk.request(&json!({"url": PULL})).await;

    site.gh.answers(42, &ready_to_merge());
    site.until_entry(42, "ready without a hub", |entry| {
        entry["needs"] == "ready_to_merge"
    })
    .await;
    assert_eq!(site.desk.deploys().await["hub"]["needing"], 1);

    let hub = site.desk.accepted_for_lines("hub").await;
    let ready = line("ready to merge", PULL);
    until("told what stands", || {
        without_marks(&hub.typed()).contains(&ready.as_str())
    })
    .await;
}

#[tokio::test]
async fn a_hub_that_was_cleared_is_typed_only_what_is_new() {
    let mut site = FollowedDesk::refreshing_often();
    site.start();
    let hub = site.desk.accepted_for_lines("hub").await;
    site.serve_pull(42, None);
    site.request_from(&hub, 42).await;
    site.gh.answers(42, &ready_to_merge());
    let typed = hub.until_typed_count(2).await;
    site.desk.prompt(&hub, &[mark_of(&typed[1])]).await;

    let hub = site.desk.clear(hub, "after").await;
    site.gh.rounds_pass(42).await;
    assert_eq!(site.desk.deploys().await["hub"]["lines"], true);
    assert_eq!(hub.typed().len(), 2);

    site.gh.answers(42, &draft());
    site.gh.rounds_pass(42).await;
    site.gh.answers(42, &ready_to_merge());
    let typed = hub.until_typed_count(3).await;
    assert_eq!(without_marks(&typed)[2], line("ready to merge", PULL));
}
