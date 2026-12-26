//! The answers about push notifications.

use super::{answered, check, replace};
use crate::common::{Harness, Reply};
use axum::body::Body;
use axum::http::{Method, header};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use board_core::listen::ListenAddresses;
use board_server::test_support::PushStandIn;
use serde_json::{Value, json};

const HOST: &str = "board.example";
const ORIGIN: &str = "https://board.example";
const DEVICE: &str = "203.0.113.7";
const SAFARI: &str = "Mozilla/5.0 (iPhone) AppleWebKit/605.1.15 Version/18.0 Safari/604.1";
/// The generator of P-256, a point everybody knows.
const POINT: &str = concat!(
    "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
    "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
);

fn board() -> Harness {
    Harness::with_push(
        |config| config.listen = ListenAddresses::new(Vec::new(), vec![HOST.to_owned()]),
        &PushStandIn::new(),
    )
}

fn subscription() -> Value {
    let point: Vec<u8> = (0..POINT.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&POINT[at..at + 2], 16).expect("hex"))
        .collect();
    json!({
        "endpoint": "https://web.push.apple.com/made-up",
        "keys": {
            "p256dh": URL_SAFE_NO_PAD.encode(point),
            "auth": URL_SAFE_NO_PAD.encode([7; 16]),
        },
    })
}

/// A request of a device, as a proxy on the board's machine passes it on.
async fn from_device(board: &Harness, method: Method, path: &str, body: &Value) -> Reply {
    let request = Harness::request_to(HOST, method, path)
        .header(header::ORIGIN, ORIGIN)
        .header("X-Forwarded-For", DEVICE)
        .header(header::USER_AGENT, SAFARI)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("a request");
    board.send(request).await
}

#[tokio::test]
async fn push_on() {
    let reply = from_device(&board(), Method::GET, "/api/push", &Value::Null).await;

    let mut sample = answered(&reply);
    replace(&mut sample, "/publicKey", "the-public-key");
    check("push-on.ts", "PushReply", &sample);
}

#[tokio::test]
async fn push_off() {
    let sample = answered(&Harness::new().get("/api/push").await);
    check("push-off.ts", "PushReply", &sample);
}

#[tokio::test]
async fn push_subscription_and_checks() {
    let board = board();
    let checks = "/api/push/subscriptions/check";
    let asked = json!({"endpoint": subscription()["endpoint"]});

    let sample = answered(&from_device(&board, Method::POST, checks, &asked).await);
    check("push-not-held.ts", "PushCheckReply", &sample);

    let path = "/api/push/subscriptions";
    let mut sample = answered(&from_device(&board, Method::POST, path, &subscription()).await);
    replace(&mut sample, "/id", "subscription-1");
    check("push-subscription.ts", "PushSubscriptionReply", &sample);

    let mut sample = answered(&from_device(&board, Method::POST, checks, &asked).await);
    replace(&mut sample, "/id", "subscription-1");
    check("push-held.ts", "PushCheckReply", &sample);
}
