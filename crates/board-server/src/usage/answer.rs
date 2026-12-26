//! What the board answers of the usage, from what it has kept. It starts no run.

use std::time::Duration;

use board_core::config::UsageSettings;
use jiff::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use super::collector::UsageSnapshot;
use super::reading::{Account, AccountStatus, Reading, Usage, Window};

/// A reading that nothing newer has replaced for this many intervals is stale.
const STALE_AFTER_INTERVALS: u32 = 3;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UsageAnswer {
    enabled: bool,
    #[serde(flatten)]
    state: State,
    interval_minutes: u64,
    #[serde(flatten)]
    reading: Option<ReadingAnswer>,
}

#[derive(Serialize)]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
enum State {
    NoReadingYet,
    NotAvailable(String),
    Stale(String),
    NoAccounts,
    Ok,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadingAnswer {
    read_seconds_ago: u64,
    accounts: Vec<AccountAnswer>,
    accounts_left_out: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountAnswer {
    label: String,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    age_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    five_hour: Option<WindowAnswer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seven_day: Option<WindowAnswer>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum WindowAnswer {
    /// The window has reset since the reading, so its figures say nothing of the current one.
    Ended { ended: bool },
    Current {
        #[serde(skip_serializing_if = "Option::is_none")]
        percent: Option<f64>,
        #[serde(rename = "resetsAt", skip_serializing_if = "Option::is_none")]
        resets_at: Option<String>,
    },
}

/// The answer to a request made `now`.
pub(crate) fn build(snapshot: &UsageSnapshot, settings: &UsageSettings, now: Timestamp) -> Value {
    if !settings.enabled {
        return json!({"enabled": false});
    }
    let last = snapshot
        .last
        .as_ref()
        .map(|(reading, taken_at)| (reading, elapsed(*taken_at, now)));
    let failure = snapshot.failure.map(|failure| failure.to_string());
    let state = match last {
        None => failure.map_or(State::NoReadingYet, State::NotAvailable),
        Some((_, age)) if age >= settings.refresh.saturating_mul(STALE_AFTER_INTERVALS) => {
            State::Stale(failure.unwrap_or_else(|| {
                let reason = if snapshot.run_under_way {
                    "run_under_way"
                } else {
                    "no_recent_run"
                };
                reason.to_owned()
            }))
        }
        Some((reading, _)) if reading.accounts.is_empty() => State::NoAccounts,
        Some(_) => State::Ok,
    };
    let answer = UsageAnswer {
        enabled: true,
        state,
        interval_minutes: settings.refresh.as_secs() / 60,
        reading: last.map(|(reading, age)| reading_answer(reading, age, now)),
    };
    json!(answer)
}

/// The time from `then` to `now`; none if the clock was set back in between.
fn elapsed(then: Timestamp, now: Timestamp) -> Duration {
    Duration::try_from(now.duration_since(then)).unwrap_or_default()
}

fn reading_answer(reading: &Reading, age: Duration, now: Timestamp) -> ReadingAnswer {
    ReadingAnswer {
        read_seconds_ago: age.as_secs(),
        accounts: reading
            .accounts
            .iter()
            .map(|account| account_answer(account, age, now))
            .collect(),
        accounts_left_out: reading.left_out,
    }
}

fn account_answer(account: &Account, since_reading: Duration, now: Timestamp) -> AccountAnswer {
    let (status, reason, usage) = match &account.status {
        AccountStatus::Ok(usage) => ("ok", None, Some(usage)),
        AccountStatus::Stale(usage) => ("stale", None, Some(usage)),
        AccountStatus::Error => ("error", None, None),
        AccountStatus::SignInNeeded => ("sign_in_needed", Some("sign in again in cswap"), None),
        AccountStatus::NoCredentials => ("no_credentials", Some("no credentials in cswap"), None),
        AccountStatus::ApiKey => (
            "api_key",
            Some("an API key has no subscription limits"),
            None,
        ),
        AccountStatus::Unknown => ("unknown", None, None),
    };
    let window = |of: fn(&Usage) -> Option<&Window>| {
        usage.and_then(of).map(|window| window_answer(window, now))
    };
    AccountAnswer {
        label: account.label.to_string(),
        status,
        reason,
        age_seconds: usage
            .and_then(|usage| usage.age)
            .map(|age| age.saturating_add(since_reading).as_secs()),
        five_hour: window(|usage| usage.five_hour.as_ref()),
        seven_day: window(|usage| usage.seven_day.as_ref()),
    }
}

fn window_answer(window: &Window, now: Timestamp) -> WindowAnswer {
    if window.resets_at.is_some_and(|resets_at| resets_at <= now) {
        return WindowAnswer::Ended { ended: true };
    }
    WindowAnswer::Current {
        percent: window.percent,
        resets_at: window.resets_at.map(|resets_at| resets_at.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::reading::{self, ReadingFailure};
    use super::super::run::RunFailure;
    use super::*;

    const INTERVAL: Duration = Duration::from_mins(5);
    const TAKEN_AT: &str = "2030-01-01T04:00:00Z";

    fn on() -> UsageSettings {
        UsageSettings {
            enabled: true,
            refresh: INTERVAL,
            ..UsageSettings::defaults()
        }
    }

    fn taken_at() -> Timestamp {
        TAKEN_AT.parse().expect("a timestamp")
    }

    fn later(seconds: i64) -> Timestamp {
        Timestamp::from_second(taken_at().as_second() + seconds).expect("a timestamp")
    }

    fn reading_of(rows: &Value) -> Reading {
        let output = json!({"schemaVersion": 1, "accounts": rows});
        reading::read(output.to_string().as_bytes()).expect("a reading")
    }

    fn kept(rows: &Value) -> UsageSnapshot {
        UsageSnapshot {
            started_at: Some(taken_at()),
            last: Some((reading_of(rows), taken_at())),
            failure: None,
            run_under_way: false,
        }
    }

    fn failed(snapshot: UsageSnapshot) -> UsageSnapshot {
        UsageSnapshot {
            failure: Some(RunFailure::Reading(ReadingFailure::ToolError)),
            ..snapshot
        }
    }

    fn awaiting_a_run(snapshot: UsageSnapshot) -> UsageSnapshot {
        UsageSnapshot {
            run_under_way: true,
            ..snapshot
        }
    }

    fn healthy(number: u64) -> Value {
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

    fn answer_at(snapshot: &UsageSnapshot, seconds: i64) -> Value {
        build(snapshot, &on(), later(seconds))
    }

    #[test]
    fn off_is_all_that_is_said_while_the_usage_is_off() {
        let off = UsageSettings::defaults();

        let answer = build(&kept(&json!([healthy(1)])), &off, later(1));

        assert_eq!(answer, json!({"enabled": false}));
    }

    #[test]
    fn a_reading_is_answered_with_its_age_and_accounts() {
        let rows = json!([healthy(1), {"number": 2, "usageStatus": "relogin_required"}]);

        let answer = answer_at(&kept(&rows), 42);

        assert_eq!(
            answer,
            json!({
                "enabled": true,
                "state": "ok",
                "intervalMinutes": 5,
                "readSecondsAgo": 42,
                "accounts": [
                    {
                        "label": "example-one",
                        "status": "ok",
                        "ageSeconds": 43,
                        "fiveHour": {"percent": 11.0, "resetsAt": "2030-01-01T05:00:00Z"},
                        "sevenDay": {"percent": 22.0, "resetsAt": "2030-01-07T05:00:00Z"},
                    },
                    {
                        "label": "Account 2",
                        "status": "sign_in_needed",
                        "reason": "sign in again in cswap",
                    },
                ],
                "accountsLeftOut": 0,
            })
        );
    }

    #[test]
    fn without_a_reading_the_state_says_whether_a_run_failed() {
        let waiting = UsageSnapshot::default();
        assert_eq!(
            answer_at(&waiting, 3600),
            json!({"enabled": true, "state": "no_reading_yet", "intervalMinutes": 5})
        );

        assert_eq!(
            answer_at(&failed(waiting), 0),
            json!({
                "enabled": true,
                "state": "not_available",
                "reason": "tool_error",
                "intervalMinutes": 5,
            })
        );
    }

    #[test]
    fn a_reading_with_nothing_newer_for_three_intervals_is_stale() {
        let current = kept(&json!([healthy(1)]));

        for (snapshot, reason) in [
            (current.clone(), "no_recent_run"),
            (awaiting_a_run(current.clone()), "run_under_way"),
            (failed(current.clone()), "tool_error"),
            (awaiting_a_run(failed(current)), "tool_error"),
        ] {
            let before = answer_at(&snapshot, 899);
            assert_eq!(before["state"], "ok", "{reason}");
            assert_eq!(before.get("reason"), None, "{reason}");

            let after = answer_at(&snapshot, 900);
            assert_eq!(after["state"], "stale", "{reason}");
            assert_eq!(after["reason"], reason);
            assert_eq!(after["intervalMinutes"], 5);
            assert_eq!(after["readSecondsAgo"], 900);
            assert_eq!(after["accounts"][0]["fiveHour"]["percent"], 11.0);
            assert_eq!(after["accountsLeftOut"], 0);
        }
    }

    #[test]
    fn a_current_reading_without_accounts_says_so() {
        let answer = answer_at(&kept(&json!([])), 0);

        assert_eq!(answer["state"], "no_accounts");
        assert_eq!(answer["accounts"], json!([]));
        assert_eq!(answer["readSecondsAgo"], 0);
    }

    #[test]
    fn each_status_has_its_word_and_the_state_does_not_follow_from_it() {
        let old = json!({"fiveHour": {"pct": 77.25, "resetsAt": "2030-01-01T05:00:00Z"}});
        let row = |number: u64, status: &str| {
            json!({
                "number": number,
                "usageStatus": status,
                "lastGoodUsage": old,
                "lastGoodAgeSeconds": 7.0,
            })
        };
        let rows = json!([
            row(1, "unavailable"),
            {"number": 2, "usageStatus": "unavailable"},
            row(3, "relogin_required"),
            row(4, "no_credentials"),
            row(5, "api_key"),
            row(6, "something_new"),
        ]);

        let answer = answer_at(&kept(&rows), 3);

        assert_eq!(answer["state"], "ok");
        assert_eq!(
            answer["accounts"],
            json!([
                {
                    "label": "Account 1",
                    "status": "stale",
                    "ageSeconds": 10,
                    "fiveHour": {"percent": 77.25, "resetsAt": "2030-01-01T05:00:00Z"},
                },
                {"label": "Account 2", "status": "error"},
                {
                    "label": "Account 3",
                    "status": "sign_in_needed",
                    "reason": "sign in again in cswap",
                },
                {
                    "label": "Account 4",
                    "status": "no_credentials",
                    "reason": "no credentials in cswap",
                },
                {
                    "label": "Account 5",
                    "status": "api_key",
                    "reason": "an API key has no subscription limits",
                },
                {"label": "Account 6", "status": "unknown"},
            ])
        );
    }

    #[test]
    fn ages_grow_with_the_clock_and_are_never_negative() {
        let snapshot = kept(&json!([healthy(1)]));

        for (seconds, read, age) in [(0, 0, 1), (100, 100, 101), (-3600, 0, 1)] {
            let answer = answer_at(&snapshot, seconds);
            assert_eq!(answer["readSecondsAgo"], read, "{seconds}");
            assert_eq!(answer["accounts"][0]["ageSeconds"], age, "{seconds}");
        }
    }

    #[test]
    fn a_window_that_has_reset_has_no_figures() {
        let snapshot = kept(&json!([healthy(1)]));
        let until_reset = 3600;

        let before = answer_at(&snapshot, until_reset - 1);
        let after = answer_at(&snapshot, until_reset);

        assert_eq!(before["accounts"][0]["fiveHour"]["percent"], 11.0);
        assert_eq!(after["accounts"][0]["fiveHour"], json!({"ended": true}));
        assert_eq!(after["accounts"][0]["sevenDay"]["percent"], 22.0);
    }

    #[test]
    fn a_percentage_over_100_is_kept_and_a_missing_one_is_left_out() {
        let rows = json!([{
            "number": 1,
            "usageStatus": "ok",
            "usage": {
                "fiveHour": {"pct": 130.5, "resetsAt": null},
                "sevenDay": {"pct": null, "resetsAt": "2030-01-07T05:00:00Z"},
            },
        }]);

        let answer = answer_at(&kept(&rows), 0);

        assert_eq!(
            answer["accounts"][0],
            json!({
                "label": "Account 1",
                "status": "ok",
                "fiveHour": {"percent": 130.5},
                "sevenDay": {"resetsAt": "2030-01-07T05:00:00Z"},
            })
        );
    }

    #[test]
    fn accounts_beyond_those_kept_are_counted() {
        let rows: Vec<_> = (1..=12).map(healthy).collect();

        let answer = answer_at(&kept(&json!(rows)), 0);

        assert_eq!(answer["accounts"].as_array().map(Vec::len), Some(8));
        assert_eq!(answer["accountsLeftOut"], 4);
    }
}
