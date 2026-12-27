//! The notices of the sessions of a board's payload, by the cases the page's tests read too.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::{Path, PathBuf};

use board_core::notices::{Notice, notices};
use serde_json::{Value, json};

/// A notice with what its notification shows, as a case writes it.
fn told(notice: &Notice) -> Value {
    let shown = notice.shown();
    assert_eq!((&shown.sid, &shown.title), (&notice.sid, &notice.title));
    let mut told = serde_json::to_value(notice).expect("serializes");
    told["body"] = json!(shown.body);
    told["tag"] = json!(shown.tag);
    told["view"] = json!(shown.view);
    told["item"] = json!(shown.item);
    told
}

#[test]
fn the_sessions_of_a_boards_payload_give_the_notices_of_every_case() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/tests/fixtures/notices");
    let files: Vec<_> = fs::read_dir(cases)
        .expect("the directory of the cases")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    assert_ne!(files, Vec::<PathBuf>::new());

    for file in files {
        let case: Value =
            serde_json::from_str(&fs::read_to_string(&file).expect("readable")).expect("JSON");
        let made: Vec<Value> = case["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .flat_map(notices)
            .map(|notice| told(&notice))
            .collect();
        assert_eq!(
            Value::Array(made),
            case["notices"],
            "{}: {}",
            file.display(),
            case["name"]
        );
    }
}
