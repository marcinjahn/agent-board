//! What the board answers of the usage, from what it has kept. It starts no run.

use board_core::config::UsageSettings;
use jiff::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use super::activity::{Activity, has_ended};
use super::collector::UsageSnapshot;
use super::elapsed;
use super::facts::{Facts, State, reason_of, usage_of};
use super::reading::{Account, AccountStatus, Usage, Window};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UsageAnswer {
    enabled: bool,
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    interval_minutes: u64,
    active_within_minutes: u64,
    warn_at_percent: u8,
    #[serde(flatten)]
    reading: Option<ReadingAnswer>,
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
    #[serde(flatten)]
    activity: ActivityAnswer,
    #[serde(skip_serializing_if = "Option::is_none")]
    five_hour: Option<WindowAnswer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seven_day: Option<WindowAnswer>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActivityAnswer {
    #[serde(skip_serializing_if = "Option::is_none")]
    active: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rose_seconds_ago: Option<u64>,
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
    let Some(facts) = Facts::of(snapshot, settings, now) else {
        return json!({"enabled": false});
    };
    let reading = facts.last.map(|(reading, age)| ReadingAnswer {
        read_seconds_ago: age.as_secs(),
        accounts: reading
            .accounts
            .iter()
            .map(|account| account_answer(&facts, account))
            .collect(),
        accounts_left_out: reading.left_out,
    });
    let answer = UsageAnswer {
        enabled: true,
        state: facts.state,
        reason: facts.reason,
        interval_minutes: settings.refresh.as_secs() / 60,
        active_within_minutes: facts.active_within.as_secs() / 60,
        warn_at_percent: settings.warn_at_percent,
        reading,
    };
    json!(answer)
}

fn account_answer(facts: &Facts<'_>, account: &Account) -> AccountAnswer {
    let status = match &account.status {
        AccountStatus::Ok(_) => "ok",
        AccountStatus::Stale(_) => "stale",
        AccountStatus::Error => "error",
        AccountStatus::SignInNeeded => "sign_in_needed",
        AccountStatus::NoCredentials => "no_credentials",
        AccountStatus::ApiKey => "api_key",
        AccountStatus::Unknown => "unknown",
    };
    let usage = usage_of(&account.status);
    let window = |of: fn(&Usage) -> Option<&Window>| {
        usage
            .and_then(of)
            .map(|window| window_answer(window, facts.now))
    };
    AccountAnswer {
        label: account.label.to_string(),
        status,
        reason: reason_of(&account.status),
        age_seconds: usage
            .and_then(|usage| facts.age_of(usage))
            .map(|age| age.as_secs()),
        activity: ActivityAnswer {
            active: facts.is_active(account),
            rose_seconds_ago: facts
                .current_activity(account)
                .and_then(Activity::rose_at)
                .map(|rose_at| elapsed(rose_at, facts.now).as_secs()),
        },
        five_hour: window(|usage| usage.five_hour.as_ref()),
        seven_day: window(|usage| usage.seven_day.as_ref()),
    }
}

fn window_answer(window: &Window, now: Timestamp) -> WindowAnswer {
    if has_ended(window, now) {
        return WindowAnswer::Ended { ended: true };
    }
    WindowAnswer::Current {
        percent: window.percent,
        resets_at: window.resets_at.map(|resets_at| resets_at.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::fixtures::{failed, healthy, kept, kept_after, later, on, used};
    use super::*;

    fn awaiting_a_run(snapshot: UsageSnapshot) -> UsageSnapshot {
        UsageSnapshot {
            run_under_way: true,
            ..snapshot
        }
    }

    fn answer_at(snapshot: &UsageSnapshot, seconds: i64) -> Value {
        build(snapshot, &on(), later(seconds))
    }

    /// `active` and `roseSecondsAgo` of the account at `index`.
    fn activity_at(
        snapshot: &UsageSnapshot,
        seconds: i64,
        index: usize,
    ) -> (Option<Value>, Option<Value>) {
        let answer = answer_at(snapshot, seconds);
        let account = &answer["accounts"][index];
        assert!(account.is_object(), "no account {index} in {answer}");
        (
            account.get("active").cloned(),
            account.get("roseSecondsAgo").cloned(),
        )
    }

    #[test]
    fn off_is_all_that_is_said_while_the_usage_is_off() {
        let off = UsageSettings::defaults();

        let answer = build(&kept(&json!([healthy(1)])), &off, later(1));

        assert_eq!(answer, json!({"enabled": false}));
    }

    #[test]
    fn the_share_to_warn_from_is_the_one_that_was_set() {
        let settings = UsageSettings {
            warn_at_percent: 65,
            ..on()
        };

        let answer = build(&UsageSnapshot::default(), &settings, later(0));

        assert_eq!(answer["warnAtPercent"], 65);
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
                "activeWithinMinutes": 20,
                "warnAtPercent": 80,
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
            json!({
                "enabled": true,
                "state": "no_reading_yet",
                "intervalMinutes": 5,
                "activeWithinMinutes": 20,
                "warnAtPercent": 80,
            })
        );

        assert_eq!(
            answer_at(&failed(waiting), 0),
            json!({
                "enabled": true,
                "state": "not_available",
                "reason": "tool_error",
                "intervalMinutes": 5,
                "activeWithinMinutes": 20,
                "warnAtPercent": 80,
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

    #[test]
    fn an_account_whose_use_rose_is_active_and_one_whose_use_did_not_is_not() {
        let first = json!([used(1, 11.0, 1), used(2, 3.0, 200)]);
        let second = json!([used(1, 12.0, 1), used(2, 3.0, 200)]);

        let once = kept_after([(-300, first.clone())]);
        for index in [0, 1] {
            assert_eq!(activity_at(&once, -258, index), (None, None), "{index}");
        }

        let twice = kept_after([(-300, first), (0, second)]);
        assert_eq!(
            activity_at(&twice, 42, 0),
            (Some(json!(true)), Some(json!(43)))
        );
        assert_eq!(activity_at(&twice, 42, 1), (Some(json!(false)), None));
    }

    #[test]
    fn active_lapses_by_the_age_of_the_figures_and_the_last_rise_stays() {
        let rise = [
            (-300, json!([used(1, 11.0, 1)])),
            (0, json!([used(1, 12.0, 1)])),
        ];
        let same_figures_again = (900, json!([used(1, 12.0, 901)]));
        let new_figures = (900, json!([used(1, 12.0, 1)]));

        for (last, lapsed) in [
            (same_figures_again, None),
            (new_figures, Some(json!(false))),
        ] {
            let snapshot = kept_after(rise.iter().cloned().chain([last]));
            assert_eq!(
                activity_at(&snapshot, 1199, 0),
                (Some(json!(true)), Some(json!(1200)))
            );
            assert_eq!(activity_at(&snapshot, 1200, 0), (lapsed, Some(json!(1201))));
        }
    }

    #[test]
    fn only_a_healthy_account_of_a_current_reading_has_an_activity() {
        let rise = [
            (-300, json!([used(1, 11.0, 1)])),
            (0, json!([used(1, 12.0, 1)])),
        ];
        let known = (Some(json!(true)), Some(json!(900)));
        let risen = kept_after(rise.clone());
        assert_eq!(activity_at(&risen, 899, 0), known);
        assert_eq!(answer_at(&risen, 900)["state"], "stale");
        assert_eq!(activity_at(&risen, 900, 0), (None, None));

        let last_good = json!({
            "number": 1,
            "usageStatus": "unavailable",
            "lastGoodUsage": {"fiveHour": {"pct": 12.0}},
            "lastGoodAgeSeconds": 301.0,
        });
        for (row, status) in [
            (last_good, "stale"),
            (json!({"number": 1, "usageStatus": "unavailable"}), "error"),
            (json!({"number": 1}), "unknown"),
        ] {
            let snapshot = kept_after(rise.iter().cloned().chain([(300, json!([row]))]));
            let answer = answer_at(&snapshot, 300);
            assert_eq!(answer["state"], "ok");
            assert_eq!(answer["accounts"][0]["status"], status);
            assert_eq!(activity_at(&snapshot, 300, 0), (None, None), "{status}");
        }
    }

    #[test]
    fn every_state_tells_for_how_long_an_account_counts_as_active() {
        let reading = kept(&json!([healthy(1)]));
        let longer_interval = UsageSettings {
            refresh: Duration::from_mins(10),
            ..on()
        };
        for (snapshot, seconds, state) in [
            (UsageSnapshot::default(), 0, "no_reading_yet"),
            (failed(UsageSnapshot::default()), 0, "not_available"),
            (kept(&json!([])), 0, "no_accounts"),
            (reading.clone(), 0, "ok"),
            (reading, 1800, "stale"),
        ] {
            for (settings, minutes) in [(&on(), 20), (&longer_interval, 30)] {
                let answer = build(&snapshot, settings, later(seconds));
                assert_eq!(answer["state"], state, "{minutes}");
                assert_eq!(answer["activeWithinMinutes"], minutes, "{state}");
            }
        }
    }

    #[test]
    fn an_answer_holds_no_slot_and_no_earlier_figure() {
        let snapshot = kept_after([
            (-300, json!([used(4711, 11.0625, 1)])),
            (0, json!([used(4711, 12.0, 1)])),
        ]);

        let answer = answer_at(&snapshot, 0);

        assert_eq!(answer["accounts"][0]["active"], true);
        let body = answer.to_string();
        for hidden in ["4711", "11.0625"] {
            assert!(!body.contains(hidden), "{hidden} in {body}");
        }
    }
}
