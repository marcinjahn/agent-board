#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use crate::common::{self, Harness};
use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use board_core::listen::ListenAddresses;
use board_core::local_name::LocalName;
use board_server::AddressState;

const LISTENING: [&str; 4] = ["192.168.1.20", "100.101.102.103", "fd00::20", "127.0.0.2"];

fn ip(text: &str) -> std::net::IpAddr {
    text.parse().expect("an IP address literal")
}

fn configured(listen: ListenAddresses) -> Harness {
    Harness::with_config(|config| config.listen = listen)
}

fn listening(board: &Harness, addresses: &[&str]) {
    for address in addresses {
        board
            .app
            .listen_states()
            .set(ip(address), AddressState::Listening);
    }
}

fn mixed_board() -> Harness {
    let addresses = [
        "192.168.1.20",
        "100.101.102.103",
        "fd00::20",
        "0.0.0.0",
        "203.0.113.5",
        "127.0.0.2",
    ];
    let board = configured(
        ListenAddresses::new(
            addresses.iter().map(|address| ip(address)).collect(),
            vec!["pc.lan".to_owned()],
        )
        .with_local_name(LocalName::from_host_name("workstation")),
    );
    listening(&board, &LISTENING);
    board
}

/// The value of the attribute `name` of the first tag that opens with `tag`.
fn attribute<'a>(svg: &'a str, tag: &str, name: &str) -> &'a str {
    let start = svg
        .find(tag)
        .unwrap_or_else(|| panic!("no {tag} in the SVG: {svg}"));
    let rest = &svg[start..];
    let rest = &rest[..rest.find('>').expect("a tag that ends")];
    let marker = format!(" {name}=\"");
    let value = &rest[rest.find(&marker).expect("the attribute") + marker.len()..];
    &value[..value.find('"').expect("a closed attribute")]
}

fn number(text: &str) -> usize {
    text.parse()
        .unwrap_or_else(|_| panic!("a whole number, got {text:?}"))
}

/// The text a QR code SVG drawn by the server encodes: the black squares of its path painted on a
/// white raster and read back by a decoder.
fn decoded(svg: &str) -> String {
    assert!(svg.starts_with("<?xml"), "not an SVG document: {svg}");
    let width = number(attribute(svg, "<svg", "width"));
    let height = number(attribute(svg, "<svg", "height"));
    let drawing = attribute(svg, "<path fill=\"#000\"", "d");

    let mut raster = vec![255_u8; width * height];
    let squares: Vec<&str> = drawing.split('M').filter(|part| !part.is_empty()).collect();
    assert!(!squares.is_empty(), "no dark module in the SVG: {svg}");
    for square in squares {
        let (origin, side) = square
            .split_once('h')
            .unwrap_or_else(|| panic!("a square drawn as M<x> <y>h<w>v<w>h-<w>z, got {square:?}"));
        let (x, y) = origin.split_once(' ').expect("an x and a y");
        let side = number(side.split('v').next().expect("a width"));
        let (x, y) = (number(x), number(y));
        for row in y..y + side {
            for column in x..x + side {
                raster[row * width + column] = 0;
            }
        }
    }

    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| raster[y * width + x]);
    let grids = image.detect_grids();
    assert_eq!(grids.len(), 1, "exactly one QR code in the SVG: {svg}");
    let (_, content) = grids[0].decode().expect("a decodable QR code");
    content
}

async fn qr(board: &Harness, address: &str) -> common::Reply {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("address", address)
        .finish();
    board.get(&format!("/api/qr?{query}")).await
}

#[tokio::test]
async fn every_entry_that_offers_a_qr_code_has_one_that_decodes_to_its_link() {
    let board = mixed_board();
    let reply = board.get("/api/addresses").await;
    assert_eq!(reply.status, StatusCode::OK);
    let reply = reply.json();

    let mut checked = Vec::new();
    for entry in reply["addresses"].as_array().expect("a list") {
        let Some(path) = entry.get("qrCode").and_then(|path| path.as_str()) else {
            continue;
        };
        let svg = board.get(&format!("/{path}")).await;
        assert_eq!(svg.status, StatusCode::OK, "{path}");
        assert_eq!(svg.headers[header::CONTENT_TYPE], "image/svg+xml", "{path}");
        assert_eq!(
            decoded(svg.text()),
            entry["url"].as_str().expect("a link"),
            "{path}"
        );
        checked.push(entry["address"].as_str().expect("an address").to_owned());
    }

    assert_eq!(
        checked,
        [
            "192.168.1.20",
            "100.101.102.103",
            "fd00::20",
            "workstation.local",
            "pc.lan"
        ]
    );
}

#[tokio::test]
async fn an_address_the_board_does_not_report_a_qr_code_for_is_not_found() {
    let board = mixed_board();
    for address in [
        "0.0.0.0",
        "203.0.113.5",
        "127.0.0.1",
        "127.0.0.2",
        "evil.example",
        "http://evil.example/",
        "WORKSTATION.local",
    ] {
        let reply = qr(&board, address).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{address}");
        assert_eq!(
            reply.headers[header::CONTENT_TYPE],
            "application/json",
            "{address}"
        );
        assert_eq!(reply.error(), format!("no QR code for {address}"));
    }
}

#[tokio::test]
async fn a_public_address_has_no_qr_code_even_when_it_listens_with_the_refusal_lifted() {
    let board = configured(
        ListenAddresses::new(vec![ip("203.0.113.5")], Vec::new()).allow_public_addresses(true),
    );
    listening(&board, &["203.0.113.5"]);
    let reply = qr(&board, "203.0.113.5").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_address_that_is_not_listening_has_no_qr_code() {
    let board = configured(ListenAddresses::new(vec![ip("192.168.1.20")], Vec::new()));
    assert_eq!(
        qr(&board, "192.168.1.20").await.status,
        StatusCode::NOT_FOUND
    );
    listening(&board, &["192.168.1.20"]);
    assert_eq!(qr(&board, "192.168.1.20").await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_request_without_an_address_is_a_bad_request() {
    let board = mixed_board();
    for path in ["/api/qr", "/api/qr?address=", "/api/qr?other=192.168.1.20"] {
        let reply = board.get(path).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(reply.error(), "an address is needed", "{path}");
    }
}

#[tokio::test]
async fn a_foreign_host_is_refused() {
    let board = mixed_board();
    let request = Harness::request_to("evil.example", Method::GET, "/api/qr?address=192.168.1.20")
        .body(Body::empty())
        .expect("request");
    assert_eq!(board.send(request).await.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn only_get_reads_the_qr_code() {
    let board = mixed_board();
    let reply = board
        .post("/api/qr?address=192.168.1.20", &serde_json::json!({}))
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn with_loopback_only_the_loopback_address_has_no_qr_code() {
    let board = Harness::new();
    let reply = qr(&board, "127.0.0.1").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.error(), "no QR code for 127.0.0.1");
}
