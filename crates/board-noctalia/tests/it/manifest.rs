#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;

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

/// The word that follows each occurrence of `command`.
fn ids_after<'a>(text: &'a str, command: &str) -> Vec<&'a str> {
    text.split(command)
        .skip(1)
        .filter_map(|rest| rest.split([' ', '`']).next())
        .collect()
}

#[test]
fn the_document_names_the_plugin_by_its_id() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/noctalia.md");
    let document = fs::read_to_string(path).expect("docs/noctalia.md");
    // A command that the prose wraps onto the next line is still one command.
    let text = document.split_whitespace().collect::<Vec<_>>().join(" ");

    let enabled = ids_after(&text, "noctalia msg plugins enable ");
    let disabled = ids_after(&text, "noctalia msg plugins disable ");
    let placed = text
        .split("type = \"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"')?.0.strip_suffix(":mark"))
        .collect();

    for (form, ids) in [
        ("to enable", enabled),
        ("to disable", disabled),
        ("of the widget's type", placed),
    ] {
        assert!(!ids.is_empty(), "docs/noctalia.md has no id {form}");
        for id in ids {
            assert_eq!(id, PLUGIN_ID, "the id {form} in docs/noctalia.md");
        }
    }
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
