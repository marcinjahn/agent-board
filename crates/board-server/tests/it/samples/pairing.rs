//! The answers about pairing a browser.

use super::{answered, check, replace};
use crate::common::Harness;
use axum::body::Body;
use axum::http::{Method, header};
use board_core::listen::{HttpsAddress, ListenAddresses};
use serde_json::json;
use tempfile::TempDir;

#[tokio::test]
async fn pairing_a_browser() {
    let outer = TempDir::new().expect("a directory");
    let board = Harness::with_config(|config| {
        config.push.private_directory = Some(outer.path().join("private"));
        config.listen = ListenAddresses::default().with_https_address(Some(HttpsAddress::new(
            "desk.example.test".to_owned(),
            None,
        )));
    });

    let asked = json!({"name": "Phone"});
    let mut sample = answered(
        &board
            .post_over_owners_channel("/api/pairing-codes", &asked)
            .await,
    );
    let code = sample["code"].as_str().expect("a code").to_owned();
    replace(&mut sample, "/code", "the-pairing-code");
    replace(
        &mut sample,
        "/link",
        "https://desk.example.test/#pair=the-pairing-code",
    );
    replace(&mut sample, "/qrCode", "<svg></svg>");
    check("pairing-code.ts", "PairingCodeReply", &sample);

    let redeemed = json!({"code": code});
    let mut sample = answered(&board.post("/api/pairing-codes/redeem", &redeemed).await);
    let token = sample["token"].as_str().expect("a token").to_owned();
    replace(&mut sample, "/token", "the-device-token");
    check("pairing-redeemed.ts", "RedeemReply", &sample);

    let wanted = json!({"terminal": "/api/sessions/s/terminal"});
    let request = board
        .request(Method::POST, "/api/terminal-tickets")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(wanted.to_string()))
        .expect("a request");
    let mut sample = answered(&board.send(request).await);
    replace(&mut sample, "/ticket", "the-terminal-ticket");
    check("terminal-ticket.ts", "TerminalTicketReply", &sample);
}
