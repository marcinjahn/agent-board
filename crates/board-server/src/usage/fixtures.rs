//! Kept readings for the tests of what is answered from them.

use std::time::Duration;

use board_core::config::UsageSettings;
use jiff::Timestamp;
use serde_json::{Value, json};

use super::activity;
use super::collector::UsageSnapshot;
use super::reading::{self, Reading, ReadingFailure};
use super::run::RunFailure;

const INTERVAL: Duration = Duration::from_mins(5);
const TAKEN_AT: &str = "2030-01-01T04:00:00Z";

pub(super) fn on() -> UsageSettings {
    UsageSettings {
        enabled: true,
        refresh: INTERVAL,
        ..UsageSettings::defaults()
    }
}

fn taken_at() -> Timestamp {
    TAKEN_AT.parse().expect("a timestamp")
}

/// The time `seconds` after [`TAKEN_AT`].
pub(super) fn later(seconds: i64) -> Timestamp {
    Timestamp::from_second(taken_at().as_second() + seconds).expect("a timestamp")
}

fn reading_of(rows: &Value) -> Reading {
    let output = json!({"schemaVersion": 1, "accounts": rows});
    reading::read(output.to_string().as_bytes()).expect("a reading")
}

pub(super) fn kept(rows: &Value) -> UsageSnapshot {
    kept_after([(0, rows.clone())])
}

/// What is kept after readings of the given rows, each at its seconds from [`TAKEN_AT`].
pub(super) fn kept_after(readings: impl IntoIterator<Item = (i64, Value)>) -> UsageSnapshot {
    let mut snapshot = UsageSnapshot {
        started_at: Some(taken_at()),
        ..UsageSnapshot::default()
    };
    for (seconds, rows) in readings {
        let (reading, read_at) = (reading_of(&rows), later(seconds));
        snapshot
            .activities
            .update(&reading, read_at, activity::span(INTERVAL));
        snapshot.last = Some((reading, read_at));
    }
    snapshot
}

pub(super) fn failed(snapshot: UsageSnapshot) -> UsageSnapshot {
    UsageSnapshot {
        failure: Some(RunFailure::Reading(ReadingFailure::ToolError)),
        ..snapshot
    }
}

pub(super) fn healthy(number: u64) -> Value {
    json!({
        "number": number,
        "alias": "example-one",
        "usageStatus": "ok",
        "usage": {
            "fiveHour": {"pct": 11.0, "resetsAt": "2030-01-01T05:00:00Z"},
            "sevenDay": {"pct": 22.0, "resetsAt": "2030-01-07T05:00:00Z"},
        },
        "usageAgeSeconds": 1.0,
    })
}

/// A healthy row with another figure for the five hours, taken `age` seconds before the reading.
pub(super) fn used(number: u64, five_hour: f64, age: u32) -> Value {
    let mut row = healthy(number);
    row["usage"]["fiveHour"]["pct"] = json!(five_hour);
    row["usageAgeSeconds"] = json!(age);
    row
}
