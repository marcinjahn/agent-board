//! The rule of a paused and a silenced session, by its case file: the table this rule is held to,
//! and the page's rule is to be held to the same one.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::Path;

use board_core::paused_and_silenced::PausedAndSilenced;
use serde_json::{Value, json};

#[test]
fn a_session_of_the_boards_answer_is_listed_and_counted_as_every_case_says() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/tests/fixtures/paused-and-silenced.json");
    let text = fs::read_to_string(file).expect("readable");
    let file: Value = serde_json::from_str(&text).expect("JSON");
    let cases = file["cases"].as_array().expect("cases");
    assert_ne!(cases, &Vec::<Value>::new());

    for case in cases {
        let rule = PausedAndSilenced::of(case["session"].as_object().expect("a session"));
        let ordinary = &case["ordinary"];
        let told = json!({
            "group": rule.group(ordinary["group"].as_str().expect("a group")),
            "words": rule.words(),
            "count": rule.count(ordinary["count"].as_u64().expect("a count")),
            "inTotal": rule.is_in_total(),
            "noticeDue": rule.is_notice_due(),
            "backgroundRunning": rule.background_running(),
        });
        assert_eq!(told, case["expected"], "{}", case["name"]);
    }
}
