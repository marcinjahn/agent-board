#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::path::Path;

use crate::common::{self, Harness, PORT, page_build_file, page_build_names};
use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

const HTML: &str = "text/html; charset=utf-8";
const JAVASCRIPT: &str = "text/javascript; charset=utf-8";
const NO_STORE: &str = "no-store";
const NO_CACHE: &str = "no-cache";
const FOREVER: &str = "public, max-age=31536000, immutable";

fn assert_served(reply: &common::Reply, path: &str, content_type: &str, caching: &str) {
    assert_eq!(reply.status, StatusCode::OK, "{path}");
    assert_eq!(reply.headers[header::CONTENT_TYPE], content_type, "{path}");
    assert_eq!(reply.headers[header::CACHE_CONTROL], caching, "{path}");
}

/// The names of the page build's files that have a hash in them.
fn hashed_names() -> Vec<String> {
    let names: Vec<_> = page_build_names()
        .into_iter()
        .filter(|name| name.starts_with("assets/"))
        .collect();
    assert!(!names.is_empty(), "the page build has files under assets/");
    names
}

/// The addresses in the page's `src` and `href` attributes.
fn addresses_in(html: &str) -> Vec<&str> {
    [" src=\"", " href=\""]
        .into_iter()
        .flat_map(|attribute| html.split(attribute).skip(1))
        .filter_map(|rest| rest.split('"').next())
        .collect()
}

#[tokio::test]
async fn the_addresses_that_never_change_are_served_with_their_types_and_caching() {
    let board = Harness::new();
    for (path, name, content_type, caching) in [
        ("/", "index.html", HTML, NO_CACHE),
        ("/favicon.svg", "favicon.svg", "image/svg+xml", NO_STORE),
        (
            "/favicon-badge.svg",
            "favicon-badge.svg",
            "image/svg+xml",
            NO_STORE,
        ),
        ("/favicon.ico", "favicon.ico", "image/x-icon", NO_STORE),
        (
            "/apple-touch-icon.png",
            "apple-touch-icon.png",
            "image/png",
            NO_STORE,
        ),
        ("/icon-192.png", "icon-192.png", "image/png", NO_STORE),
        ("/icon-512.png", "icon-512.png", "image/png", NO_STORE),
        (
            "/icon-maskable-512.png",
            "icon-maskable-512.png",
            "image/png",
            NO_STORE,
        ),
        ("/symbols.ttf", "symbols.ttf", "font/ttf", NO_CACHE),
        (
            "/symbols-licences.txt",
            "symbols-licences.txt",
            "text/plain; charset=utf-8",
            NO_STORE,
        ),
        ("/symbols-v2.ttf", "symbols-v2.ttf", "font/ttf", NO_CACHE),
        (
            "/symbols-v2-licences.txt",
            "symbols-v2-licences.txt",
            "text/plain; charset=utf-8",
            NO_STORE,
        ),
        (
            "/deploy-hub.user.js",
            "deploy-hub.user.js",
            JAVASCRIPT,
            NO_STORE,
        ),
        (
            "/service-worker.js",
            "service-worker.js",
            JAVASCRIPT,
            NO_STORE,
        ),
        (
            "/manifest.webmanifest",
            "manifest.webmanifest",
            "application/manifest+json",
            NO_STORE,
        ),
    ] {
        let reply = board.get(path).await;
        assert_served(&reply, path, content_type, caching);
        assert_eq!(reply.body, page_build_file(name), "{path}");
        assert_eq!(
            reply.headers.contains_key(header::ETAG),
            caching == NO_CACHE,
            "{path}"
        );
    }
}

#[tokio::test]
async fn every_file_of_the_page_build_is_served_under_its_name() {
    let board = Harness::new();
    for name in page_build_names() {
        let path = format!("/{name}");
        let reply = board.get(&path).await;
        if name == "index.html" {
            assert_eq!(reply.status, StatusCode::NOT_FOUND);
            continue;
        }
        let extension = Path::new(&name).extension().and_then(|text| text.to_str());
        let content_type = match extension.expect("an extension") {
            "js" => JAVASCRIPT,
            "css" => "text/css; charset=utf-8",
            "svg" => "image/svg+xml",
            "ico" => "image/x-icon",
            "png" => "image/png",
            "ttf" => "font/ttf",
            "txt" => "text/plain; charset=utf-8",
            "webmanifest" => "application/manifest+json",
            other => panic!("{name}: no content type is expected for {other}"),
        };
        let caching = if name.starts_with("assets/") {
            FOREVER
        } else if ["symbols.ttf", "symbols-v2.ttf"].contains(&name.as_str()) {
            NO_CACHE
        } else {
            NO_STORE
        };
        assert_served(&reply, &path, content_type, caching);
        assert_eq!(reply.body, page_build_file(&name), "{path}");
    }
}

