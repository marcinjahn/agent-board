use crate::common::Harness;
use crate::common::deploy_hub::{self, ENTRY, HubDesk, assert_refused, write_board_into};
use axum::http::StatusCode;
use serde_json::{Value, json};

const PULL: &str = "https://github.com/acmegroup/shop/pull/42";
const NO_HUB: &str = "no deploy hub runs and the board cannot start one: \
    AGENT_BOARD_DEPLOY_HUB_DIRECTORY is not set; start one with /deploy-hub in a launched session";

#[tokio::test]
async fn a_request_for_something_that_is_no_pull_request_is_refused_and_recorded() {
    let board = Harness::new();
    let reply = board
        .post(
            "/api/deploy-requests",
            &json!({"url": "https://example.com"}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(reply.error(), "expected the URL of a GitHub pull request");

    let missing = board.post("/api/deploy-requests", &json!({})).await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);

    let events = board.events();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["event"], "deploy_requested");
    assert_eq!(events[0]["url"], "https://example.com");
    assert_eq!(events[0]["outcome"], "refused");
    assert_eq!(events[0]["status"], 400);
    assert_eq!(events[1]["url"], json!(null));
}

#[tokio::test]
async fn a_pull_request_of_another_owner_is_a_403() {
    let board = Harness::new();
    let reply = board
        .post(
            "/api/deploy-requests",
            &json!({"url": "https://github.com/someone/shop/pull/1"}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(
        reply.error(),
        "deploy requests are not taken for repositories of someone"
    );

    let status = board
        .get("/api/deploy-requests?url=https://github.com/someone/shop/pull/1")
        .await;
    assert_eq!(status.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn owners_come_from_the_configuration() {
    let board = Harness::with_config(|config| {
        config.deploy_owners = ["someone".to_owned()].into();
    });
    let reply = board
        .post("/api/deploy-requests", &json!({"url": PULL}))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(
        reply.error(),
        "deploy requests are not taken for repositories of acmegroup"
    );
}

#[tokio::test]
async fn a_request_that_no_running_hub_takes_is_a_503_and_waits_in_the_queue() {
    let desk = HubDesk::over(|state| {
        let ended_hub = json!({
            "version": 1, "seq": 1, "session": {"views": ["deployments"]},
            "items": {}, "deliveries": {},
        });
        write_board_into(state, "hub", &ended_hub);
    });

    for _ in 0..2 {
        let reply = desk.request(&json!({"url": deploy_hub::PULL})).await;
        assert_refused(&reply, StatusCode::SERVICE_UNAVAILABLE, NO_HUB);
    }

    assert_eq!(desk.told(&["deploy"]), ["deploy_queued"]);
    let entry = desk.entry(ENTRY).await;
    assert_eq!(entry["state"], "requested");
    assert_eq!(entry["waits"], "needs_hub");
}

/// A server that found, on a board, a row for [`PULL`] in state `requested` with a delivery.
fn carried_over(delivery: &Value) -> Harness {
    let row = json!({
        "version": 1, "seq": 5, "session": {},
        "items": {"deploy-shop-42": {
            "kind": "deploy", "status": "open", "deployState": "requested",
            "url": PULL, "seq": 5, "requestSeq": 5,
        }},
        "deliveries": {"deploy-shop-42#request": delivery},
    });
    Harness::with_config(|config| write_board_into(&config.state_dir, "hub", &row))
}

#[tokio::test]
async fn the_status_of_a_pull_request_names_the_board_that_holds_it() {
    let board = carried_over(&json!({"ref": 5, "confirmed": false}));
    let reply = board.get(&format!("/api/deploy-requests?url={PULL}")).await;
    assert_eq!(reply.status, StatusCode::OK);
    let status = reply.json();
    assert_eq!(status["session"], "hub");
    assert_eq!(status["item"]["id"], "deploy-shop-42");
    assert_eq!(status["hubListening"], false);
}

#[tokio::test]
async fn the_status_tells_how_far_a_typed_request_got() {
    for (typed, confirmed, shown) in [
        ("sent", false, "unconfirmed"),
        ("failed", false, "failed"),
        ("sent", true, "delivered"),
    ] {
        let board = carried_over(&json!({
            "ref": 5, "confirmed": confirmed, "typed": typed, "typedAt": 1.0,
        }));

        let path = format!("/api/deploy-requests?url={PULL}");
        let status = board.get(&path).await.json();

        assert_eq!(status["item"]["typed"], shown);
        assert_eq!(status["item"]["deployState"], "requested");
        let session = board.get("/api/sessions/hub").await.json();
        assert_eq!(status["item"], session["items"][0], "{shown}");
    }
}

#[tokio::test]
async fn a_request_is_not_mistaken_for_the_row_of_another_owner() {
    let desk = HubDesk::over(|state| {
        let row = json!({
            "version": 1, "seq": 5, "session": {},
            "items": {"deploy-shop-42": {
                "kind": "deploy", "status": "open", "deployState": "failed",
                "url": "https://github.com/another-org/shop/pull/42", "seq": 5,
            }},
            "deliveries": {},
        });
        write_board_into(state, "old", &row);
    });
    let _hub = desk.accepted("hub").await;

    let requested = desk.request_pull().await;

    assert_eq!(requested["item"]["id"], ENTRY);
    assert_eq!(requested["session"], "hub");
    let other = desk.entry("deploy-shop-42").await;
    assert_eq!(
        (&other["owner"], &other["state"]),
        (&json!("another-org"), &json!("failed"))
    );
}
