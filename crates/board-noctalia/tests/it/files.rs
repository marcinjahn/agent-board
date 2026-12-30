#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use board_noctalia::{DIRECTORY, FILES, VERSION};
use sha2::{Digest as _, Sha256};

/// The version whose files `RECORDED_DIGEST` was made of.
const RECORDED_VERSION: &str = "1.0.0";
const RECORDED_DIGEST: &str = "9d09d5d8f496624c2ed8686bdd87749baba474008ca4eb8b01b1210903950c3e";

fn plugin_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../noctalia")
        .join(DIRECTORY)
}

fn files_under(directory: &Path, prefix: &str, found: &mut BTreeMap<String, Vec<u8>>) {
    for entry in fs::read_dir(directory).expect("the directory can be listed") {
        let entry = entry.expect("the entry can be read");
        let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type().expect("the entry has a type").is_dir() {
            files_under(&entry.path(), &format!("{path}/"), found);
        } else {
            found.insert(path, fs::read(entry.path()).expect("the file can be read"));
        }
    }
}

fn digest() -> String {
    let mut files: Vec<_> = FILES.iter().collect();
    files.sort_by_key(|file| file.path);
    let mut hasher = Sha256::new();
    for file in files {
        // The lengths keep a byte from moving between a path and a content unnoticed.
        hasher.update((file.path.len() as u64).to_le_bytes());
        hasher.update(file.path);
        hasher.update((file.content.len() as u64).to_le_bytes());
        hasher.update(file.content);
    }
    hasher
        .finalize()
        .iter()
        .fold(String::new(), |mut text, byte| {
            write!(text, "{byte:02x}").expect("a string can be written to");
            text
        })
}

#[test]
fn the_binary_carries_every_file_of_the_plugin() {
    let mut on_disk = BTreeMap::new();
    files_under(&plugin_directory(), "", &mut on_disk);
    let carried: BTreeMap<_, _> = FILES
        .iter()
        .map(|file| (file.path.to_owned(), file.content.to_owned()))
        .collect();

    assert_eq!(FILES.len(), carried.len(), "a path is listed twice");
    assert_eq!(
        carried.keys().collect::<Vec<_>>(),
        on_disk.keys().collect::<Vec<_>>()
    );
    for (path, content) in &carried {
        assert!(
            content == &on_disk[path],
            "{path} differs from the directory"
        );
    }
}

#[test]
fn changed_files_come_with_a_new_version() {
    assert!(
        VERSION == RECORDED_VERSION && digest() == RECORDED_DIGEST,
        "the plugin's files changed: raise `version` in plugin.toml and `VERSION`, then record \
         that version here with the new digest {}",
        digest()
    );
}
