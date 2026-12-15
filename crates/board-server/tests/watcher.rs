mod common;

use axum::http::StatusCode;
use common::Harness;
use serde_json::{Value, json};

fn board_with(items: &Value) -> Value {
    json!({
        "version": 1,
        "seq": 10,
        "session": {"title": "S", "updatedAt": "2026-12-15T10:00:00Z"},
        "items": items,
        "deliveries": {},
    })
}

fn answered_decision() -> Value {
    json!({"pick": {
        "kind": "decision",
        "status": "open",
        "user": {"answer": "A", "at": "2026-12-15T10:00:00Z", "seq": 3},
    }})
}

fn harness_with(items: &Value) -> Harness {
    let board = Harness::new();
    board.write_board("s", &board_with(items));
    board
}

fn named<'a>(events: &'a [Value], name: &str) -> Vec<&'a Value> {
    events
        .iter()
        .filter(|event| event["event"] == name)
        .collect()
}

#[tokio::test]
async fn a_watcher_is_given_what_was_handed_back_at_once() {
    let board = harness_with(&answered_decision());
    let reply = board
        .post(
            "/api/sessions/s/input",
            &json!({"watcher": "w1", "start": true, "pid": 42, "wait": 5}),
        )
        .await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.text(),
        r#"{"handedBack": [{"id": "pick", "answer": "A"}], "requests": [], "watching": 1, "wait": 5}"#
    );
    let stored = board.read_board("s");
    assert_eq!(stored["watcher"], "w1");
    assert_eq!(stored["deliveries"]["pick"]["count"], 1);

    let events = board.events();
    let started = named(&events, "watcher_started");
    assert_eq!(started.len(), 1);
    assert_eq!(
        (
            &started[0]["session"],
            &started[0]["watcher"],
            &started[0]["pid"]
        ),
        (&json!("s"), &json!("w1"), &json!(42))
    );
    let delivered = named(&events, "delivered");
    assert_eq!(delivered.len(), 1);
    assert_eq!(delivered[0]["watcher"], "w1");
}

#[tokio::test]
async fn a_watcher_without_a_wait_is_answered_at_once_without_one() {
    let board = harness_with(&json!({"pick": {"kind": "decision", "status": "open"}}));
    let reply = board
        .post("/api/sessions/s/input", &json!({"watcher": "w1"}))
        .await;
    assert_eq!(
        reply.text(),
        r#"{"handedBack": [], "requests": [], "watching": 1}"#
    );
    assert!(board.events().is_empty(), "only a start is recorded");
}

#[tokio::test]
async fn a_replaced_watcher_is_told_it_was_superseded() {
    let board = harness_with(&answered_decision());
    for watcher in ["w1", "w2"] {
        board
            .post(
                "/api/sessions/s/input",
                &json!({"watcher": watcher, "start": true}),
            )
            .await;
    }

    let again = board
        .post(
            "/api/sessions/s/input",
            &json!({"watcher": "w1", "start": true, "wait": 3}),
        )
        .await;
    assert_eq!(
        again.text(),
        r#"{"handedBack": [], "requests": [], "watching": 0, "superseded": true, "wait": 3}"#
    );
    let stored = board.read_board("s");
    assert_eq!(stored["watcher"], "w2");
    assert_eq!(stored["superseded"], json!(["w1"]));
    assert_eq!(named(&board.events(), "watcher_started").len(), 3);
}

