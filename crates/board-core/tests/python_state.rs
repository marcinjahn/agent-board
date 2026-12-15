//! The state files the Python board wrote, read and written back by the Rust store.
//!
//! The fixtures in `tests/fixtures/python-state` come from the real Python server, as
//! `generate.sh` there describes. Every test works on a copy in a temporary state directory.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::{Path, PathBuf};

use board_core::events::EventLog;
use board_core::json::to_compact_text;
use board_core::store::{BOARD_VERSION, Store};
use serde_json::{Map, Value};
use tempfile::TempDir;

/// The boards the Python server wrote in the current format version.
const VERSIONED: [&str; 2] = ["rich", "plain"];
const LEGACY: &str = "legacy";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/python-state")
        .join(name)
}

/// A state directory holding copies of the given boards, named by session id.
fn state_with_boards(sids: &[&str]) -> (TempDir, Store) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let store = Store::new(directory.path());
    fs::create_dir(store.boards_dir()).expect("boards directory");
    for sid in sids {
        fs::copy(fixture(&format!("{sid}.json")), store.board_file(sid)).expect("copy fixture");
    }
    (directory, store)
}

fn parsed(file: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(file).expect("readable")).expect("JSON")
}

/// The value as compact text, in which objects keep the order of their keys. Comparing values
/// themselves would not notice a reordering.
fn in_order(value: &Value) -> String {
    serde_json::to_string(value).expect("serializes")
}

fn object_mut(value: &mut Value) -> &mut Map<String, Value> {
    value.as_object_mut().expect("an object")
}

#[test]
fn a_board_the_python_server_wrote_is_saved_back_byte_for_byte() {
    for sid in VERSIONED {
        let (_directory, store) = state_with_boards(&[sid]);
        let file = store.board_file(sid);
        let written = fs::read(&file).expect("readable");

        let board = store.load(sid).expect("reads");
        store.save(sid, &board).expect("saves");

        assert_eq!(fs::read(&file).expect("readable"), written, "board {sid}");
    }
}

#[test]
fn changing_known_fields_keeps_every_other_key_and_its_place() {
    let (_directory, store) = state_with_boards(&["rich"]);
    let file = store.board_file("rich");
    let original = parsed(&file);
    let original_text = fs::read_to_string(&file).expect("readable");

    let mut board = store.load("rich").expect("reads");
    board.session_mut().set_updated_at("2031-01-02T03:04:05Z");
    board
        .item_mut("ship")
        .expect("the action")
        .set_status("done");
    store.save("rich", &board).expect("saves");

    assert_ne!(fs::read_to_string(&file).expect("readable"), original_text);
    let mut expected = original;
    expected["session"]["updatedAt"] = "2031-01-02T03:04:05Z".into();
    expected["items"]["ship"]["status"] = "done".into();
    assert_eq!(in_order(&parsed(&file)), in_order(&expected));
}

/// Removes from the saved board what the upgrade of an unversioned board adds, so that what is
/// left must be the original board.
fn without_upgrade_additions(saved: &mut Value, original: &Value) {
    let saved = object_mut(saved);
    for key in ["version", "seq", "deliveries"] {
        if original.get(key).is_none() {
            saved.shift_remove(key);
        }
    }
    for (id, item) in object_mut(saved.get_mut("items").expect("items")) {
        let original_item = &original["items"][id.as_str()];
        let item = object_mut(item);
        if original_item.get("seq").is_none() {
            item.shift_remove("seq");
        }
        if let Some(user) = item.get_mut("user").and_then(Value::as_object_mut)
            && original_item["user"].get("seq").is_none()
        {
            user.shift_remove("seq");
        }
    }
}

#[test]
fn an_unversioned_board_is_upgraded_in_memory_and_keeps_its_keys_when_saved() {
    let (_directory, store) = state_with_boards(&[LEGACY]);
    let file = store.board_file(LEGACY);
    let written = fs::read(&file).expect("readable");
    let original = parsed(&file);
    assert!(
        original.get("version").is_none(),
        "the fixture is unversioned"
    );

    let board = store.load(LEGACY).expect("reads");
    assert_eq!(
        fs::read(&file).expect("readable"),
        written,
        "reading writes nothing"
    );
    assert_eq!(board.seq(), 0);

    store.save(LEGACY, &board).expect("saves");

    let mut saved = parsed(&file);
    assert_eq!(saved["version"], BOARD_VERSION);
    assert_eq!(saved["seq"], 0);
    assert_eq!(saved["deliveries"], Value::Object(Map::new()));
    for (id, item) in saved["items"].as_object().expect("items") {
        assert!(item["seq"].is_i64(), "item {id} is numbered");
    }
    without_upgrade_additions(&mut saved, &original);
    assert_eq!(in_order(&saved), in_order(&original));
}

#[test]
fn every_event_the_python_server_logged_is_read_in_order() {
    let directory = tempfile::tempdir().expect("temporary directory");
    fs::copy(
        fixture("events.jsonl"),
        directory.path().join("events.jsonl"),
    )
    .expect("copy fixture");
    let written = fs::read_to_string(fixture("events.jsonl")).expect("readable");

    let events = EventLog::new(directory.path())
        .recorded_events()
        .expect("reads");

    // Python's `json.dumps` and the Rust rendering of an event give the same line.
    let lines: Vec<_> = written.lines().map(str::to_owned).collect();
    let rendered: Vec<_> = events.iter().map(to_compact_text).collect();
    assert_eq!(rendered, lines);
    assert!(lines.len() > 1, "the fixture holds several events");
}
