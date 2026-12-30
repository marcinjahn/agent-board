//! The answer that tells the deploy queue.

use super::board::show_title;
use super::{check, replace};
use crate::common::Harness;
use crate::common::deploy_hub::{DeployHub, HubDesk, PULL, done, mark_of};
use serde_json::{Value, json};

const DEPOT: &str = "https://github.com/example-org/depot/pull/7";
const HARBOR: &str = "https://github.com/example-org/harbor/pull/3";
const OFFERED: &str = "https://github.com/example-org/harbor/pull/4";
const RUN: &str = "https://github.com/example-org/shop/actions/runs/9001";
/// The time that stands for every one the server takes from its clock.
const NOW: &str = "2026-03-02T10:00:00.000Z";

/// Puts [`NOW`] in place of every time in the answer.
fn fix_times(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields.iter_mut() {
                let is_time =
                    matches!(name.as_str(), "at" | "since" | "requestedAt" | "finishedAt");
                if is_time && value.is_string() {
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

/// A queue without an entry, an offer or a hub, so that every field shown is one the server always
/// sends.
#[tokio::test]
async fn smallest_deploys() {
    let mut sample = done(&Harness::new().get("/api/deploys").await);

    replace(&mut sample, "/stamp", "stamp-1");
    check("deploys-smallest.ts", "DeploysReply", &sample);
}
