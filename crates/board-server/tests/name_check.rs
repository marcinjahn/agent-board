#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use axum::http::StatusCode;
use board_core::config::Config;
use board_core::listen::ListenAddresses;
use board_core::local_name::LocalName;
use board_server::{NameCheckSettings, NameCheckSources};
use common::{Harness, StandInResponder};

const QUICKLY: Duration = Duration::from_millis(500);

/// Long enough for a query that was going to be sent to have arrived.
const SETTLED: Duration = Duration::from_millis(300);

fn named(listen: ListenAddresses) -> impl FnOnce(&mut Config) {
    move |config| {
        config.listen = listen.with_local_name(LocalName::from_host_name("workstation"));
    }
}

/// Settings that ask `responder` from loopback.
fn asking(responder: &StandInResponder, timeout: Duration) -> NameCheckSettings {
    NameCheckSettings {
        destination: responder.destination(),
        sources: NameCheckSources::Fixed(vec![Ipv4Addr::LOCALHOST]),
        timeout,
        ..NameCheckSettings::default()
    }
}

async fn until_queried(responder: &StandInResponder, queries: usize) {
    for _ in 0..200 {
        if responder.queries() >= queries {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "{queries} queries did not arrive, only {}",
        responder.queries()
    );
}

#[tokio::test]
async fn a_responder_that_never_answers_does_not_delay_start_up_or_a_request() {
    let responder = StandInResponder::silent().await;
    let board = Harness::with_name_check(
        named(ListenAddresses::default()),
        asking(&responder, Duration::from_secs(10)),
    );

    let background = tokio::time::timeout(QUICKLY, async { board.app.spawn_background() })
        .await
        .expect("starting the background tasks does not wait")
        .expect("the name check runs");
    for path in ["/health", "/api/addresses"] {
        let reply = tokio::time::timeout(QUICKLY, board.get(path))
            .await
            .unwrap_or_else(|_| panic!("{path} waited for the name check"));
        assert_eq!(reply.status, StatusCode::OK, "{path}");
    }
    until_queried(&responder, 1).await;

    board.app.shutdown().cancel();
    tokio::time::timeout(Duration::from_secs(1), background)
        .await
        .expect("the name check stops at shutdown")
        .expect("the background tasks did not panic");
}

#[tokio::test]
async fn the_name_is_checked_once_at_start() {
    let responder = StandInResponder::answering(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).await;
    let board = Harness::with_name_check(
        named(ListenAddresses::default()),
        asking(&responder, Duration::from_secs(2)),
    );

    let _background = board.app.spawn_background().expect("the name check runs");
    until_queried(&responder, 1).await;
    tokio::time::sleep(SETTLED).await;

    assert_eq!(responder.queries(), 1);
    board.app.shutdown().cancel();
}

#[tokio::test]
async fn without_a_local_name_nothing_is_sent_and_nothing_runs_without_reminders() {
    let responder = StandInResponder::answering(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).await;
    let board = Harness::with_name_check(|_| {}, asking(&responder, Duration::from_secs(2)));

    assert!(board.app.spawn_background().is_none());
    tokio::time::sleep(SETTLED).await;

    assert_eq!(responder.queries(), 0);
}

#[tokio::test]
async fn with_only_loopback_listen_addresses_the_default_sources_send_nothing() {
    let responder = StandInResponder::answering(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]).await;
    let settings = NameCheckSettings {
        destination: responder.destination(),
        ..NameCheckSettings::default()
    };
    let board = Harness::with_name_check(
        named(ListenAddresses::new(
            vec![IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2))],
            vec![],
        )),
        settings,
    );

    let _background = board.app.spawn_background().expect("the name check runs");
    tokio::time::sleep(SETTLED).await;

    assert_eq!(responder.queries(), 0);
    board.app.shutdown().cancel();
}
