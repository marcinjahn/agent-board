mod common;

use axum::http::StatusCode;
use common::Harness;
use serde_json::json;

const PULL: &str = "https://github.com/acmegroup/shop/pull/42";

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
async fn without_a_hub_that_listens_a_request_is_a_503() {
    let board = Harness::new();
    board.write_board(
        "hub",
        &json!({
            "version": 1, "seq": 1, "session": {"acceptsDeployRequests": true},
            "items": {}, "deliveries": {},
        }),
    );
    let reply = board
        .post("/api/deploy-requests", &json!({"url": PULL}))
        .await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        reply.error(),
        "no deploy hub is listening; start one with /deploy-hub"
    );
    assert_eq!(board.events()[0]["outcome"], "refused");
    assert_eq!(board.events()[0]["status"], 503);
}

#[tokio::test]
async fn the_status_of_a_pull_request_names_the_board_that_holds_it() {
    let board = Harness::new();
    board.write_board(
        "hub",
        &json!({
            "version": 1, "seq": 5, "session": {},
            "items": {"deploy-shop-42": {
                "kind": "deploy", "status": "open", "deployState": "requested",
                "url": PULL, "seq": 5, "requestSeq": 5,
            }},
            "deliveries": {},
        }),
    );
    let reply = board.get(&format!("/api/deploy-requests?url={PULL}")).await;
    assert_eq!(reply.status, StatusCode::OK);
    let status = reply.json();
    assert_eq!(status["session"], "hub");
    assert_eq!(status["item"]["id"], "deploy-shop-42");
    assert_eq!(status["hubListening"], false);
}
