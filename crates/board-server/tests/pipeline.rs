#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

mod common;

use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use board_core::listen::ListenAddresses;
use common::{Harness, PORT, capture_logs, logged, repository_file};
use serde_json::json;

/// The lines of the log that mention `text`. The log holds what every test of this process logged.
fn logged_lines_with(text: &str) -> Vec<String> {
    logged()
        .lines()
        .filter(|line| line.contains(text))
        .map(str::to_owned)
        .collect()
}

async fn health_under(board: &Harness, host: &str) -> common::Reply {
    let request = Harness::request_to(host, Method::GET, "/health")
        .body(Body::empty())
        .expect("request");
    board.send(request).await
}

fn assert_refused(reply: &common::Reply, host: &str) {
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{host}");
    assert_eq!(
        reply.headers[header::CONTENT_TYPE],
        "application/json",
        "{host}"
    );
    assert_eq!(
        reply.body, br#"{"error": "open the board at http://127.0.0.1"}"#,
        "{host}"
    );
}

#[tokio::test]
async fn a_refused_host_name_is_logged_once_with_the_setting_that_admits_it() {
    capture_logs();
    let board = Harness::new();
    let name = "unlisted.check.test";
    for host in [
        format!("{name}:{PORT}"),
        format!("{name}:{PORT}"),
        name.to_owned(),
        name.to_uppercase(),
    ] {
        assert_refused(&health_under(&board, &host).await, &host);
    }

    let lines = logged_lines_with(name);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(
        lines[0].trim(),
        "refused a request to the host name unlisted.check.test; if this name is yours, add it \
         to AGENT_BOARD_HOST_NAMES and restart the board"
    );
}

#[tokio::test]
async fn a_host_that_the_setting_would_not_admit_is_not_logged() {
    capture_logs();
    let board = Harness::with_config(|config| {
        config.listen = ListenAddresses::new(Vec::new(), vec!["listed.check.test".to_owned()]);
    });

    let accepted = format!("listed.check.test:{PORT}");
    assert_eq!(health_under(&board, &accepted).await.status, StatusCode::OK);

    let suffix = ".long.check.test";
    let too_long = format!("{}{suffix}", "a".repeat(254 - suffix.len()));
    for host in [
        "192.0.2.77".to_owned(),
        format!("192.0.2.77:{PORT}"),
        "localhost".to_owned(),
        "other-port.check.test:1".to_owned(),
        format!("under_score.check.test:{PORT}"),
        format!("{too_long}:{PORT}"),
        too_long,
    ] {
        assert_refused(&health_under(&board, &host).await, &host);
    }

    for unlogged in [
        "listed.check.test",
        "192.0.2.77",
        "host name localhost",
        "other-port.check.test",
        "under_score.check.test",
        suffix,
    ] {
        let lines = logged_lines_with(unlogged);
        assert!(lines.is_empty(), "{unlogged}: {lines:?}");
    }
}

