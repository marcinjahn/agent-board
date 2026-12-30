//! Subscribing devices to push notifications and managing the subscriptions, over the API.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::net::SocketAddr;
use std::time::Duration;

use crate::common::{Harness, PORT, Reply, capture_logs, logged};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use board_core::config::{Config, PushNotifications, PushOff};
use board_core::listen::ListenAddresses;
use board_desktop::presence::Presence;
use board_server::test_support::PushStandIn;
use serde_json::{Value, json};

const PROXY_NAME: &str = "mypc.tail1234.ts.net";
const ORIGIN: &str = "https://mypc.tail1234.ts.net";
/// An address of a range kept for documentation, which no machine has.
const DEVICE: &str = "192.0.2.7";
const SAFARI: &str = "Mozilla/5.0 (iPhone) AppleWebKit/605.1.15 Version/18.0 Safari/604.1";
/// The generator of P-256, a point everybody knows.
const POINT: &str = concat!(
    "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
    "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
);
const SECRET: &str = "secret-token";

const SUBSCRIPTIONS: &str = "/api/push/subscriptions";
const CHECK: &str = "/api/push/subscriptions/check";
const FORGET: &str = "/api/push/subscriptions/forget";
const REMOVE: &str = "/api/push/subscriptions/remove";
const HOST_STATE: &str = "/api/push/host";
const TEST: &str = "/api/push/test";

const THIS_COMPUTER: &str =
    "this computer cannot be subscribed: open the board on the device that is to be notified";
const OWN_BROWSER: &str =
    "this browser runs on the board's own computer, which cannot be subscribed";
const UNREADABLE_FORWARDING: &str =
    "the X-Forwarded-For header cannot be read, so this device cannot be subscribed";
const WRONG_ORIGIN: &str = "open the board at its https address to subscribe this device";
const OTHER_NAME: &str = "the page's Origin is not at the name the request was sent to";
const HOST_ONLY: &str = "push subscriptions are managed only on this machine";
const OFF: &str = "push notifications are off: the setting is not on";

fn p256dh() -> String {
    let point: Vec<u8> = (0..POINT.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&POINT[at..at + 2], 16).expect("hex"))
        .collect();
    URL_SAFE_NO_PAD.encode(point)
}

fn auth() -> String {
    URL_SAFE_NO_PAD.encode([7; 16])
}

fn endpoint(number: usize) -> String {
    format!("https://web.push.apple.com/{SECRET}-{number}")
}

fn subscription(number: usize) -> Value {
    json!({"endpoint": endpoint(number), "keys": {"p256dh": p256dh(), "auth": auth()}})
}

fn listen(config: &mut Config) {
    config.listen = ListenAddresses::new(
        vec!["192.168.1.5".parse().expect("an address")],
        vec!["pc.lan".to_owned(), PROXY_NAME.to_owned()],
    );
}

fn board(stand_in: &PushStandIn) -> Harness {
    Harness::with_push(listen, stand_in)
}

