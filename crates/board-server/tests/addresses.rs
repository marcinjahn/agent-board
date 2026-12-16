#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use axum::body::Body;
use axum::http::{Method, StatusCode};
use board_core::listen::ListenAddresses;
use board_server::AddressState;
use common::{Harness, PORT};
use serde_json::{Value, json};

fn ip(text: &str) -> std::net::IpAddr {
    text.parse().expect("an IP address literal")
}

fn configured(addresses: &[&str], host_names: &[&str]) -> Harness {
    Harness::with_config(|config| {
        config.listen = ListenAddresses::new(
            addresses.iter().map(|address| ip(address)).collect(),
            host_names.iter().map(|name| (*name).to_owned()).collect(),
        );
    })
}

async fn addresses(board: &Harness) -> Value {
    let reply = board.get("/api/addresses").await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()
}

#[tokio::test]
async fn the_default_configuration_is_reachable_on_loopback_only() {
    let reply = Harness::new().get("/api/addresses").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.text(),
        r#"{"addresses": [{"address": "127.0.0.1", "kind": "loopback", "class": "private", "url": "http://127.0.0.1:47433/", "listening": true}], "publicAddressesAllowed": false, "wildcardConfigured": false}"#
    );
}

#[tokio::test]
async fn a_listen_address_waits_until_its_socket_is_known_to_listen() {
    let board = configured(&["192.168.1.20"], &[]);
    let waiting = json!({
        "address": "192.168.1.20",
        "kind": "listen address",
        "class": "private",
        "url": format!("http://192.168.1.20:{PORT}/"),
        "listening": false,
    });
    assert_eq!(addresses(&board).await["addresses"][1], waiting);

    let states = board.app.listen_states();
    states.set(ip("192.168.1.20"), AddressState::Failed("boom".to_owned()));
    let failed = addresses(&board).await["addresses"][1].clone();
    assert_eq!(failed["listening"], false);
    assert_eq!(failed["problem"], "boom");
    assert_eq!(
        failed.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["address", "kind", "class", "url", "listening", "problem"]
    );

    states.set(ip("192.168.1.20"), AddressState::Listening);
    let listening = addresses(&board).await["addresses"][1].clone();
    assert_eq!(listening["listening"], true);
    assert!(listening.get("problem").is_none());

    states.set(ip("192.168.1.20"), AddressState::Waiting);
    assert_eq!(addresses(&board).await["addresses"][1], waiting);
}

