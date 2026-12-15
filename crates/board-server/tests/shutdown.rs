mod common;

use axum::http::StatusCode;
use common::Harness;
use serde_json::json;

#[tokio::test]
async fn shutdown_answers_first_and_then_fires_the_handle() {
    let board = Harness::new();
    let handle = board.app.shutdown().clone();
    assert!(!handle.is_cancelled());

    let reply = board.post("/api/shutdown", &json!({})).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.text(), r#"{"stopping": true}"#);
    assert!(handle.is_cancelled());
    tokio::time::timeout(std::time::Duration::from_secs(5), handle.cancelled())
        .await
        .expect("the handle fires");
}

#[tokio::test]
async fn the_clones_of_the_application_share_the_handle() {
    let board = Harness::new();
    let clone = board.app.clone();
    board.post("/api/shutdown", &json!({})).await;
    assert!(clone.shutdown().is_cancelled());
}
