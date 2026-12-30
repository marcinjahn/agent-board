#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use board_noctalia::{FILES, PLUGIN_ID, VERSION, id_of};

const NEWEST_PLUGIN_API: i64 = 43;

fn manifest() -> &'static str {
    let file = FILES
        .iter()
        .find(|file| file.path == "plugin.toml")
        .expect("the plugin has a manifest");
    std::str::from_utf8(file.content).expect("the manifest is text")
}

#[test]
fn the_constants_are_those_of_the_manifest() {
    let table: toml::Table = manifest().parse().expect("the manifest parses");

    assert_eq!(table["id"].as_str(), Some(PLUGIN_ID));
    assert_eq!(table["version"].as_str(), Some(VERSION));
    assert!(table["plugin_api"].as_integer().unwrap() <= NEWEST_PLUGIN_API);
}

#[test]
fn the_id_of_a_manifest_is_read() {
    assert_eq!(id_of(manifest()).as_deref(), Some(PLUGIN_ID));
    assert_eq!(
        id_of("id = \"someone/clock\"\nname = \"Clock\"\n").as_deref(),
        Some("someone/clock")
    );
}

#[test]
fn a_manifest_without_a_readable_id_has_none() {
    assert_eq!(id_of("name = \"Clock\"\n"), None);
    assert_eq!(id_of("id = 7\n"), None);
    assert_eq!(id_of("this is not a manifest"), None);
}