#[tokio::test]
async fn an_address_that_is_not_configured_is_not_recorded() {
    let board = configured(&["192.168.1.20"], &[]);
    board
        .app
        .listen_states()
        .set(ip("10.0.0.9"), AddressState::Listening);
    assert_eq!(
        addresses(&board).await["addresses"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn all_ipv4_interfaces_cover_the_ipv4_addresses_and_have_no_url() {
    let board = configured(&["192.168.1.20", "0.0.0.0", "10.0.0.5", "::"], &["pc.lan"]);
    assert_eq!(
        addresses(&board).await,
        json!({"addresses": [
            {"address": "127.0.0.1", "kind": "loopback", "class": "private", "url": "http://127.0.0.1:47433/", "listening": true},
            {"address": "192.168.1.20", "kind": "listen address", "class": "private", "url": "http://192.168.1.20:47433/", "listening": true},
            {"address": "0.0.0.0", "kind": "listen address", "listening": true},
            {"address": "10.0.0.5", "kind": "listen address", "class": "private", "url": "http://10.0.0.5:47433/", "listening": true},
            {"address": "::", "kind": "listen address", "listening": false},
            {"address": "pc.lan", "kind": "host name", "url": "http://pc.lan:47433/"},
        ], "publicAddressesAllowed": false, "wildcardConfigured": true})
    );

    board
        .app
        .listen_states()
        .set(ip("::"), AddressState::Listening);
    assert_eq!(addresses(&board).await["addresses"][4]["listening"], true);
}

#[tokio::test]
async fn all_ipv6_interfaces_serve_the_ipv6_addresses_in_the_state_of_their_socket() {
    let board = configured(&["::", "fd00::5"], &[]);
    let states = board.app.listen_states();
    let covered = async |board: &Harness| addresses(board).await["addresses"][2].clone();

    let waiting = covered(&board).await;
    assert_eq!(waiting["address"], "fd00::5");
    assert_eq!(waiting["url"], "http://[fd00::5]:47433/");
    assert_eq!(waiting["listening"], false);
    assert!(waiting.get("problem").is_none());

    states.set(ip("::"), AddressState::Failed("busy".to_owned()));
    let failed = covered(&board).await;
    assert_eq!(failed["listening"], false);
    assert_eq!(failed["problem"], "busy");
    assert_eq!(
        failed.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["address", "kind", "class", "url", "listening", "problem"]
    );

    states.set(ip("::"), AddressState::Listening);
    let listening = addresses(&board).await;
    assert_eq!(listening["addresses"][1]["listening"], true);
    assert_eq!(listening["addresses"][2]["listening"], true);
    assert!(listening["addresses"][2].get("problem").is_none());
}

#[tokio::test]
async fn an_ipv6_address_is_written_in_brackets_in_its_url() {
    let board = configured(&["fe80::1"], &[]);
    assert_eq!(
        addresses(&board).await["addresses"][1]["url"],
        "http://[fe80::1]:47433/"
    );
}

#[tokio::test]
async fn a_public_address_is_not_served() {
    let board = configured(&["203.0.113.5"], &[]);
    board
        .app
        .listen_states()
        .set(ip("203.0.113.5"), AddressState::Listening);
    let reply = addresses(&board).await;
    assert_eq!(
        reply["addresses"][1],
        json!({
            "address": "203.0.113.5",
            "kind": "listen address",
            "class": "public",
            "listening": false,
            "problem": "not served, public address",
        })
    );
    assert_eq!(
        reply["addresses"][1]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["address", "kind", "class", "listening", "problem"]
    );
    assert_eq!(reply["publicAddressesAllowed"], false);
}

#[tokio::test]
async fn a_public_address_next_to_the_ipv4_wildcard_is_not_served() {
    let board = configured(&["0.0.0.0", "203.0.113.5"], &[]);
    let reply = addresses(&board).await;
    assert_eq!(
        reply["addresses"][1],
        json!({"address": "0.0.0.0", "kind": "listen address", "listening": true})
    );
    assert_eq!(
        reply["addresses"][2],
        json!({
            "address": "203.0.113.5",
            "kind": "listen address",
            "class": "public",
            "listening": false,
            "problem": "not served, public address",
        })
    );
}

#[tokio::test]
async fn a_public_address_next_to_the_ipv6_wildcard_is_not_served() {
    let board = configured(&["::", "2001:db8::5"], &[]);
    board
        .app
        .listen_states()
        .set(ip("::"), AddressState::Listening);
    let reply = addresses(&board).await;
    assert_eq!(reply["addresses"][1]["listening"], true);
    assert_eq!(
        reply["addresses"][2],
        json!({
            "address": "2001:db8::5",
            "kind": "listen address",
            "class": "public",
            "listening": false,
            "problem": "not served, public address",
        })
    );
}

#[tokio::test]
async fn a_public_address_follows_its_socket_when_the_refusal_is_lifted() {
    let board = Harness::with_config(|config| {
        config.listen =
            ListenAddresses::new(vec![ip("203.0.113.5")], Vec::new()).allow_public_addresses(true);
    });
    let public = async |board: &Harness| addresses(board).await["addresses"][1].clone();
    let waiting = json!({
        "address": "203.0.113.5",
        "kind": "listen address",
        "class": "public",
        "listening": false,
    });
    assert_eq!(public(&board).await, waiting);
    assert_eq!(addresses(&board).await["publicAddressesAllowed"], true);

    let states = board.app.listen_states();
    states.set(ip("203.0.113.5"), AddressState::Listening);
    assert_eq!(
        public(&board).await,
        json!({
            "address": "203.0.113.5",
            "kind": "listen address",
            "class": "public",
            "listening": true,
        })
    );

    states.set(ip("203.0.113.5"), AddressState::Failed("boom".to_owned()));
    let failed = public(&board).await;
    assert_eq!(failed["listening"], false);
    assert_eq!(failed["problem"], "boom");
    assert!(failed.get("url").is_none());
}

#[tokio::test]
async fn tailnet_and_private_addresses_are_classified_and_linked() {
    let board = configured(&["100.101.102.103", "fd7a:115c:a1e0::1", "10.0.0.5"], &[]);
    let reply = addresses(&board).await;
    let expected = [
        (
            "100.101.102.103",
            "tailnet",
            "http://100.101.102.103:47433/",
        ),
        (
            "fd7a:115c:a1e0::1",
            "tailnet",
            "http://[fd7a:115c:a1e0::1]:47433/",
        ),
        ("10.0.0.5", "private", "http://10.0.0.5:47433/"),
    ];
    for (index, (address, class, url)) in expected.into_iter().enumerate() {
        let entry = &reply["addresses"][index + 1];
        assert_eq!(entry["address"], address);
        assert_eq!(entry["class"], class);
        assert_eq!(entry["url"], url);
    }
}

#[tokio::test]
async fn a_wildcard_is_reported_in_the_reply_and_has_neither_class_nor_url() {
    for wildcard in ["0.0.0.0", "::"] {
        let board = configured(&[wildcard], &[]);
        let reply = addresses(&board).await;
        assert_eq!(reply["wildcardConfigured"], true);
        let entry = reply["addresses"][1].as_object().unwrap();
        assert!(!entry.contains_key("class"));
        assert!(!entry.contains_key("url"));
    }

    let board = configured(&["192.168.1.20"], &[]);
    assert_eq!(addresses(&board).await["wildcardConfigured"], false);
}

#[tokio::test]
async fn a_host_name_that_is_an_ip_address_is_classified_and_linked_only_when_private() {
    let board = configured(&[], &["pc.lan", "192.168.1.9", "203.0.113.9"]);
    assert_eq!(
        addresses(&board).await["addresses"],
        json!([
            {"address": "127.0.0.1", "kind": "loopback", "class": "private", "url": "http://127.0.0.1:47433/", "listening": true},
            {"address": "pc.lan", "kind": "host name", "url": "http://pc.lan:47433/"},
            {"address": "192.168.1.9", "kind": "host name", "class": "private", "url": "http://192.168.1.9:47433/"},
            {"address": "203.0.113.9", "kind": "host name", "class": "public"},
        ])
    );
}

#[tokio::test]
async fn the_addresses_are_served_to_the_names_of_the_board_only() {
    let board = Harness::new();
    let request = Harness::request_to("evil.example", Method::GET, "/api/addresses")
        .body(Body::empty())
        .unwrap();
    let reply = board.send(request).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.error(), "open the board at http://127.0.0.1");
}