/// A request as a proxy on the board's machine passes it on, with `headers` for what the device
/// and the proxy send.
async fn request(
    harness: &Harness,
    method: Method,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Reply {
    let mut request = Harness::request_to(host, method, path);
    for &(name, value) in headers {
        request = request.header(name, value);
    }
    let body = match body {
        Some(body) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    harness.send(request.body(body).expect("request")).await
}

async fn from_device(harness: &Harness, path: &str, body: &Value) -> Reply {
    let headers = [
        ("Origin", ORIGIN),
        ("X-Forwarded-For", DEVICE),
        ("User-Agent", SAFARI),
    ];
    request(
        harness,
        Method::POST,
        PROXY_NAME,
        path,
        &headers,
        Some(body),
    )
    .await
}

async fn subscribe(harness: &Harness, number: usize) -> String {
    let reply = from_device(harness, SUBSCRIPTIONS, &subscription(number)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    reply.json()["id"].as_str().expect("an id").to_owned()
}

async fn held(harness: &Harness) -> Vec<Value> {
    let reply = harness.get(HOST_STATE).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    reply.json()["subscriptions"]
        .as_array()
        .expect("a list")
        .clone()
}

fn assert_refused(reply: &Reply, status: StatusCode, sentence: &str) {
    assert_eq!((reply.status, reply.error()), (status, sentence.to_owned()));
}

fn assert_tells_no_secret(text: &str) {
    for secret in [SECRET.to_owned(), p256dh(), auth()] {
        assert!(!text.contains(&secret), "{text}");
    }
}

#[tokio::test]
async fn this_machine_is_told_that_push_is_on_and_that_it_cannot_subscribe() {
    let harness = board(&PushStandIn::new());

    let reply = harness.get("/api/push").await.json();

    assert_eq!(reply["on"], true);
    assert_eq!(reply["maySubscribe"], false);
    assert_eq!(reply["reasonNot"], THIS_COMPUTER);
    let key = reply["publicKey"].as_str().expect("a key");
    assert_eq!(URL_SAFE_NO_PAD.decode(key).expect("base64url").len(), 65);
    assert_eq!(harness.get("/api/push").await.json()["publicKey"], key);
}

#[tokio::test]
async fn a_page_may_subscribe_at_a_configured_name_and_not_at_an_address() {
    let harness = board(&PushStandIn::new());
    let at_port = format!("pc.lan:{PORT}");
    let address = format!("192.168.1.5:{PORT}");
    let forwarded = [("X-Forwarded-For", DEVICE)];

    for host in ["pc.lan", at_port.as_str()] {
        let reply = request(&harness, Method::GET, host, "/api/push", &forwarded, None).await;
        assert_eq!(reply.json()["maySubscribe"], true, "{host}");
        assert_eq!(reply.json().get("reasonNot"), None, "{host}");
    }
    let reply = request(&harness, Method::GET, &address, "/api/push", &[], None).await;
    assert_eq!(reply.json()["maySubscribe"], false);
    assert_eq!(reply.json()["reasonNot"], WRONG_ORIGIN);
}

#[tokio::test]
async fn a_device_subscribes_and_this_machine_sees_it_without_its_secrets() {
    let harness = board(&PushStandIn::new());

    let id = subscribe(&harness, 1).await;

    let reply = harness.get(HOST_STATE).await;
    assert_tells_no_secret(reply.text());
    let listed = &reply.json()["subscriptions"][0];
    assert_eq!(listed["id"], id.as_str());
    assert_eq!(listed["service"], "web.push.apple.com");
    assert_eq!(listed["browser"], "safari");
    assert_eq!(listed["origin"], ORIGIN);
    assert_eq!(listed["needsYou"], true);
    assert_eq!(listed["turnEnded"], false);
    assert_eq!(listed["reports"], true);
    assert_eq!(listed["lastSend"], Value::Null);
    assert!(listed["createdAt"].is_string());
}

/// The name a request is made to, its headers, and the reason it is refused.
type Refused<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str);

#[tokio::test]
async fn a_caller_that_cannot_be_subscribed_is_told_why() {
    let harness = board(&PushStandIn::new());
    let origin = ("Origin", ORIGIN);
    let loopback = format!("127.0.0.1:{PORT}");
    let cases: [Refused; 12] = [
        (&loopback, vec![origin], THIS_COMPUTER),
        (
            PROXY_NAME,
            vec![origin, ("X-Forwarded-For", "127.0.0.1")],
            OWN_BROWSER,
        ),
        (
            PROXY_NAME,
            vec![origin, ("X-Forwarded-For", "::ffff:127.0.0.1")],
            OWN_BROWSER,
        ),
        // A socket can be bound to it, as to any address of this machine.
        (
            PROXY_NAME,
            vec![origin, ("X-Forwarded-For", "0.0.0.0")],
            OWN_BROWSER,
        ),
        (
            PROXY_NAME,
            vec![origin, ("X-Forwarded-For", "192.0.2.7, ::1")],
            OWN_BROWSER,
        ),
        (
            PROXY_NAME,
            vec![
                origin,
                ("X-Forwarded-For", DEVICE),
                ("X-Forwarded-For", "127.0.0.1"),
            ],
            OWN_BROWSER,
        ),
        (
            PROXY_NAME,
            vec![origin, ("X-Forwarded-For", "nonsense")],
            UNREADABLE_FORWARDING,
        ),
        (PROXY_NAME, vec![("X-Forwarded-For", DEVICE)], WRONG_ORIGIN),
        (
            PROXY_NAME,
            vec![("Origin", "https://stranger.test")],
            WRONG_ORIGIN,
        ),
        (
            PROXY_NAME,
            vec![("Origin", "http://mypc.tail1234.ts.net")],
            WRONG_ORIGIN,
        ),
        (
            "pc.lan",
            vec![("Origin", "https://192.168.1.5")],
            WRONG_ORIGIN,
        ),
        ("pc.lan", vec![origin], OTHER_NAME),
    ];

    for (host, headers, sentence) in cases {
        let body = subscription(1);
        let reply = request(
            &harness,
            Method::POST,
            host,
            SUBSCRIPTIONS,
            &headers,
            Some(&body),
        )
        .await;
        assert_eq!(
            (reply.status, reply.error()),
            (StatusCode::FORBIDDEN, sentence.to_owned()),
            "{host} {headers:?}"
        );
    }
    assert_eq!(held(&harness).await, Vec::<Value>::new());
}

#[tokio::test]
async fn an_endpoint_or_keys_that_are_not_acceptable_are_refused() {
    let harness = board(&PushStandIn::new());
    let with = |field: &str, value: Value| {
        let mut body = subscription(1);
        body[field] = value;
        body
    };
    let cases = [
        (
            with(
                "endpoint",
                json!(format!("https://push.example.test/{SECRET}")),
            ),
            "the endpoint is not at a push service the board sends to",
        ),
        (
            with("keys", json!({"p256dh": "AAAA", "auth": auth()})),
            "the p256dh key is not an uncompressed point of the P-256 curve in base64url",
        ),
        (
            with("keys", json!({"p256dh": p256dh(), "auth": "AAAA"})),
            "the auth secret is not 16 bytes in base64url",
        ),
        (
            with("keys", json!(format!("{SECRET} {}", auth()))),
            "not a push subscription: send endpoint, and keys with p256dh and auth",
        ),
    ];

    for (body, sentence) in cases {
        let reply = from_device(&harness, SUBSCRIPTIONS, &body).await;
        assert_refused(&reply, StatusCode::BAD_REQUEST, sentence);
        assert_tells_no_secret(reply.text());
    }
    assert_eq!(held(&harness).await, Vec::<Value>::new());
}

#[tokio::test]
async fn an_endpoint_stored_again_keeps_its_id_and_takes_the_new_switches() {
    let harness = board(&PushStandIn::new());
    let mut body = subscription(1);
    body["turnEnded"] = json!(true);
    let first = from_device(&harness, SUBSCRIPTIONS, &body).await.json();

    let id = subscribe(&harness, 1).await;

    assert_eq!(first["id"], id.as_str());
    let listed = held(&harness).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["turnEnded"], false);
}

#[tokio::test]
async fn a_ninth_device_is_refused_while_a_held_one_can_subscribe_again() {
    let harness = board(&PushStandIn::new());
    let mut ids = BTreeSet::new();
    for number in 0..8 {
        ids.insert(subscribe(&harness, number).await);
    }

    let reply = from_device(&harness, SUBSCRIPTIONS, &subscription(8)).await;

    assert_refused(
        &reply,
        StatusCode::CONFLICT,
        "8 devices are subscribed already, which is the most the board holds; remove one with \
         `agent-board push remove`",
    );
    assert!(ids.contains(&subscribe(&harness, 3).await));
    assert_eq!(held(&harness).await.len(), 8);
}

#[tokio::test]
async fn a_device_checks_its_subscription_and_changes_its_switches() {
    let harness = board(&PushStandIn::new());
    let id = subscribe(&harness, 1).await;
    let named = json!({"endpoint": endpoint(1)});

    let unchanged = from_device(&harness, CHECK, &named).await;
    assert_eq!(
        unchanged.json(),
        json!({"held": true, "id": id, "needsYou": true, "turnEnded": false, "reports": true})
    );

    let change = json!({"endpoint": endpoint(1), "turnEnded": true});
    let changed = from_device(&harness, CHECK, &change).await;
    assert_eq!(changed.json()["needsYou"], true);
    assert_eq!(changed.json()["turnEnded"], true);
    assert_eq!(changed.json()["reports"], true);
    assert_eq!(
        from_device(&harness, CHECK, &named).await.json(),
        changed.json()
    );
    assert_tells_no_secret(changed.text());

    let unknown = json!({"endpoint": endpoint(2), "needsYou": false});
    let reply = from_device(&harness, CHECK, &unknown).await;
    assert_eq!(reply.json(), json!({"held": false}));
}

#[tokio::test]
async fn a_device_switches_reports_off_when_it_subscribes_and_on_later() {
    let harness = board(&PushStandIn::new());
    let mut body = subscription(1);
    body["reports"] = json!(false);
    from_device(&harness, SUBSCRIPTIONS, &body).await;
    assert_eq!(held(&harness).await[0]["reports"], false);

    let change = json!({"endpoint": endpoint(1), "reports": true});
    let changed = from_device(&harness, CHECK, &change).await.json();

    assert_eq!(changed["reports"], true);
    assert_eq!(changed["needsYou"], true);
    assert_eq!(changed["turnEnded"], false);
    assert_eq!(held(&harness).await[0]["reports"], true);
}

#[tokio::test]
async fn forgetting_an_endpoint_answers_the_same_whether_it_was_held_or_not() {
    let harness = board(&PushStandIn::new());
    subscribe(&harness, 1).await;
    let named = json!({"endpoint": endpoint(1)});

    let first = from_device(&harness, FORGET, &named).await;
    let second = from_device(&harness, FORGET, &named).await;

    assert_eq!((first.status, first.json()), (StatusCode::OK, json!({})));
    assert_eq!((second.status, second.json()), (StatusCode::OK, json!({})));
    assert_eq!(held(&harness).await, Vec::<Value>::new());
}

#[tokio::test]
async fn this_machine_removes_a_subscription_by_its_id() {
    let harness = board(&PushStandIn::new());
    let id = subscribe(&harness, 1).await;

    let reply = harness.post(REMOVE, &json!({"id": id})).await;

    assert_eq!(reply.json(), json!({"id": id}));
    assert_eq!(held(&harness).await, Vec::<Value>::new());
    let again = harness.post(REMOVE, &json!({"id": id})).await;
    assert_refused(
        &again,
        StatusCode::NOT_FOUND,
        "no push subscription has this id",
    );
}

#[tokio::test]
async fn owners_channel_manages_the_subscriptions_and_makes_none() {
    let harness = board(&PushStandIn::new());
    let id = subscribe(&harness, 1).await;

    let host = harness
        .request(Method::GET, HOST_STATE)
        .body(Body::empty())
        .expect("request");
    let host = harness.send_over_owners_channel(host).await;
    assert_eq!(host.status, StatusCode::OK, "{}", host.text());
    assert_eq!(host.json()["subscriptions"][0]["id"], json!(id));
    let named = json!({"id": id});
    let tested = harness.post_over_owners_channel(TEST, &named).await;
    assert_eq!(tested.status, StatusCode::OK, "{}", tested.text());
    let removed = harness.post_over_owners_channel(REMOVE, &named).await;
    assert_eq!(removed.json(), named);

    for headers in [&[][..], &[("Origin", ORIGIN), ("X-Forwarded-For", DEVICE)]] {
        let mut request = Harness::request_to(PROXY_NAME, Method::POST, SUBSCRIPTIONS)
            .header(header::CONTENT_TYPE, "application/json");
        for &(name, value) in headers {
            request = request.header(name, value);
        }
        let request = request
            .body(Body::from(subscription(2).to_string()))
            .expect("request");
        let reply = harness.send_over_owners_channel(request).await;
        assert_refused(&reply, StatusCode::FORBIDDEN, THIS_COMPUTER);
    }
    assert_eq!(held(&harness).await, Vec::<Value>::new());
}

#[tokio::test]
async fn the_routes_of_this_machine_refuse_a_proxy_and_a_forged_host() {
    let stand_in = PushStandIn::new();
    let harness = board(&stand_in);
    let id = subscribe(&harness, 1).await;
    let loopback = format!("127.0.0.1:{PORT}");
    let named = json!({"id": id});
    let routes = [
        (Method::GET, HOST_STATE, None),
        (Method::POST, REMOVE, Some(&named)),
        (Method::POST, TEST, Some(&named)),
    ];

    for (method, path, body) in routes {
        let through_a_proxy = [("X-Forwarded-For", "127.0.0.1")];
        for (host, headers) in [
            (loopback.as_str(), &through_a_proxy[..]),
            (PROXY_NAME, &[][..]),
        ] {
            let reply = request(&harness, method.clone(), host, path, headers, body).await;
            assert_refused(&reply, StatusCode::FORBIDDEN, HOST_ONLY);
        }

        let mut forged = Harness::request_to(&loopback, method, path)
            .extension(ConnectInfo(SocketAddr::from(([192, 0, 2, 7], 47434))));
        if body.is_some() {
            forged = forged.header(header::CONTENT_TYPE, "application/json");
        }
        let forged = forged
            .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
            .expect("request");
        let reply = harness.send(forged).await;
        assert_refused(&reply, StatusCode::FORBIDDEN, HOST_ONLY);
    }
    assert_eq!(held(&harness).await.len(), 1);
    assert_eq!(stand_in.sent_to(), Vec::<String>::new());
}

#[tokio::test]
async fn a_test_push_is_tried_once_and_answered_for_each_subscription() {
    let stand_in = PushStandIn::new();
    let harness = board(&stand_in);
    let first = subscribe(&harness, 1).await;
    let second = subscribe(&harness, 2).await;

    let one = harness.post(TEST, &json!({"id": second})).await;
    assert_eq!(
        one.json(),
        json!({"results": [{"id": second, "accepted": true, "result": "accepted"}]})
    );
    assert_eq!(stand_in.sent_to(), [endpoint(2)]);

    let all = harness.post(TEST, &json!({})).await;
    assert_tells_no_secret(all.text());
    let ids: Vec<Value> = all.json()["results"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|result| result["id"].clone())
        .collect();
    assert_eq!(ids, [json!(first), json!(second)]);
    assert_eq!(stand_in.sent_to().len(), 3);
    assert_eq!(held(&harness).await[0]["lastSend"]["result"], "accepted");

    let unknown = harness.post(TEST, &json!({"id": "unknown"})).await;
    assert_refused(
        &unknown,
        StatusCode::NOT_FOUND,
        "no push subscription has this id",
    );
}

#[tokio::test]
async fn a_test_push_that_cannot_connect_is_an_answer_and_logs_no_secret() {
    capture_logs();
    let stand_in = PushStandIn::new();
    let harness = board(&stand_in);
    let id = subscribe(&harness, 1).await;
    stand_in.refuse_connections();

    let reply = harness.post(TEST, &json!({})).await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.json(),
        json!({"results": [{
            "id": id,
            "accepted": false,
            "result": "no connection to the push service",
        }]})
    );
    assert_eq!(stand_in.sent_to().len(), 1);
    assert_tells_no_secret(&logged());
}