#[tokio::test]
async fn a_watcher_must_name_itself() {
    let board = Harness::new();
    for body in [
        json!({}),
        json!({"wait": 1}),
        json!({"watcher": ""}),
        json!({"watcher": 7, "start": true}),
    ] {
        let reply = board.post("/api/sessions/s/input", &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(reply.error(), "name the watcher in `watcher`");
    }
}

#[tokio::test]
async fn a_session_without_a_board_is_not_found_but_its_watcher_start_is_recorded() {
    let board = Harness::new();
    let reply = board
        .post(
            "/api/sessions/s/input",
            &json!({"watcher": "w1", "start": true}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(
        reply.error(),
        "session s has no board yet; create it with `session-board session`"
    );
    assert_eq!(named(&board.events(), "watcher_started").len(), 1);
}

#[tokio::test]
async fn the_granted_wait_is_echoed_capped_with_its_type_kept() {
    let board = harness_with(&answered_decision());
    for (asked, granted) in [
        (json!(2), Some(json!(2))),
        (json!(1.5), Some(json!(1.5))),
        (json!(30.0), Some(json!(30.0))),
        (json!(45), Some(json!(30))),
        (json!(99.5), Some(json!(30))),
        (json!(0), None),
        (json!(-3), None),
        (json!(true), None),
        (json!("10"), None),
    ] {
        let reply = board
            .post(
                "/api/sessions/s/input",
                &json!({"watcher": "w1", "wait": asked}),
            )
            .await;
        assert_eq!(reply.json().get("wait"), granted.as_ref(), "{asked}");
    }
    let echoed = board
        .post(
            "/api/sessions/s/input",
            &json!({"watcher": "w1", "wait": 30.0}),
        )
        .await;
    assert!(
        echoed.text().ends_with(r#""wait": 30.0}"#),
        "{}",
        echoed.text()
    );
}

#[tokio::test]
async fn a_watcher_that_handed_back_settles_its_deliveries_as_reported() {
    let board = harness_with(&answered_decision());
    board
        .post(
            "/api/sessions/s/input",
            &json!({"watcher": "w1", "start": true}),
        )
        .await;

    let reply = board
        .post(
            "/api/sessions/s/watchers/w1/ended",
            &json!({"reason": "handed_back", "detail": "woke it"}),
        )
        .await;
    assert_eq!((reply.status, reply.text()), (StatusCode::OK, "{}"));
    assert_eq!(
        board.read_board("s")["deliveries"]["pick"]["outcome"],
        "reported"
    );
    let events = board.events();
    let ended = named(&events, "watcher_ended");
    assert_eq!(ended.len(), 1);
    assert_eq!(
        (
            &ended[0]["watcher"],
            &ended[0]["reason"],
            &ended[0]["detail"]
        ),
        (&json!("w1"), &json!("handed_back"), &json!("woke it"))
    );
    let session = board.get("/api/sessions/s").await.json();
    assert_eq!(session["listening"], false);
}

#[tokio::test]
async fn a_watcher_that_ended_without_reporting_loses_its_deliveries() {
    for reason in ["nothing_left", "superseded", "error", "signal"] {
        let board = harness_with(&answered_decision());
        board
            .post(
                "/api/sessions/s/input",
                &json!({"watcher": "w1", "start": true}),
            )
            .await;

        let reply = board
            .post(
                "/api/sessions/s/watchers/w1/ended",
                &json!({"reason": reason}),
            )
            .await;
        assert_eq!(
            (reply.status, reply.text()),
            (StatusCode::OK, "{}"),
            "{reason}"
        );
        let delivery = &board.read_board("s")["deliveries"]["pick"];
        assert_eq!(delivery["outcome"], "lost", "{reason}");
        assert_eq!(delivery["count"], 0, "{reason}");
        assert_eq!(named(&board.events(), "watcher_ended")[0]["detail"], "");
    }
}

#[tokio::test]
async fn an_unknown_end_reason_is_refused() {
    let board = harness_with(&answered_decision());
    for body in [json!({}), json!({"reason": "bored"}), json!({"reason": 1})] {
        let reply = board.post("/api/sessions/s/watchers/w1/ended", &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(
            reply.error(),
            "reason must be one of handed_back, requested, nothing_left, superseded, error, signal"
        );
    }
    assert!(board.events().is_empty(), "a refused end is not recorded");
}

#[tokio::test]
async fn the_end_of_a_watcher_on_a_session_without_a_board_is_recorded() {
    let board = Harness::new();
    let reply = board
        .post(
            "/api/sessions/s/watchers/w1/ended",
            &json!({"reason": "error", "detail": {"code": 7}}),
        )
        .await;
    assert_eq!((reply.status, reply.text()), (StatusCode::OK, "{}"));
    let events = board.events();
    let ended = named(&events, "watcher_ended");
    assert_eq!(ended[0]["detail"], "{'code': 7}");
}

#[tokio::test]
async fn only_the_end_of_the_current_watcher_stops_the_session_listening() {
    let board = harness_with(&answered_decision());
    board
        .post(
            "/api/sessions/s/input",
            &json!({"watcher": "w2", "start": true}),
        )
        .await;

    board
        .post(
            "/api/sessions/s/watchers/w1/ended",
            &json!({"reason": "error"}),
        )
        .await;
    assert_eq!(board.get("/api/sessions/s").await.json()["listening"], true);
}
