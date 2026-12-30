//! The files of the page build, `web/dist`, each found by its name: a new one needs no line here.

use std::borrow::Cow;
use std::path::Path;

use rust_embed::RustEmbed;

use crate::error::Error;

/// Release builds embed the files; debug builds read them from disk on every request.
#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct PageBuild;

/// Served at `/` only, never under its name.
const PAGE: &str = "index.html";

/// Too large to fetch at every load, and without a hash in their names.
const SYMBOLS_FONTS: [&str; 2] = ["symbols.ttf", "symbols-v2.ttf"];

/// The directory of the files that have a hash of their content in their names.
const HASHED: &str = "assets/";

const API: &str = "/api/";

/// How long a browser may keep a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caching {
    /// It is fetched again every time.
    Never,
    /// It is kept, and the server is asked before each use whether it is still the same.
    Revalidated,
    /// Its name never stands for other content.
    Forever,
}

/// A file of the page build, with the SHA-256 of its bytes.
pub(crate) struct Asset {
    pub(crate) data: Cow<'static, [u8]>,
    pub(crate) sha256: [u8; 32],
    pub(crate) content_type: &'static str,
    pub(crate) caching: Caching,
}

pub(crate) fn page() -> Result<Asset, Error> {
    named::<PageBuild>(PAGE).ok_or(Error::MissingAsset(PAGE))
}

/// The file at the address `path`, if there is one. The page itself is not among them.
pub(crate) fn file(path: &str) -> Option<Asset> {
    file_in::<PageBuild>(path)
}

/// Whether [`file`] has a file at `path`, told without reading it.
pub(crate) fn has_file(path: &str) -> bool {
    name_at(path).is_some_and(holds::<PageBuild>)
}

fn file_in<Files: RustEmbed>(path: &str) -> Option<Asset> {
    named::<Files>(name_at(path)?)
}

/// The name of the file that the address `path` can stand for.
fn name_at(path: &str) -> Option<&str> {
    if path.starts_with(API) {
        return None;
    }
    path.strip_prefix('/').filter(|&name| name != PAGE)
}

fn holds<Files: RustEmbed>(name: &str) -> bool {
    Files::iter().any(|held| held == name)
}

fn named<Files: RustEmbed>(name: &str) -> Option<Asset> {
    // Only a name of the set is looked up: reading from disk, `get` would also follow a path that
    // leads through the directory.
    let file = holds::<Files>(name).then(|| Files::get(name)).flatten()?;
    Some(Asset {
        sha256: file.metadata.sha256_hash(),
        data: file.data,
        content_type: content_type(name).unwrap_or("application/octet-stream"),
        caching: caching(name),
    })
}

fn content_type(name: &str) -> Option<&'static str> {
    Some(match Path::new(name).extension()?.to_str()? {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "png" => "image/png",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        _ => return None,
    })
}

fn caching(name: &str) -> Caching {
    if name.starts_with(HASHED) {
        Caching::Forever
    } else if name == PAGE || SYMBOLS_FONTS.contains(&name) {
        Caching::Revalidated
    } else {
        Caching::Never
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(RustEmbed)]
    #[folder = "tests/fixtures/page-build"]
    struct MadeUpBuild;

    #[test]
    fn a_file_is_found_by_its_name_alone() {
        for (path, start, content_type, caching) in [
            (
                "/sample.js",
                "/* A made-up file at the root",
                "text/javascript; charset=utf-8",
                Caching::Never,
            ),
            (
                "/assets/sample-1a2B_3c-.css",
                "/* A made-up file with a hash",
                "text/css; charset=utf-8",
                Caching::Forever,
            ),
            (
                "/nested/notes.unknown",
                "A made-up file of a type",
                "application/octet-stream",
                Caching::Never,
            ),
        ] {
            let file = file_in::<MadeUpBuild>(path).expect(path);

            assert!(file.data.starts_with(start.as_bytes()), "{path}");
            assert_eq!(file.content_type, content_type, "{path}");
            assert_eq!(file.caching, caching, "{path}");
        }
    }

    #[test]
    fn nothing_but_the_address_of_a_file_is_found() {
        for path in [
            "",
            "/",
            "sample.js",
            "/unknown.js",
            "/sample",
            "/Sample.js",
            "/sample.js/",
            "/notes.unknown",
            "/nested",
            "/nested/",
            "/./sample.js",
            "//sample.js",
            "/nested/../sample.js",
            "/nested//notes.unknown",
            "/..",
            "/../page-build/sample.js",
            "/../../it/main.rs",
            "/%2e%2e/page-build/sample.js",
            "/nested%2Fnotes.unknown",
            "/nested\\notes.unknown",
            "/..\\page-build\\sample.js",
        ] {
            assert!(file_in::<MadeUpBuild>(path).is_none(), "{path}");
        }
        let absolute = concat!(
            "/",
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/page-build/sample.js"
        );
        assert!(file_in::<MadeUpBuild>(absolute).is_none(), "{absolute}");
    }

    #[test]
    fn the_page_is_not_found_under_its_name() {
        assert!(named::<MadeUpBuild>(PAGE).is_some());
        assert!(file_in::<MadeUpBuild>("/index.html").is_none());
    }

    #[test]
    fn a_file_never_stands_in_front_of_the_api() {
        assert!(named::<MadeUpBuild>("api/board").is_some());
        assert!(file_in::<MadeUpBuild>("/api/board").is_none());
    }

    #[test]
    fn every_file_of_the_page_build_has_a_known_content_type() {
        for name in PageBuild::iter() {
            assert!(content_type(&name).is_some(), "{name}");
        }
    }
}
