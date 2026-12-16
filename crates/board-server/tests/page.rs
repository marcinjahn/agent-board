mod common;

use axum::http::StatusCode;
use common::Harness;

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
    for fetched_elsewhere in [
        r#"href="http"#,
        r#"href="//"#,
        r#"src="http"#,
        r#"src="//"#,
        "@import",
        "url(http",
        "url(//",
        "fonts.googleapis",
    ] {
        assert!(
            !html.contains(fetched_elsewhere),
            "the page must not contain {fetched_elsewhere}"
        );
    }
}