#[tokio::test]
async fn a_post_to_an_unknown_path_without_json_is_a_415_not_a_404() {
    let board = Harness::new();
    let request = board
        .request(Method::POST, "/api/nowhere")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("x"))
        .unwrap();
    let reply = board.send(request).await;
    assert_eq!(reply.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(reply.error(), "send application/json");

    let without_type = board
        .send(
            board
                .request(Method::PATCH, "/api/nowhere")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(without_type.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn the_content_type_is_matched_case_sensitively_before_its_parameters() {
    let board = Harness::new();
    let with = |content_type: &'static str| {
        board
            .request(Method::POST, "/api/nowhere")
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from("{}"))
            .unwrap()
    };
    let loud = board.send(with("Application/JSON")).await;
    assert_eq!(loud.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let parameterised = board.send(with("application/json; charset=utf-8")).await;
    assert_eq!(parameterised.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_body_is_checked_before_the_host_and_the_host_before_the_route() {
    let board = Harness::new();
    let bad_body = board
        .send(
            Harness::request_to("evil.example", Method::POST, "/api/shutdown")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("[1]"))
                .unwrap(),
        )
        .await;
    assert_eq!(bad_body.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_body.error(), "the body must be a JSON object");

    let bad_host = board
        .send(
            Harness::request_to("evil.example", Method::POST, "/api/shutdown")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await;
    assert_eq!(bad_host.status, StatusCode::FORBIDDEN);
    assert_eq!(bad_host.error(), "open the board at http://127.0.0.1");
    assert!(!board.app.shutdown().is_cancelled());
}

#[tokio::test]
async fn a_bad_host_with_a_valid_body_is_a_403_even_on_an_unknown_path() {
    let board = Harness::new();
    let request = Harness::request_to(
        &format!("127.0.0.1:{}", PORT + 1),
        Method::POST,
        "/api/nowhere",
    )
    .header(header::CONTENT_TYPE, "application/json")
    .body(Body::from(json!({"title": "x"}).to_string()))
    .unwrap();
    let reply = board.send(request).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.error(), "open the board at http://127.0.0.1");
}

#[tokio::test]
async fn the_host_guard_applies_to_the_health_check_and_accepts_both_names_of_the_machine() {
    let board = Harness::new();
    for host in ["evil.example", "127.0.0.1", "localhost", "127.0.0.1:47433 "] {
        let request = Harness::request_to(host, Method::GET, "/health")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            board.send(request).await.status,
            StatusCode::FORBIDDEN,
            "{host}"
        );
    }
    let no_host = axum::http::Request::builder()
        .uri("/health")
        .body(Body::empty())
        .unwrap();
    assert_eq!(board.send(no_host).await.status, StatusCode::FORBIDDEN);

    let localhost = Harness::request_to(&format!("localhost:{PORT}"), Method::GET, "/health")
        .body(Body::empty())
        .unwrap();
    assert_eq!(board.send(localhost).await.status, StatusCode::OK);

    let upper_case = Harness::request_to(&format!("LOCALHOST:{PORT}"), Method::GET, "/health")
        .body(Body::empty())
        .unwrap();
    assert_eq!(board.send(upper_case).await.status, StatusCode::OK);
}

#[tokio::test]
async fn the_host_guard_accepts_the_configured_addresses_and_host_names() {
    let board = Harness::with_config(|config| {
        config.listen = ListenAddresses::new(
            vec!["192.168.1.20".parse().unwrap(), "fe80::1".parse().unwrap()],
            vec!["pc.lan".to_owned()],
        );
    });
    let status = |host: &'static str| {
        let board = &board;
        async move {
            let request = Harness::request_to(host, Method::GET, "/health")
                .body(Body::empty())
                .unwrap();
            board.send(request).await.status
        }
    };
    for host in [
        "192.168.1.20:47433",
        "[fe80::1]:47433",
        "pc.lan:47433",
        "PC.LAN:47433",
        "pc.lan",
        "PC.LAN",
        "localhost:47433",
    ] {
        assert_eq!(status(host).await, StatusCode::OK, "{host}");
    }
    for host in [
        "192.168.1.20",
        "192.168.1.20:1",
        "pc.lan:1",
        "other.lan",
        "other.lan:47433",
        "0.0.0.0:47433",
    ] {
        assert_eq!(status(host).await, StatusCode::FORBIDDEN, "{host}");
    }
}

#[tokio::test]
async fn health_answers_its_exact_bytes() {
    let board = Harness::new();
    let reply = board.get("/health").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, br#"{"service": "session-board"}"#);
    assert_eq!(reply.headers[header::CONTENT_TYPE], "application/json");
}

#[tokio::test]
async fn the_stylesheets_are_served_uncached_from_the_repository() {
    let board = Harness::new();
    for file in [
        "styles/tokens.css",
        "styles/base.css",
        "styles/layout.css",
        "styles/components.css",
    ] {
        let style = board.get(&format!("/{file}")).await;
        assert_eq!(style.status, StatusCode::OK, "{file}");
        assert_eq!(
            style.headers[header::CONTENT_TYPE],
            "text/css; charset=utf-8",
            "{file}"
        );
        assert_eq!(style.headers[header::CACHE_CONTROL], "no-store", "{file}");
        assert_eq!(style.body, repository_file(file), "{file}");
    }
}

#[tokio::test]
async fn the_page_its_scripts_and_the_userscript_are_served_from_the_repository() {
    let board = Harness::new();
    let page = board.get("/").await;
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(
        page.headers[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
    assert_eq!(page.body, repository_file("board.html"));

    for file in [
        "board.js",
        "terminal-queue.js",
        "terminal-size.js",
        "storage-carry-over.js",
        "page-layout.js",
        "session-follow.js",
        "session-starting.js",
        "item-rules.js",
        "session-state.js",
        "mirrored-items.js",
        "notification-rules.js",
        "push-rules.js",
        "list-update.js",
        "image-attach.js",
        "initiative-section.js",
        "deploy-hub.user.js",
        "service-worker.js",
    ] {
        let script = board.get(&format!("/{file}")).await;
        assert_eq!(script.status, StatusCode::OK, "{file}");
        assert_eq!(
            script.headers[header::CONTENT_TYPE],
            "text/javascript; charset=utf-8",
            "{file}"
        );
        assert_eq!(script.body, repository_file(file), "{file}");
    }
}

const VENDORED_FILES: [(&str, &str, &str); 3] = [
    (
        "/xterm.js",
        "text/javascript; charset=utf-8",
        "vendor/xterm/xterm.js",
    ),
    (
        "/xterm.css",
        "text/css; charset=utf-8",
        "vendor/xterm/xterm.css",
    ),
    (
        "/symbols.ttf",
        "font/ttf",
        "vendor/nerd-fonts/SymbolsNerdFontMono-Regular.ttf",
    ),
];

#[tokio::test]
async fn the_terminal_emulator_and_its_font_are_served_from_the_repository() {
    let board = Harness::new();
    for (path, content_type, file) in VENDORED_FILES {
        let reply = board.get(path).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}");
        assert_eq!(reply.headers[header::CONTENT_TYPE], content_type, "{path}");
        assert_eq!(reply.body, repository_file(file), "{path}");
    }
}

#[tokio::test]
async fn a_vendored_file_is_revalidated_through_a_content_etag() {
    let board = Harness::new();
    let mut etags = Vec::new();
    for (path, content_type, file) in VENDORED_FILES {
        let reply = board.get(path).await;
        assert_eq!(reply.headers[header::CACHE_CONTROL], "no-cache", "{path}");
        let etag = reply.headers[header::ETAG].to_str().unwrap().to_owned();
        let digits = etag.strip_prefix('"').and_then(|tag| tag.strip_suffix('"'));
        assert!(
            digits.is_some_and(|digits| digits.len() == 64
                && digits.bytes().all(|digit| digit.is_ascii_hexdigit())),
            "{path}: {etag}"
        );
        assert_eq!(board.get(path).await.headers[header::ETAG], etag, "{path}");

        for held in [
            etag.clone(),
            format!("W/{etag}"),
            format!("\"other\", {etag}"),
            "*".to_owned(),
        ] {
            let request = board
                .request(Method::GET, path)
                .header(header::IF_NONE_MATCH, &held)
                .body(Body::empty())
                .unwrap();
            let reply = board.send(request).await;
            assert_eq!(reply.status, StatusCode::NOT_MODIFIED, "{path}: {held}");
            assert!(reply.body.is_empty(), "{path}: {held}");
            assert_eq!(reply.headers[header::ETAG], etag, "{path}: {held}");
            assert_eq!(
                reply.headers[header::CACHE_CONTROL],
                "no-cache",
                "{path}: {held}"
            );
        }

        for stale in [r#""not-the-content""#, "", "garbage"] {
            let request = board
                .request(Method::GET, path)
                .header(header::IF_NONE_MATCH, stale)
                .body(Body::empty())
                .unwrap();
            let reply = board.send(request).await;
            assert_eq!(reply.status, StatusCode::OK, "{path}: {stale}");
            assert_eq!(reply.headers[header::CONTENT_TYPE], content_type);
            assert_eq!(reply.body, repository_file(file), "{path}: {stale}");
            assert_eq!(reply.headers[header::ETAG], etag, "{path}: {stale}");
        }
        etags.push(etag);
    }
    etags.sort();
    etags.dedup();
    assert_eq!(etags.len(), VENDORED_FILES.len());
}

#[tokio::test]
async fn the_icons_are_served_from_the_repository() {
    let board = Harness::new();
    for (path, content_type, file) in [
        ("/favicon.svg", "image/svg+xml", "icons/favicon.svg"),
        (
            "/favicon-badge.svg",
            "image/svg+xml",
            "icons/favicon-badge.svg",
        ),
        ("/favicon.ico", "image/x-icon", "icons/favicon.ico"),
        (
            "/apple-touch-icon.png",
            "image/png",
            "icons/apple-touch-icon.png",
        ),
    ] {
        let icon = board.get(path).await;
        assert_eq!(icon.status, StatusCode::OK, "{path}");
        assert_eq!(icon.headers[header::CONTENT_TYPE], content_type, "{path}");
        assert_eq!(icon.body, repository_file(file), "{path}");
    }
}

#[tokio::test]
async fn the_web_app_manifest_is_served_with_icons_that_are_served_as_it_names_them() {
    let board = Harness::new();
    let manifest = board.get("/manifest.webmanifest").await;
    assert_eq!(manifest.status, StatusCode::OK);
    assert_eq!(
        manifest.headers[header::CONTENT_TYPE],
        "application/manifest+json"
    );
    assert_eq!(manifest.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(manifest.body, repository_file("manifest.webmanifest"));

    let members = manifest.json();
    assert_eq!(members["display"], "standalone");
    let icons = members["icons"].as_array().expect("a list of icons");
    assert!(!icons.is_empty());
    for icon in icons {
        let source = icon["src"].as_str().expect("an icon's address");
        let reply = board.get(&format!("/{source}")).await;
        assert_eq!(reply.status, StatusCode::OK, "{source}");
        assert_eq!(
            reply.headers[header::CONTENT_TYPE],
            icon["type"].as_str().expect("an icon's type"),
            "{source}"
        );
    }
}

#[tokio::test]
async fn a_known_path_with_another_method_is_a_404_not_a_405() {
    let board = Harness::new();
    let reply = board.post("/api/board", &json!({})).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.error(), "nothing at POST /api/board");

    let reply = board.get("/api/shutdown").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.error(), "nothing at GET /api/shutdown");

    let page = board.post("/", &json!({})).await;
    assert_eq!(page.error(), "nothing at POST /");
}

#[tokio::test]
async fn a_path_is_matched_as_it_was_sent() {
    let board = Harness::new();
    board.write_board("a b", &json!({"version": 1, "session": {}, "items": {}}));
    for path in [
        "/api/sessions/a%20b",
        "/api/sessions/s%2e",
        "/api/sessions/.hidden",
        "/api/board/",
        "/api//board",
        "/api/sessions/s/",
    ] {
        let reply = board.get(path).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(reply.error(), format!("nothing at GET {path}"));
    }
}

#[tokio::test]
async fn other_methods_are_unsupported_whatever_else_is_wrong_with_the_request() {
    let board = Harness::new();
    for method in [Method::PUT, Method::HEAD, Method::DELETE, Method::OPTIONS] {
        let request = Harness::request_to("evil.example", method.clone(), "/api/board")
            .body(Body::empty())
            .unwrap();
        let reply = board.send(request).await;
        assert_eq!(reply.status, StatusCode::NOT_IMPLEMENTED, "{method}");
        assert_eq!(reply.headers[header::CONTENT_TYPE], "application/json");
        let expected = format!(r#"{{"error": "unsupported method {method}"}}"#);
        if method == Method::HEAD {
            // The router drops the body of a reply to HEAD, and keeps its length.
            assert_eq!(
                reply.headers[header::CONTENT_LENGTH],
                expected.len().to_string()
            );
        } else {
            assert_eq!(reply.text(), expected);
        }
    }
}

#[tokio::test]
async fn every_reply_says_not_to_cache_it() {
    let board = Harness::new();
    board.write_board("s", &json!({"version": 1, "session": {}, "items": {}}));
    let requests = vec![
        board
            .request(Method::GET, "/health")
            .body(Body::empty())
            .unwrap(),
        board.request(Method::GET, "/").body(Body::empty()).unwrap(),
        board
            .request(Method::GET, "/board.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/terminal-queue.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/terminal-size.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/page-layout.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/session-follow.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/session-starting.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/storage-carry-over.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/item-rules.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/session-state.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/mirrored-items.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/notification-rules.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/push-rules.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/service-worker.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/list-update.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/image-attach.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/initiative-section.js")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/api/board")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/api/sessions/none")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::GET, "/nowhere")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::PUT, "/api/board")
            .body(Body::empty())
            .unwrap(),
        board
            .request(Method::POST, "/api/board")
            .body(Body::empty())
            .unwrap(),
        Harness::request_to("evil.example", Method::GET, "/api/board")
            .body(Body::empty())
            .unwrap(),
    ];
    for request in requests {
        let description = format!("{} {}", request.method(), request.uri());
        let reply = board.send(request).await;
        assert_eq!(
            reply.headers[header::CACHE_CONTROL],
            "no-store",
            "{description}"
        );
    }
}