#[tokio::test]
async fn a_refused_request_for_a_file_that_is_kept_forever_is_not_cached() {
    let board = Harness::new();
    for name in hashed_names() {
        let path = format!("/{name}");

        let posted = board.post(&path, &json!({})).await;
        assert_eq!(posted.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(posted.headers[header::CACHE_CONTROL], NO_STORE, "{path}");

        let foreign = Harness::request_to(&format!("evil.example:{PORT}"), Method::GET, &path)
            .body(Body::empty())
            .expect("request");
        let refused = board.send(foreign).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(refused.headers[header::CACHE_CONTROL], NO_STORE, "{path}");
    }
}

#[tokio::test]
async fn a_path_that_names_no_file_of_the_page_build_is_not_found() {
    let board = Harness::new();
    for path in [
        "/index.html",
        "/unknown.js",
        "/assets",
        "/assets/",
        "/assets/unknown-00000000.js",
        "/assets/../favicon.svg",
        "/assets/..%2Ffavicon.svg",
        "/assets/%2e%2e/favicon.svg",
        "/./favicon.svg",
        "//favicon.svg",
        "/%2Ffavicon.svg",
        "/favicon.svg/",
        "/Favicon.svg",
        "/../package.json",
        "/%2e%2e/package.json",
        "/..%2Fpackage.json",
        "/../dist/favicon.svg",
    ] {
        let reply = board.get(path).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(reply.error(), format!("nothing at GET {path}"));
        assert_eq!(reply.headers[header::CACHE_CONTROL], NO_STORE, "{path}");
    }
}

/// The file `name` at `path` comes with a strong `ETag` of its content, and a request that names it
/// gets an empty 304.
async fn assert_revalidated(path: &str, name: &str, content_type: &str) {
    let board = Harness::new();
    let etag = board.get(path).await.headers[header::ETAG]
        .to_str()
        .expect("a readable ETag")
        .to_owned();
    let digits = etag.strip_prefix('"').and_then(|tag| tag.strip_suffix('"'));
    assert!(
        digits
            .is_some_and(|digits| digits.len() == 64
                && digits.bytes().all(|digit| digit.is_ascii_hexdigit())),
        "{etag}"
    );
    let asking_with = |held: &str| {
        let request = board
            .request(Method::GET, path)
            .header(header::IF_NONE_MATCH, held)
            .body(Body::empty())
            .expect("request");
        board.send(request)
    };

    for held in [
        etag.clone(),
        format!("W/{etag}"),
        format!("\"other\", {etag}"),
        "*".to_owned(),
    ] {
        let reply = asking_with(&held).await;
        assert_eq!(reply.status, StatusCode::NOT_MODIFIED, "{held}");
        assert!(reply.body.is_empty(), "{held}");
        assert_eq!(reply.headers[header::ETAG], etag, "{held}");
        assert_eq!(reply.headers[header::CACHE_CONTROL], NO_CACHE, "{held}");
    }
    for stale in [r#""not-the-content""#, "", "garbage"] {
        let reply = asking_with(stale).await;
        assert_served(&reply, path, content_type, NO_CACHE);
        assert_eq!(reply.body, page_build_file(name), "{stale}");
        assert_eq!(reply.headers[header::ETAG], etag, "{stale}");
    }
}

#[tokio::test]
async fn the_symbols_font_is_revalidated_through_a_content_etag() {
    assert_revalidated("/symbols.ttf", "symbols.ttf", "font/ttf").await;
}

#[tokio::test]
async fn the_page_is_revalidated_through_a_content_etag() {
    assert_revalidated("/", "index.html", HTML).await;
}

#[tokio::test]
async fn the_service_workers_file_is_never_kept() {
    let board = Harness::new();
    let path = "/service-worker.js";
    let request = board
        .request(Method::GET, path)
        .header(header::IF_NONE_MATCH, "*")
        .body(Body::empty())
        .expect("request");

    let reply = board.send(request).await;

    assert_served(&reply, path, JAVASCRIPT, NO_STORE);
    assert!(!reply.headers.contains_key(header::ETAG));
}

#[tokio::test]
async fn the_web_app_manifest_names_icons_that_are_served_as_it_names_them() {
    let board = Harness::new();
    let members = board.get("/manifest.webmanifest").await.json();
    assert_eq!(members["display"], "standalone");
    assert_eq!(
        members.get("id"),
        None,
        "an id resolves against the origin, so boards below different paths would share it"
    );
    let icons = members["icons"].as_array().expect("a list of icons");
    assert_ne!(icons.as_slice(), &[] as &[Value]);
    for icon in icons {
        let source = icon["src"].as_str().expect("an icon's address");
        let content_type = icon["type"].as_str().expect("an icon's type");
        let reply = board.get(&format!("/{source}")).await;
        assert_served(&reply, source, content_type, NO_STORE);
    }
}

#[tokio::test]
async fn the_page_asks_for_files_that_are_served() {
    let board = Harness::new();
    let page = board.get("/").await;
    let addresses = addresses_in(page.text());
    for name in hashed_names() {
        assert!(
            addresses.contains(&format!("./{name}").as_str()),
            "the page loads {name}"
        );
    }
    for address in addresses {
        let path = format!("/{}", address.trim_start_matches("./"));
        assert_eq!(board.get(&path).await.status, StatusCode::OK, "{address}");
    }
}

#[tokio::test]
async fn the_page_loads_nothing_from_another_site() {
    let board = Harness::new();

    let page = board.get("/").await;

    assert_eq!(page.status, StatusCode::OK);
    let html = page.text();
    assert!(
        html.starts_with("<!doctype html>"),
        "a standards-mode document starts with a doctype"
    );
    assert_eq!(
        html.matches("<style").count(),
        1,
        "besides the ground it is first painted on, the page's styles are its stylesheets"
    );
    let mut served = vec![("/".to_owned(), html.to_owned())];
    for name in hashed_names() {
        let path = format!("/{name}");
        let file = board.get(&path).await;
        assert_eq!(file.status, StatusCode::OK, "{path}");
        served.push((path, file.text().to_owned()));
    }
    for (path, text) in served {
        for fetched_elsewhere in [
            r#"href="http"#,
            r#"href="//"#,
            r#"src="http"#,
            r#"src="//"#,
            "@import",
            "url(http",
            "url(//",
            r#"url("http"#,
            r#"url("//"#,
            "fonts.googleapis",
        ] {
            assert!(
                !text.contains(fetched_elsewhere),
                "{path} must not contain {fetched_elsewhere}"
            );
        }
    }
}
