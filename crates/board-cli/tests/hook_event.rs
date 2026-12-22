//! The reduction of recorded hook inputs to session events.

#![allow(
    clippy::expect_used,
    reason = "a test fails with a message when its setup does"
)]

use std::fmt::Write;
use std::fs;
use std::path::Path;

use board_cli::hook_event::{self, HookReport};
use board_core::session_event::Line;
use jiff::Timestamp;
use serde_json::Value;

const SAMPLES: usize = 89;
const NAME: &str = "work";
/// Lines of a multi-line value longer than this are looked for on their own.
const TELLING_LINE_CHARS: usize = 12;

struct Sample {
    file: String,
    input: Value,
    report: HookReport,
}

fn samples() -> Vec<Sample> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hook_inputs");
    let mut paths: Vec<_> = fs::read_dir(directory)
        .expect("the samples")
        .map(|entry| entry.expect("a sample").path())
        .collect();
    paths.sort();
    assert_eq!(paths.len(), SAMPLES);
    paths
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).expect("a readable sample");
            let file = path
                .file_name()
                .expect("a file")
                .to_string_lossy()
                .into_owned();
            let report = hook_event::read(&bytes[..], NAME, Timestamp::UNIX_EPOCH, || None)
                .unwrap_or_else(|| panic!("{file} gives no report"));
            Sample {
                input: serde_json::from_slice(&bytes).expect("a JSON sample"),
                file,
                report,
            }
        })
        .collect()
}

#[test]
fn every_sample_is_reduced() {
    let mut table = String::new();
    for Sample {
        file,
        input,
        report,
    } in samples()
    {
        assert_eq!(Some(report.sid.as_str()), input["session_id"].as_str());
        assert_eq!(report.cwd.as_deref(), input["cwd"].as_str());
        let event = serde_json::to_string(&report.event).expect("serialises");
        writeln!(table, "{file}\n  {event}").expect("writes");
    }

    insta::assert_snapshot!(table);
}

#[test]
fn no_event_holds_private_text() {
    for Sample {
        file,
        input,
        report,
    } in samples()
    {
        let mut private = Vec::new();
        for pointer in [
            "/prompt",
            "/tool_input/command",
            "/tool_input/plan",
            "/tool_input/questions",
            "/tool_response",
            "/error",
            "/last_assistant_message",
            "/transcript_path",
            "/cwd",
        ] {
            if let Some(value) = input.pointer(pointer) {
                collect_strings(value, &mut private);
            }
        }

        let mut event = serde_json::to_value(&report.event).expect("serialises");
        let fields = event.as_object_mut().expect("an object");
        // The caller's own values, not the input's.
        fields.remove("name");
        fields.remove("at");
        // The only free text an event may carry: it has to be exactly the input's own.
        for (field, pointer) in [
            ("description", "/tool_input/description"),
            ("subject", "/task_subject"),
        ] {
            if let Some(sent) = fields.remove(field) {
                let own = input
                    .pointer(pointer)
                    .and_then(Value::as_str)
                    .and_then(Line::new);
                assert_eq!(sent.as_str(), own.as_ref().map(Line::as_str), "{file}");
            }
        }
        let mut sent = Vec::new();
        collect_strings(&event, &mut sent);

        for text in private {
            let lines = text
                .lines()
                .filter(|line| line.chars().count() > TELLING_LINE_CHARS);
            for part in std::iter::once(text).chain(lines) {
                assert!(
                    part.is_empty() || !sent.iter().any(|value| value.contains(part)),
                    "{file} sends private text: {part}"
                );
            }
        }
    }
}

fn collect_strings<'a>(value: &'a Value, strings: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => strings.push(text),
        Value::Array(values) => {
            for value in values {
                collect_strings(value, strings);
            }
        }
        Value::Object(fields) => {
            for value in fields.values() {
                collect_strings(value, strings);
            }
        }
        _ => {}
    }
}