#[tokio::test]
async fn this_machine_is_told_whether_the_user_is_at_it() {
    let stand_in = PushStandIn::new();
    let harness = board(&stand_in);
    let before = harness.get(HOST_STATE).await.json();
    assert_eq!(before["on"], true);
    assert_eq!(before["presence"], Value::Null);
    assert_eq!(before["signal"], Value::Null);
    assert_eq!(before["awayAfterSeconds"], 120);
    assert_eq!(before["canSend"], true);

    let background = harness.app.spawn_background().expect("background tasks");
    for (presence, told) in [(Presence::AtHost, "at the host"), (Presence::Away, "away")] {
        stand_in.presence.set(presence);
        let reply = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let reply = harness.get(HOST_STATE).await.json();
                if reply["presence"] == told {
                    break reply;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the presence is told");
        assert_eq!(reply["signal"], "by hand");
    }
    harness.app.shutdown().cancel();
    background.await.expect("the background tasks ended");
}

/// Makes the session `work` live for as long as the file returned is kept.
fn hold_lifeline(harness: &Harness) -> File {
    let lifelines = harness.path("lifelines");
    fs::create_dir_all(&lifelines).expect("lifelines directory");
    let lifeline = File::create(lifelines.join("work")).expect("lifeline");
    lifeline.try_lock().expect("nothing else locks it");
    lifeline
}

/// Makes `items` what the session `work` has on the board.
fn write_items(harness: &Harness, items: &Value) {
    let board = json!({
        "version": 1,
        "seq": 1,
        "session": {},
        "items": items,
        "deliveries": {},
    });
    harness.write_board("work", &board);
}

fn a_decision() -> Value {
    json!({"a": {"kind": "decision", "title": "Decide a", "status": "open"}})
}

#[tokio::test(start_paused = true)]
async fn a_device_whose_visible_page_was_given_a_notice_is_not_sent_it() {
    let stand_in = PushStandIn::new();
    stand_in.presence.set(Presence::Away);
    let harness = board(&stand_in);
    let visible = subscribe(&harness, 1).await;
    subscribe(&harness, 2).await;
    let _lifeline = hold_lifeline(&harness);
    write_items(&harness, &json!({}));
    let background = harness.app.spawn_background().expect("background tasks");
    // Lets the engine see the devices before the item begins.
    tokio::time::sleep(Duration::from_secs(1)).await;

    write_items(&harness, &a_decision());
    let path = format!("/api/board?visibleTo={visible}");
    let reply = harness.get(&path).await;
    assert_eq!(reply.json()["sessions"][0]["needsYou"], 1);
    tokio::time::sleep(Duration::from_secs(60)).await;

    assert_eq!(stand_in.sent_to(), [endpoint(2)]);
    harness.app.shutdown().cancel();
    background.await.expect("the background tasks ended");
}

#[tokio::test(start_paused = true)]
async fn a_deployment_that_waits_is_sent_once_and_not_to_the_device_that_shows_it() {
    let stand_in = PushStandIn::new();
    stand_in.presence.set(Presence::Away);
    let harness = Harness::with_push(
        |config| {
            listen(config);
            config.deploy_owners = ["example-org".to_owned()].into();
        },
        &stand_in,
    );
    let visible = subscribe(&harness, 1).await;
    subscribe(&harness, 2).await;
    let background = harness.app.spawn_background().expect("background tasks");
    // Lets the engine see the devices before the deployment waits.
    tokio::time::sleep(Duration::from_secs(1)).await;

    // Nobody can take it here, so it is queued, waits for a hub, and the answer says what is missing.
    let asked = harness
        .post(
            "/api/deploy-requests",
            &json!({"url": "https://github.com/example-org/shop/pull/42"}),
        )
        .await;
    assert_eq!(
        asked.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        asked.text()
    );
    let path = format!("/api/board?visibleTo={visible}");
    let reply = harness.get(&path).await;
    assert_eq!(reply.json()["deploys"]["waiting"], 1);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(stand_in.sent_to(), [endpoint(2)]);

    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(stand_in.sent_to(), [endpoint(2)]);
    harness.app.shutdown().cancel();
    background.await.expect("the background tasks ended");
}

#[tokio::test]
async fn the_board_is_answered_the_same_whatever_device_it_is_visible_to() {
    let on = board(&PushStandIn::new());
    let held = subscribe(&on, 1).await;
    let off = Harness::with_config(listen);
    let unknown = URL_SAFE_NO_PAD.encode([7; 16]);

    for harness in [&on, &off] {
        let _lifeline = hold_lifeline(harness);
        write_items(harness, &a_decision());
        let plain = harness.get("/api/board").await;
        assert_eq!(plain.status, StatusCode::OK);
        assert_eq!(plain.json()["sessions"][0]["needsYou"], 1);

        for id in [held.as_str(), unknown.as_str(), "no%20id", ""] {
            let reply = harness.get(&format!("/api/board?visibleTo={id}")).await;
            assert_eq!(
                (reply.status, reply.text()),
                (plain.status, plain.text()),
                "{id:?}"
            );
        }
    }
}

#[tokio::test]
async fn with_push_off_it_is_said_and_nothing_is_stored_or_made() {
    let harness = Harness::with_config(listen);

    let state = harness.get("/api/push").await.json();
    assert_eq!(
        state,
        json!({
            "on": false,
            "reason": "the setting is not on",
            "maySubscribe": false,
            "reasonNot": OFF,
        })
    );
    let stored = from_device(&harness, SUBSCRIPTIONS, &subscription(1)).await;
    assert_refused(&stored, StatusCode::CONFLICT, OFF);
    let named = json!({"endpoint": endpoint(1), "turnEnded": true});
    assert_eq!(
        from_device(&harness, CHECK, &named).await.json(),
        json!({"held": false})
    );
    assert_eq!(
        from_device(&harness, FORGET, &named).await.json(),
        json!({})
    );
    let tested = harness.post(TEST, &json!({})).await;
    assert_refused(&tested, StatusCode::CONFLICT, OFF);
    let host = harness.get(HOST_STATE).await.json();
    assert_eq!(host["on"], false);
    assert_eq!(host["reason"], "the setting is not on");
    assert_eq!(host["subscriptions"], json!([]));
    assert!(!harness.path("private").exists());
}

/// A board with push off whose private directory is the one of `stored`.
fn switched_off(stored: &Harness, reason: PushOff) -> Harness {
    let private = stored.path("private");
    Harness::with_config(|config| {
        listen(config);
        config.push.notifications = PushNotifications::Off(reason);
        config.push.private_directory = Some(private);
    })
}

#[tokio::test]
async fn with_push_off_what_is_stored_can_still_be_listed_checked_and_forgotten() {
    let on = board(&PushStandIn::new());
    let id = subscribe(&on, 1).await;
    let off = switched_off(&on, PushOff::NotOn);

    assert_eq!(held(&off).await[0]["id"], id.as_str());
    let change = json!({"endpoint": endpoint(1), "turnEnded": true});
    let checked = from_device(&off, CHECK, &change).await;
    assert_eq!(checked.json()["held"], true);
    assert_eq!(checked.json()["turnEnded"], true);
    let named = json!({"endpoint": endpoint(1)});
    assert_eq!(from_device(&off, FORGET, &named).await.json(), json!({}));
    assert_eq!(held(&off).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_board_with_its_own_state_reads_no_private_directory_that_was_not_named_for_it() {
    let on = board(&PushStandIn::new());
    subscribe(&on, 1).await;
    let off = switched_off(&on, PushOff::OwnStateWithoutPrivateDirectory);

    assert_eq!(held(&off).await, Vec::<Value>::new());
    let named = json!({"endpoint": endpoint(1)});
    assert_eq!(
        from_device(&off, CHECK, &named).await.json(),
        json!({"held": false})
    );
    assert_eq!(from_device(&off, FORGET, &named).await.json(), json!({}));
    let reading = switched_off(&on, PushOff::NotOn);
    assert_eq!(held(&reading).await.len(), 1);
}
