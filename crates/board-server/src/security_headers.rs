//! What a browser may do with a page the server answers with, told in headers on every reply.

use axum::http::HeaderValue;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};

use crate::assets;

pub(crate) const FRAME_OPTIONS: HeaderValue = HeaderValue::from_static("DENY");

/// The `Content-Security-Policy` of the embedded page: it loads only what the server itself
/// serves, and runs no inline script but its own.
pub(crate) fn content_security_policy() -> HeaderValue {
    // Without a page build there is no page, and so no script to let run.
    let page = assets::page().map(|page| page.data).unwrap_or_default();
    let policy = policy_for(&String::from_utf8_lossy(&page));
    // The policy is visible ASCII, which a header always takes; were it not, nothing would load.
    HeaderValue::try_from(policy)
        .unwrap_or_else(|_| HeaderValue::from_static("default-src 'none'"))
}

fn policy_for(page: &str) -> String {
    let scripts: String = inline_scripts(page)
        .map(|script| format!(" 'sha256-{}'", STANDARD.encode(Sha256::digest(script))))
        .collect();
    // Styles may stand inline, as the terminal writes its own. A hash among them would make a
    // browser ignore `'unsafe-inline'`.
    format!(
        "default-src 'self'; script-src 'self'{scripts}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' blob:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; \
         object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
    )
}

/// The texts of the `script` elements of `page` that have no `src`, as they are hashed.
fn inline_scripts(page: &str) -> impl Iterator<Item = &str> {
    // Of the same length as the page, so that a place in one is that place in the other.
    let lower = page.to_ascii_lowercase();
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let tag = at + lower[at..].find("<script")?;
            if let Some(comment) = lower[at..tag].find("<!--") {
                let comment = at + comment;
                at = comment + lower[comment..].find("-->")? + "-->".len();
                continue;
            }
            let start = tag + lower[tag..].find('>')? + 1;
            let end = start + lower[start..].find("</script")?;
            at = end;
            let has_source = lower[tag..start]
                .split_ascii_whitespace()
                .any(|attribute| attribute.starts_with("src="));
            if !has_source {
                return Some(&page[start..end]);
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_scripts_without_a_source_are_inline() {
        let page = concat!(
            "<!-- <script>in a comment</script> -->",
            "<SCRIPT>\n  first();\n</SCRIPT>",
            "<script type=\"module\" crossorigin src=\"./assets/page.js\"></script>",
            "<style>p {}</style>",
            "<script data-src=\"x\">second()</script>",
        );

        let scripts: Vec<&str> = inline_scripts(page).collect();

        assert_eq!(scripts, ["\n  first();\n", "second()"]);
    }

    #[test]
    fn each_inline_script_is_named_by_its_hash_and_no_style_is() {
        let policy = policy_for("<script>abc</script><style>p {}</style>");

        // The SHA-256 of "abc", a published test vector.
        assert!(
            policy.contains(
                "script-src 'self' 'sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0='; "
            ),
            "{policy}"
        );
        assert!(
            policy.contains("style-src 'self' 'unsafe-inline'; "),
            "{policy}"
        );
        assert_eq!(policy.matches("'unsafe-inline'").count(), 1, "{policy}");
    }
}
