//! The words of a session tag, by their case file, which the page is held to as well.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;

use board_core::board::Fields;
use board_core::session_tag::SessionTag;
use serde_json::{Value, json};

#[test]
fn the_words_of_a_session_tag_are_those_of_the_case_file() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/tests/fixtures/session-tags.json");
    let text = fs::read_to_string(file).expect("readable");
    let file: Value = serde_json::from_str(&text).expect("JSON");
    let session = |tag: &Value| Fields::from_iter([("tag".to_owned(), tag.clone())]);

    let words = SessionTag::ALL.map(SessionTag::word);
    assert_eq!(file["words"], json!(words));
    for tag in SessionTag::ALL {
        assert_eq!(SessionTag::of(&session(&json!(tag.word()))), Some(tag));
    }

    let none = file["none"].as_array().expect("values");
    assert_ne!(none, &Vec::<Value>::new());
    for value in none {
        assert_eq!(SessionTag::of(&session(value)), None, "{value}");
    }
    assert_eq!(SessionTag::of(&Fields::new()), None);
}
