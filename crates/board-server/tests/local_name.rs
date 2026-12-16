#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use axum::body::Body;
use axum::http::{Method, StatusCode};
use board_core::listen::ListenAddresses;
use board_core::local_name::LocalName;
use common::Harness;

fn named(host_name: &str) -> Harness {
    let local_name = LocalName::from_host_name(host_name);
    Harness::with_config(|config| {
        config.listen =
            ListenAddresses::new(vec![], vec!["workstation.tail1234.ts.net".to_owned()])
                .with_local_name(local_name);
    })
}

async fn health_status(board: &Harness, host: &str) -> StatusCode {
    let request = Harness::request_to(host, Method::GET, "/health")
        .body(Body::empty())
        .expect("a request");
    board.send(request).await.status
}

#[tokio::test]
async fn the_local_name_and_the_bare_host_name_are_answered_in_any_letter_case() {
    let board = named("workstation");
    for host in [
        "workstation.local:47433",
        "WORKSTATION.Local:47433",
        "workstation:47433",
        "workstation:47433",
        "workstation.TAIL1234.ts.net:47433",
    ] {
        assert_eq!(health_status(&board, host).await, StatusCode::OK, "{host}");
    }
}

#[tokio::test]
async fn the_local_name_without_the_port_or_with_another_name_or_port_is_refused() {
    let board = named("workstation");
    for host in [
        "workstation.local",
        "workstation:47434",
        "workstation.lan:47433",
    ] {
        assert_eq!(
            health_status(&board, host).await,
            StatusCode::FORBIDDEN,
            "{host}"
        );
    }
}

#[tokio::test]
async fn a_host_name_that_is_not_a_dns_name_gives_no_local_name() {
    let board = named("under_score");
    for host in ["under_score.local:47433", "under_score:47433"] {
        assert_eq!(
            health_status(&board, host).await,
            StatusCode::FORBIDDEN,
            "{host}"
        );
    }
}

#[tokio::test]
async fn the_default_configuration_has_no_local_name() {
    let board = Harness::new();
    assert_eq!(
        health_status(&board, "workstation.local:47433").await,
        StatusCode::FORBIDDEN
    );
}
