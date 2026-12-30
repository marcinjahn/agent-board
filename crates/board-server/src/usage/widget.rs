//! The usage in the words and figures a bar widget draws as they are, from what the board has kept.
//! It starts no run.

use std::cmp::Reverse;
use std::time::Duration;

use board_core::config::UsageSettings;
use jiff::Timestamp;
use serde::Serialize;

use super::activity::has_ended;
use super::collector::UsageSnapshot;
use super::elapsed;
use super::facts::{Facts, State, reason_of, usage_of};
use super::reading::{Account, AccountStatus, Reading, Usage, Window};

const NO_FIGURE: &str = "–";

#[derive(Serialize)]
pub(crate) struct WidgetUsage {
    state: State,
    words: String,
    #[serde(flatten)]
    reading: Option<ListedReading>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListedReading {
    accounts: Vec<ListedAccount>,
    accounts_left_out: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    bar: Option<Bar>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListedAccount {
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    active: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    on_bar: bool,
    #[serde(flatten)]
    windows: Option<ListedWindows>,
    /// Only where there are no current figures.
    #[serde(skip_serializing_if = "Option::is_none")]
    words: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListedWindows {
    five_hour: ListedWindow,
    seven_day: ListedWindow,
}

#[derive(Serialize)]
struct ListedWindow {
    figure: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    resets: Option<String>,
}

/// What stands on the bar itself.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bar {
    label: String,
    five_hour: String,
    seven_day: String,
    dimmed: bool,
    words: String,
}

/// The account that stands on the bar, by its place in the list.
struct Chosen {
    index: usize,
    /// It is not known to be in use now.
    dimmed: bool,
}

/// What a widget that asks `now` shows; `None` while the usage is off.
pub(crate) fn build(
    snapshot: &UsageSnapshot,
    settings: &UsageSettings,
    now: Timestamp,
) -> Option<WidgetUsage> {
    let facts = Facts::of(snapshot, settings, now)?;
    Some(WidgetUsage {
        state: facts.state,
        words: state_words(&facts),
        reading: facts.last.map(|(reading, _)| listed(&facts, reading)),
    })
}

fn state_words(facts: &Facts<'_>) -> String {
    let read = facts
        .last
        .map_or_default(|(_, age)| format!("Read {} ago", length(age)));
    match facts.state {
        State::Ok => read,
        State::Stale => format!("{read}, not current"),
        State::NoReadingYet => "The usage has not been read yet".to_owned(),
        State::NotAvailable => "The usage cannot be read".to_owned(),
        State::NoAccounts => "No subscription to show".to_owned(),
    }
}

fn listed(facts: &Facts<'_>, reading: &Reading) -> ListedReading {
    let mut accounts: Vec<ListedAccount> = reading
        .accounts
        .iter()
        .map(|account| listed_account(facts, account))
        .collect();
    let bar = chosen(facts, reading).and_then(|Chosen { index, dimmed }| {
        let account = accounts.get_mut(index)?;
        let bar = bar(facts, reading.accounts.get(index)?, account, dimmed)?;
        account.on_bar = true;
        Some(bar)
    });
    ListedReading {
        accounts,
        accounts_left_out: reading.left_out,
        bar,
    }
}

fn listed_account(facts: &Facts<'_>, account: &Account) -> ListedAccount {
    ListedAccount {
        label: account.label.to_string(),
        active: facts.is_active(account),
        on_bar: false,
        windows: usage_of(&account.status).map(|usage| ListedWindows {
            five_hour: listed_window(usage.five_hour.as_ref(), facts.now),
            seven_day: listed_window(usage.seven_day.as_ref(), facts.now),
        }),
        words: account_words(facts, account),
    }
}

/// Why `account` has no figures or that they are not current; `None` where they are current.
fn account_words(facts: &Facts<'_>, account: &Account) -> Option<String> {
    let Some(usage) = usage_of(&account.status) else {
        let reason = reason_of(&account.status).unwrap_or(match account.status {
            AccountStatus::Error => "no usage given",
            _ => "status not known",
        });
        return Some(reason.to_owned());
    };
    (!facts.is_current(account)).then(|| {
        facts.age_of(usage).map_or_else(
            || "not current".to_owned(),
            |age| format!("not current, {} old", length(age)),
        )
    })
}

/// What is known of the use of an account whose figures are current.
fn use_words(facts: &Facts<'_>, account: &Account) -> String {
    match (facts.is_active(account), facts.last_rise(account)) {
        (Some(true), Some(rose_at)) => {
            format!("use last rose {} ago", length(elapsed(rose_at, facts.now)))
        }
        (Some(false), _) => format!("no rise in the last {}", length(facts.active_within)),
        _ => "whether it is in use is not known".to_owned(),
    }
}

fn listed_window(window: Option<&Window>, now: Timestamp) -> ListedWindow {
    let resets = window.and_then(|window| {
        let resets_at = window.resets_at?;
        Some(if has_ended(window, now) {
            "reset, nothing newer known".to_owned()
        } else {
            format!("resets in {}", length(elapsed(now, resets_at)))
        })
    });
    ListedWindow {
        figure: current_percent(window, now).map_or_else(|| NO_FIGURE.to_owned(), figure),
        resets,
    }
}

/// The share of `window` that is used, if it is known and still says something of the window.
fn current_percent(window: Option<&Window>, now: Timestamp) -> Option<f64> {
    window.filter(|window| !has_ended(window, now))?.percent
}

/// A share as a whole number, in which 100 always means that the limit is reached.
fn figure(percent: f64) -> String {
    let rounded = percent.round();
    let shown = if percent < 100.0 {
        rounded.min(99.0)
    } else {
        rounded
    };
    format!("{shown:.0}%")
}

/// The account whose use rose last, an active one before any other. Without any rise it is told
/// only where there is nothing to choose from.
fn chosen(facts: &Facts<'_>, reading: &Reading) -> Option<Chosen> {
    let has_figure = |usage: &Usage| {
        [&usage.five_hour, &usage.seven_day]
            .into_iter()
            .any(|window| current_percent(window.as_ref(), facts.now).is_some())
    };
    let with_figure: Vec<(usize, &Account)> = reading
        .accounts
        .iter()
        .enumerate()
        .filter(|(_, account)| usage_of(&account.status).is_some_and(has_figure))
        .collect();
    let risen_last = |counts: &dyn Fn(&Account) -> bool| {
        with_figure
            .iter()
            .filter(|(_, account)| counts(account))
            .filter_map(|(index, account)| Some((*index, facts.last_rise(account)?)))
            // Of equal keys this takes the first, which `max_by_key` would not.
            .min_by_key(|(_, rose_at)| Reverse(*rose_at))
            .map(|(index, _)| index)
    };
    if let Some(index) = risen_last(&|account| facts.is_active(account) == Some(true)) {
        return Some(Chosen {
            index,
            dimmed: false,
        });
    }
    let only_one = match with_figure.as_slice() {
        [(index, _)] => Some(*index),
        _ => None,
    };
    let index = risen_last(&|_| true).or(only_one)?;
    Some(Chosen {
        index,
        dimmed: true,
    })
}

fn bar(facts: &Facts<'_>, account: &Account, listed: &ListedAccount, dimmed: bool) -> Option<Bar> {
    let ListedWindows {
        five_hour,
        seven_day,
    } = listed.windows.as_ref()?;
    let last_part = listed
        .words
        .clone()
        .unwrap_or_else(|| use_words(facts, account));
    Some(Bar {
        label: listed.label.clone(),
        five_hour: five_hour.figure.clone(),
        seven_day: seven_day.figure.clone(),
        dimmed,
        words: format!(
            "{}: 5 hours {}; week {}; {last_part}",
            listed.label,
            window_words(five_hour),
            window_words(seven_day),
        ),
    })
}

fn window_words(window: &ListedWindow) -> String {
    match &window.resets {
        Some(resets) => format!("{}, {resets}", window.figure),
        None => window.figure.clone(),
    }
}

/// A length of time in at most two units, each cut down to a whole number.
fn length(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    let (first, rest, unit) = if days > 0 {
        (format!("{days} d"), hours % 24, "h")
    } else if hours > 0 {
        (format!("{hours} h"), minutes % 60, "min")
    } else if minutes > 0 {
        return format!("{minutes} min");
    } else {
        return "under a minute".to_owned();
    };
    if rest == 0 {
        first
    } else {
        format!("{first} {rest} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::fixtures::{failed, healthy, kept, kept_after, later, on, used};
    use super::*;

    fn member_at(snapshot: &UsageSnapshot, seconds: i64) -> Value {
        let usage = build(snapshot, &on(), later(seconds)).expect("the usage is on");
        serde_json::to_value(usage).expect("a JSON value")
    }

    fn named(mut row: Value, alias: &str) -> Value {
        row["alias"] = json!(alias);
        row
    }

    fn one(five_hour: f64, age: u32) -> Value {
        named(used(1, five_hour, age), "example-one")
    }

    fn two(five_hour: f64, age: u32) -> Value {
        named(used(2, five_hour, age), "example-two")
    }

    /// A row without current usage, which has `usage` as its last good one.
    fn not_current(usage: &Value, age: &Value) -> Value {
        json!({
            "number": 1,
            "alias": "example-one",
            "usageStatus": "unavailable",
            "lastGoodUsage": usage,
            "lastGoodAgeSeconds": age,
        })
    }

    /// The label on the bar and whether it is dimmed, after checking that the accounts name the
    /// same one.
    fn on_bar(member: &Value) -> Option<(&str, bool)> {
        let marked: Vec<&Value> = member["accounts"]
            .as_array()
            .expect("accounts")
            .iter()
            .filter(|account| account.get("onBar").is_some())
            .collect();
        let Some(bar) = member.get("bar") else {
            assert!(marked.is_empty(), "{member}");
            return None;
        };
        assert_eq!(marked.len(), 1, "{member}");
        assert_eq!(marked[0]["onBar"], true);
        assert_eq!(marked[0]["label"], bar["label"]);
        Some((
            bar["label"].as_str().expect("a label"),
            bar["dimmed"].as_bool().expect("dimmed or not"),
        ))
    }

    #[test]
    fn nothing_is_told_while_the_usage_is_off() {
        let off = UsageSettings::defaults();

        assert!(build(&kept(&json!([healthy(1)])), &off, later(0)).is_none());
    }

    #[test]
    fn the_whole_member_of_a_reading() {
        let signed_out = json!({"number": 3, "usageStatus": "relogin_required"});
        let snapshot = kept_after([
            (-300, json!([one(34.0, 1), two(11.0, 1), signed_out])),
            (0, json!([one(35.0, 1), two(11.0, 1), signed_out])),
        ]);

        assert_eq!(
            member_at(&snapshot, 120),
            json!({
                "state": "ok",
                "words": "Read 2 min ago",
                "accounts": [
                    {
                        "label": "example-one",
                        "active": true,
                        "onBar": true,
                        "fiveHour": {"figure": "35%", "resets": "resets in 58 min"},
                        "sevenDay": {"figure": "22%", "resets": "resets in 6 d"},
                    },
                    {
                        "label": "example-two",
                        "active": false,
                        "fiveHour": {"figure": "11%", "resets": "resets in 58 min"},
                        "sevenDay": {"figure": "22%", "resets": "resets in 6 d"},
                    },
                    {"label": "Account 3", "words": "sign in again in cswap"},
                ],
                "accountsLeftOut": 0,
                "bar": {
                    "label": "example-one",
                    "fiveHour": "35%",
                    "sevenDay": "22%",
                    "dimmed": false,
                    "words": "example-one: 5 hours 35%, resets in 58 min; week 22%, resets in \
                              6 d; use last rose 2 min ago",
                },
            })
        );
    }

    #[test]
    fn the_one_active_account_is_on_the_bar() {
        let snapshot = kept_after([
            (-300, json!([one(11.0, 1), two(3.0, 1)])),
            (0, json!([one(11.0, 1), two(4.0, 1)])),
        ]);

        let member = member_at(&snapshot, 0);

        assert_eq!(on_bar(&member), Some(("example-two", false)));
        assert_eq!(member["accounts"][0]["active"], false);
        assert_eq!(member["accounts"][1]["active"], true);
    }

    #[test]
    fn of_two_active_accounts_the_one_that_rose_last_is_on_the_bar() {
        for (age_of_one, age_of_two, expected) in [
            (60, 1, "example-two"),
            (1, 60, "example-one"),
            (1, 1, "example-one"),
        ] {
            let snapshot = kept_after([
                (-300, json!([one(11.0, age_of_one), two(3.0, age_of_two)])),
                (0, json!([one(12.0, age_of_one), two(4.0, age_of_two)])),
            ]);

            let member = member_at(&snapshot, 0);

            assert_eq!(on_bar(&member), Some((expected, false)), "{age_of_one}");
            for index in [0, 1] {
                assert_eq!(member["accounts"][index]["active"], true, "{index}");
            }
        }
    }

    #[test]
    fn with_none_active_the_one_that_rose_last_is_on_the_bar_dimmed() {
        let snapshot = kept_after([
            (-300, json!([one(11.0, 1), two(3.0, 1)])),
            (0, json!([one(12.0, 1), two(3.0, 1)])),
            (300, json!([one(12.0, 1), two(4.0, 1)])),
            (1200, json!([one(12.0, 1), two(4.0, 1)])),
            (1800, json!([one(12.0, 1), two(4.0, 1)])),
        ]);

        let member = member_at(&snapshot, 1800);

        assert_eq!(on_bar(&member), Some(("example-two", true)));
        assert_eq!(member["accounts"][1]["active"], false);
        assert_eq!(member["accounts"][1].get("words"), None);
        let tooltip = member["bar"]["words"].as_str().expect("words");
        assert!(
            tooltip.ends_with("; no rise in the last 20 min"),
            "{tooltip}"
        );
    }

    #[test]
    fn of_equal_earlier_rises_the_first_account_is_on_the_bar() {
        let snapshot = kept_after([
            (-300, json!([one(11.0, 1), two(3.0, 1)])),
            (0, json!([one(12.0, 1), two(4.0, 1)])),
            (900, json!([one(12.0, 1), two(4.0, 1)])),
            (1500, json!([one(12.0, 1), two(4.0, 1)])),
        ]);

        assert_eq!(
            on_bar(&member_at(&snapshot, 1500)),
            Some(("example-one", true))
        );
    }

    #[test]
    fn without_any_rise_only_a_single_account_with_figures_is_on_the_bar() {
        let without_figures = json!({"number": 2, "usageStatus": "no_credentials"});

        let single = member_at(&kept(&json!([one(11.0, 1), without_figures])), 0);
        assert_eq!(on_bar(&single), Some(("example-one", true)));
        assert_eq!(
            single["bar"]["words"],
            "example-one: 5 hours 11%, resets in 1 h; week 22%, resets in 6 d 1 h; \
             whether it is in use is not known"
        );

        let several = member_at(&kept(&json!([one(11.0, 1), two(3.0, 1)])), 0);
        assert_eq!(on_bar(&several), None);
    }

    #[test]
    fn an_active_account_without_a_figure_is_not_on_the_bar() {
        let ending = |percent: f64| {
            let mut row = one(percent, 1);
            row["usage"] = json!({
                "fiveHour": {"pct": percent, "resetsAt": "2030-01-01T04:01:40Z"},
            });
            row
        };
        let snapshot = kept_after([
            (-300, json!([ending(11.0), two(3.0, 1)])),
            (0, json!([ending(12.0), two(3.0, 1)])),
        ]);

        assert_eq!(
            on_bar(&member_at(&snapshot, 99)),
            Some(("example-one", false))
        );
        let member = member_at(&snapshot, 100);
        assert_eq!(member["accounts"][0]["active"], true);
        assert_eq!(on_bar(&member), Some(("example-two", true)));
    }

    #[test]
    fn an_account_without_a_figure_is_never_on_the_bar() {
        for row in [
            json!({"number": 1, "usageStatus": "ok", "usage": {}}),
            json!({"number": 1, "usageStatus": "ok", "usage": {"fiveHour": {"pct": null}}}),
            json!({"number": 1, "usageStatus": "unavailable"}),
            json!({"number": 1, "usageStatus": "relogin_required"}),
        ] {
            assert_eq!(on_bar(&member_at(&kept(&json!([row])), 0)), None, "{row}");
        }
    }

    #[test]
    fn a_window_has_a_figure_only_where_one_is_known_and_current() {
        let ended = json!({"figure": "–", "resets": "reset, nothing newer known"});
        for (window, expected) in [
            (
                json!({"pct": 35.0, "resetsAt": "2030-01-01T06:10:00Z"}),
                json!({"figure": "35%", "resets": "resets in 2 h 10 min"}),
            ),
            (
                json!({"pct": 35.0, "resetsAt": "2030-01-01T04:00:01Z"}),
                json!({"figure": "35%", "resets": "resets in under a minute"}),
            ),
            (
                json!({"pct": 35.0, "resetsAt": "2030-01-01T04:00:00Z"}),
                ended,
            ),
            (json!({"pct": 35.0}), json!({"figure": "35%"})),
            (
                json!({"resetsAt": "2030-01-01T05:00:00Z"}),
                json!({"figure": "–", "resets": "resets in 1 h"}),
            ),
            (Value::Null, json!({"figure": "–"})),
        ] {
            let row = json!({
                "number": 1,
                "usageStatus": "ok",
                "usage": {"fiveHour": window, "sevenDay": {"pct": 70.0}},
            });

            let member = member_at(&kept(&json!([row])), 0);

            let account = &member["accounts"][0];
            assert_eq!(account["fiveHour"], expected, "{window}");
            assert_eq!(account["sevenDay"], json!({"figure": "70%"}), "{window}");
            assert_eq!(member["bar"]["fiveHour"], expected["figure"], "{window}");
            assert_eq!(member["bar"]["sevenDay"], "70%", "{window}");
        }
    }

    #[test]
    fn a_window_without_a_reset_time_has_its_figure_alone_on_the_bar() {
        let row = json!({
            "number": 1,
            "alias": "example-one",
            "usageStatus": "ok",
            "usage": {"sevenDay": {"pct": 70.0}},
        });

        assert_eq!(
            member_at(&kept(&json!([row])), 0)["bar"]["words"],
            "example-one: 5 hours –; week 70%; whether it is in use is not known"
        );
    }

    #[test]
    fn a_figure_is_a_whole_number_and_100_means_reached() {
        for (percent, expected) in [
            (0.0, "0%"),
            (34.4, "34%"),
            (34.5, "35%"),
            (99.4, "99%"),
            (99.6, "99%"),
            (100.0, "100%"),
            (104.2, "104%"),
        ] {
            let member = member_at(&kept(&json!([one(percent, 1)])), 0);
            assert_eq!(
                member["accounts"][0]["fiveHour"]["figure"], expected,
                "{percent}"
            );
        }
    }

    #[test]
    fn a_length_of_time_has_at_most_two_parts() {
        const MINUTE: u64 = 60;
        const HOUR: u64 = 60 * MINUTE;
        const DAY: u64 = 24 * HOUR;

        for (seconds, expected) in [
            (0, "under a minute"),
            (59, "under a minute"),
            (MINUTE, "1 min"),
            (25 * MINUTE + 59, "25 min"),
            (HOUR - 1, "59 min"),
            (2 * HOUR, "2 h"),
            (2 * HOUR + 59, "2 h"),
            (2 * HOUR + 10 * MINUTE, "2 h 10 min"),
            (DAY - 1, "23 h 59 min"),
            (3 * DAY + 59 * MINUTE, "3 d"),
            (3 * DAY + 4 * HOUR + 59 * MINUTE, "3 d 4 h"),
        ] {
            assert_eq!(length(Duration::from_secs(seconds)), expected, "{seconds}");
        }
    }

    #[test]
    fn each_state_has_its_words() {
        for (snapshot, state, words) in [
            (
                UsageSnapshot::default(),
                "no_reading_yet",
                "The usage has not been read yet",
            ),
            (
                failed(UsageSnapshot::default()),
                "not_available",
                "The usage cannot be read",
            ),
        ] {
            assert_eq!(
                member_at(&snapshot, 0),
                json!({"state": state, "words": words})
            );
        }

        assert_eq!(
            member_at(&kept(&json!([])), 0),
            json!({
                "state": "no_accounts",
                "words": "No subscription to show",
                "accounts": [],
                "accountsLeftOut": 0,
            })
        );

        let reading = kept(&json!([healthy(1)]));
        for (seconds, state, words) in [
            (0, "ok", "Read under a minute ago"),
            (120, "ok", "Read 2 min ago"),
            (2400, "stale", "Read 40 min ago, not current"),
        ] {
            let member = member_at(&reading, seconds);
            assert_eq!(member["state"], state);
            assert_eq!(member["words"], words);
        }
    }

    #[test]
    fn each_status_has_its_words() {
        let last_good = json!({"fiveHour": {"pct": 77.0}});
        for (row, words) in [
            (healthy(1), None),
            (
                not_current(&last_good, &json!(21_600)),
                Some("not current, 6 h old"),
            ),
            (not_current(&last_good, &Value::Null), Some("not current")),
            (
                json!({"number": 1, "usageStatus": "relogin_required"}),
                Some("sign in again in cswap"),
            ),
            (
                json!({"number": 1, "usageStatus": "no_credentials"}),
                Some("no credentials in cswap"),
            ),
            (
                json!({"number": 1, "usageStatus": "api_key"}),
                Some("an API key has no subscription limits"),
            ),
            (
                json!({"number": 1, "usageStatus": "unavailable"}),
                Some("no usage given"),
            ),
            (
                json!({"number": 1, "usageStatus": "something_new"}),
                Some("status not known"),
            ),
        ] {
            let member = member_at(&kept(&json!([row])), 0);
            let account = &member["accounts"][0];
            assert_eq!(
                account.get("words"),
                words.map(Value::from).as_ref(),
                "{row}"
            );
            assert_eq!(account.get("active"), None, "{row}");
            let has_usage = row.get("usage").or(row.get("lastGoodUsage")).is_some();
            for window in ["fiveHour", "sevenDay"] {
                assert_eq!(account.get(window).is_some(), has_usage, "{row}");
            }
        }
    }

    #[test]
    fn a_stale_reading_is_dimmed_and_not_current() {
        let snapshot = kept_after([
            (-300, json!([one(11.0, 1), two(3.0, 1)])),
            (0, json!([one(11.0, 1), two(4.0, 1)])),
        ]);
        assert_eq!(
            on_bar(&member_at(&snapshot, 899)),
            Some(("example-two", false))
        );

        let member = member_at(&snapshot, 900);

        assert_eq!(member["state"], "stale");
        assert_eq!(on_bar(&member), Some(("example-two", true)));
        for index in [0, 1] {
            let account = &member["accounts"][index];
            assert_eq!(account.get("active"), None);
            assert_eq!(account["words"], "not current, 15 min old");
        }
    }

    #[test]
    fn an_account_without_current_usage_can_be_on_the_bar_by_its_earlier_rise() {
        let last_good = json!({"fiveHour": {"pct": 12.0}});
        let snapshot = kept_after([
            (-300, json!([one(11.0, 1), two(3.0, 1)])),
            (0, json!([one(12.0, 1), two(3.0, 1)])),
            (
                300,
                json!([not_current(&last_good, &json!(301)), two(3.0, 1)]),
            ),
        ]);

        let member = member_at(&snapshot, 300);

        assert_eq!(member["state"], "ok");
        assert_eq!(on_bar(&member), Some(("example-one", true)));
        assert_eq!(member["accounts"][0]["words"], "not current, 5 min old");
    }

    #[test]
    fn accounts_beyond_those_listed_are_counted() {
        let rows: Vec<_> = (1..=12).map(healthy).collect();

        let member = member_at(&kept(&json!(rows)), 0);

        assert_eq!(member["accounts"].as_array().map(Vec::len), Some(8));
        assert_eq!(member["accountsLeftOut"], 4);
    }

    #[test]
    fn neither_an_e_mail_nor_an_organisation_is_told() {
        let private = |number: u64, alias: &str, percent: f64| {
            let mut row = named(used(number, percent, 1), alias);
            row["email"] = json!("one@example.invalid");
            row["organizationName"] = json!("Example Organisation");
            row
        };
        let rows = |percent| {
            json!([
                private(1, "one@example.invalid", 3.0),
                private(2, "Example Organisation", 3.0),
                private(4711, "example-one", percent),
            ])
        };
        let snapshot = kept_after([(-300, rows(11.0)), (0, rows(12.0))]);

        let member = member_at(&snapshot, 0);

        assert_eq!(on_bar(&member), Some(("example-one", false)));
        assert_eq!(member["accounts"][0]["label"], "Account 1");
        assert_eq!(member["accounts"][1]["label"], "Account 2");
        let text = member.to_string();
        for hidden in ["example.invalid", "Organisation", "4711"] {
            assert!(!text.contains(hidden), "{hidden} in {text}");
        }
    }
}
