//! The answers about the usage of the subscriptions: off, and on with accounts in every standing.

use std::sync::Arc;

use board_server::UsageRunSettings;
use serde_json::{Value, json};

use super::{answered, check, until};
use crate::common::Harness;
use crate::usage::{Clock, Reader, SHORT, UserManager, until as waited};

const LATER: &str = "2030-01-01T04:05:00Z";

#[tokio::test]
async fn usage_off() {
    let sample = answered(&Harness::new().get("/api/usage").await);

    check("usage-off.ts", "UsageReply", &sample);
}

#[tokio::test]
async fn usage() {
    let manager = UserManager::new();
    manager.answers(&accounts(61.0));
    let clock = Clock::new();
    let reading_clock = clock.clone();
    let settings = UsageRunSettings {
        clock: Arc::new(move || reading_clock.time()),
        ..manager.settings()
    };
    let reader = Reader::start_with(manager.tool(), SHORT, settings);
    reader.until_label("north").await;
    manager.answers(&accounts(62.0));
    // Otherwise a run with the lower figure could still end at the later time and hide the rise.
    until(&reader.board, "/api/usage", |answer| {
        answer["accounts"][0]["fiveHour"]["percent"] == 62.0
    })
    .await;
    clock.move_to(LATER);
    let read_at = || reader.usage().last.map(|(_, taken_at)| taken_at);
    waited(|| read_at() == Some(clock.time()), "a later reading").await;

    let mut sample = answered(&reader.board.get("/api/usage").await);
    reader.stop().await;
    // The readings here follow one another far faster than a board is ever set to.
    sample["intervalMinutes"] = json!(5);
    sample["activeWithinMinutes"] = json!(20);

    check("usage.ts", "UsageReply", &sample);
}

/// What `cswap` says, with the five hours of the first account at `north_percent`.
fn accounts(north_percent: f64) -> Value {
    let window = |percent: f64, resets_at: &str| json!({"pct": percent, "resetsAt": resets_at});
    let healthy = |number: u64, alias: &str, five_hour: Value, seven_day: Value| {
        json!({
            "number": number,
            "alias": alias,
            "usageStatus": "ok",
            "usage": {"fiveHour": five_hour, "sevenDay": seven_day},
            "usageAgeSeconds": 40.0,
        })
    };
    let without_usage = |number: u64, alias: &str, status: &str| json!({"number": number, "alias": alias, "usageStatus": status});
    let later_today = "2030-01-01T06:19:00Z";
    let this_week = "2030-01-04T09:05:00Z";
    json!({
        "schemaVersion": 1,
        "accounts": [
            healthy(1, "north", window(north_percent, later_today), window(38.0, this_week)),
            healthy(2, "south", window(12.5, later_today), window(71.0, this_week)),
            {
                "number": 3,
                "alias": "harbour",
                "usageStatus": "unavailable",
                "lastGoodUsage": {"fiveHour": window(83.0, later_today)},
                "lastGoodAgeSeconds": 1560.0,
            },
            healthy(
                4,
                "pier-two",
                window(96.0, "2030-01-01T04:00:00Z"),
                window(27.0, this_week),
            ),
            without_usage(5, "lighthouse", "relogin_required"),
            without_usage(6, "breakwater", "api_key"),
            without_usage(7, "slipway", "no_credentials"),
            without_usage(8, "boathouse", "unavailable"),
            without_usage(9, "jetty", "unavailable"),
            without_usage(10, "quay", "unavailable"),
        ],
    })
}
