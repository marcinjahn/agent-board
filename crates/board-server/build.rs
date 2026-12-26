//! Stops the build when there is no page to embed, and has the crate built again when the page
//! changes.

use std::path::Path;

const PAGE_BUILD: &str = "../../web/dist";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={PAGE_BUILD}");
    if !Path::new(PAGE_BUILD).join("index.html").is_file() {
        println!(
            "cargo::error=web/dist/index.html is missing, so run `npm ci` and `npm run build` in \
             web/ before building the server"
        );
    }
}
