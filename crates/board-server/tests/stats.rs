mod common;

use axum::http::StatusCode;
use common::{Harness, capture_logs, logged};
use serde_json::json;

fn events() -> Vec<serde_json::Value> {
    vec![
        json!({"at": "2026-12-15T10:00:00.000Z", "event": "handed_back", "session": "s", "item": "i", "ref": 1, "kind": "action"}),
        json!({"at": "2026-12-15T10:00:02.500Z", "event": "delivered", "session": "s", "item": "i", "ref": 1, "input": "hand_back", "watcher": "w"}),
        json!({"at": "2026-12-15T10:00:03.000Z", "event": "handed_back", "session": "t", "item": "j", "ref": 2, "kind": "action"}),
    ]
}

#[tokio::test]
async fn stats_count_the_events_of_all_sessions_or_of_one() {
    let board = Harness::new();
    board.write_events(&events());

    let all = board.get("/api/stats").await;
    assert_eq!(all.status, StatusCode::OK);
    let all = all.json();
    assert_eq!(all["since"], "2026-12-15T10:00:00.000Z");
    assert_eq!(all["handBacks"]["count"], 2);
    assert_eq!(all["handBacks"]["delivered"], 1);
    assert_eq!(all["handBacks"]["notDelivered"], 1);
    assert_eq!(
        all["handBacks"]["latencySeconds"],
        json!({"p50": 2.5, "p90": 2.5, "max": 2.5})
    );

    let one = board.get("/api/stats?session=t").await.json();
    assert_eq!(one["since"], "2026-12-15T10:00:03.000Z");
    assert_eq!(one["handBacks"]["count"], 1);
    assert_eq!(one["handBacks"]["delivered"], 0);

    let blank = board.get("/api/stats?session=").await.json();
    assert_eq!(blank["handBacks"]["count"], 2);
}

#[tokio::test]
async fn stats_of_a_state_directory_without_events_are_empty() {
    let board = Harness::new();
    let reply = board.get("/api/stats").await.json();
    assert_eq!(reply["since"], json!(null));
    assert_eq!(reply["handBacks"]["count"], 0);
    assert_eq!(reply["watchers"]["started"], 0);
}

#[tokio::test]
async fn stats_do_not_wait_for_the_board_lock() {
    let board = Harness::new();
    board.write_events(&events());
    // Python serves stats without the lock; the same holds here when a write is under way.
    let body = json!({"title": "x"});
    let write = board.patch("/api/sessions/s", &body);
    let stats = board.get("/api/stats");
    let (write, stats) = tokio::join!(write, stats);
    assert_eq!(write.status, StatusCode::OK);
    assert_eq!(stats.status, StatusCode::OK);
}

#[tokio::test]
async fn an_event_with_a_time_that_is_none_makes_stats_fail_as_an_unexpected_error() {
    capture_logs();
    let board = Harness::new();
    let mut broken = events();
    broken[0]["at"] = json!("yesterday-ish");
    board.write_events(&broken);

    let reply = board.get("/api/stats?session=s").await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        reply.error(),
        "the board server failed on GET /api/stats; see its server.log"
    );
    assert!(
        logged().contains("GET /api/stats failed:\n\"yesterday-ish\" is not an ISO 8601 timestamp"),
        "{}",
        logged()
    );
}

#[tokio::test]
async fn an_event_log_that_cannot_be_read_makes_stats_fail_the_same_way() {
    capture_logs();
    let board = Harness::new();
    std::fs::create_dir(board.path("events.jsonl")).unwrap();
    let reply = board.get("/api/stats").await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        reply.error(),
        "the board server failed on GET /api/stats; see its server.log"
    );
    let log = board.path("events.jsonl");
    assert!(
        logged().contains(&format!(
            "GET /api/stats failed:\ncannot read {}: ",
            log.display()
        )),
        "{}",
        logged()
    );
}