#[tokio::test]
async fn a_body_that_is_no_json_object_is_refused() {
    let board = Harness::new();
    let send = |body: &'static str| {
        let request = board
            .request(Method::PATCH, "/api/sessions/s/items/i")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap();
        board.send(request)
    };
    let invalid = send("{").await;
    assert_eq!(
        (invalid.status, invalid.error()),
        (StatusCode::BAD_REQUEST, "the body is not valid JSON".into())
    );
    let blank = send("  ").await;
    assert_eq!(blank.error(), "the body is not valid JSON");
    for body in ["[]", "1", "\"x\"", "null"] {
        let reply = send(body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(reply.error(), "the body must be a JSON object");
    }
}

#[tokio::test]
async fn an_empty_body_is_an_empty_object() {
    let board = Harness::new();
    board.write_board(
        "s",
        &json!({"version": 1, "seq": 1, "session": {}, "items": {}, "deliveries": {}}),
    );
    let request = board
        .request(Method::POST, "/api/sessions/s/archived")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::empty())
        .unwrap();
    let reply = board.send(request).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["archived"], true);
}

#[tokio::test]
async fn the_query_of_a_get_is_decoded_into_its_input() {
    let board = Harness::new();
    let reply = board
        .get("/api/deploy-requests?url=https%3A%2F%2Fgithub.com%2Facmegroup%2Fshop%2Fpull%2F7&url=https%3A%2F%2Fgithub.com%2Facmegroup%2Fshop%2Fpull%2F8&gap=")
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.json(),
        json!({"item": null, "session": null, "hubListening": false})
    );

    let blank = board.get("/api/deploy-requests?url=").await;
    assert_eq!(blank.status, StatusCode::BAD_REQUEST);
    assert_eq!(blank.error(), "expected the URL of a GitHub pull request");
}

