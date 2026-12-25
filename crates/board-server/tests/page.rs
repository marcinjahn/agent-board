mod common;

use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use common::Harness;

#[tokio::test]
async fn the_views_script_is_served_as_the_other_page_scripts() {
    let board = Harness::new();

    let views = board.get("/views.js").await;
    let other = board.get("/list-update.js").await;

    assert_eq!(views.status, StatusCode::OK);
    assert!(views.text().contains("root.Views = factory()"));
    for header in [CONTENT_TYPE, CACHE_CONTROL] {
        assert_eq!(views.headers.get(&header), other.headers.get(&header));
    }
}

#[tokio::test]
async fn a_path_below_views_that_names_no_module_is_not_found() {
    let board = Harness::new();

    for path in [
        "/views",
        "/views/",
        "/views/unknown.js",
        "/views/../views.js",
        "/views/../board.html",
        "/views/%2e%2e/views.js",
        "/views/..%2Fviews.js",
        "/views/%2Fviews.js",
        "/views//views.js",
        "/views/views.json",
    ] {
        assert_eq!(
            board.get(path).await.status,
            StatusCode::NOT_FOUND,
            "{path}"
        );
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
    assert!(
        !html.contains("<style"),
        "the page's styles are its stylesheets"
    );
    let mut served = vec![("/", html.to_owned())];
    for path in [
        "/styles/tokens.css",
        "/styles/base.css",
        "/styles/layout.css",
        "/styles/components.css",
        "/board.js",
    ] {
        let file = board.get(path).await;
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