#[tokio::test]
async fn a_body_past_the_limit_is_refused() {
    let board = Harness::new();
    let request = board
        .request(Method::POST, "/api/board")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_LENGTH, 9 * 1024 * 1024)
        .body(Body::from(vec![b' '; 9 * 1024 * 1024]))
        .unwrap();
    assert_eq!(
        board.send(request).await.status,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

const TERMINAL: &str = "/api/sessions/s/terminal";

fn terminal_request(origin: Option<&str>) -> axum::http::request::Builder {
    let request = Harness::request_to(&format!("127.0.0.1:{PORT}"), Method::GET, TERMINAL);
    match origin {
        Some(origin) => request.header(header::ORIGIN, origin),
        None => request,
    }
}

#[tokio::test]
async fn the_terminal_checks_the_host_then_the_origin_then_the_upgrade() {
    let board = Harness::new();
    let own_origin = format!("http://127.0.0.1:{PORT}");

    let bad_host = board
        .send(
            Harness::request_to("evil.example", Method::GET, TERMINAL)
                .header(header::ORIGIN, "http://evil.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(bad_host.status, StatusCode::FORBIDDEN);
    assert_eq!(bad_host.error(), "open the board at http://127.0.0.1");

    for origin in [
        None,
        Some("http://evil.example"),
        Some("null"),
        Some("https://127.0.0.1:47433"),
        Some("http://127.0.0.1:47433/"),
        Some("http://127.0.0.1"),
    ] {
        let reply = board
            .send(terminal_request(origin).body(Body::empty()).unwrap())
            .await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{origin:?}");
        assert_eq!(reply.error(), "this page may not open the terminal");
    }

    let plain = board
        .send(
            terminal_request(Some(&own_origin))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(plain.status, StatusCode::BAD_REQUEST);
    assert_eq!(plain.error(), "expected a WebSocket upgrade");
}

#[tokio::test]
async fn the_terminal_path_is_only_a_get_with_a_valid_session_id() {
    let board = Harness::new();
    let own_origin = format!("http://127.0.0.1:{PORT}");

    let invalid = board
        .send(
            Harness::request_to(
                &format!("127.0.0.1:{PORT}"),
                Method::GET,
                "/api/sessions/s%20x/terminal",
            )
            .header(header::ORIGIN, own_origin)
            .body(Body::empty())
            .unwrap(),
        )
        .await;
    assert_eq!(invalid.status, StatusCode::NOT_FOUND);

    let post = board.post(TERMINAL, &json!({})).await;
    assert_eq!(post.status, StatusCode::NOT_FOUND);
}
