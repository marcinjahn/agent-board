//! What `cswap list --json` says of the usage of each account.

use std::time::Duration;

use jiff::Timestamp;
use serde_json::{Map, Value};

use super::label::Label;

const SCHEMA_VERSION: u64 = 1;

const MAX_ACCOUNTS: usize = 8;

/// The accounts in the order of their slots.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub accounts: Vec<Account>,
    /// How many rows of the answer are not among `accounts`.
    pub left_out: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    /// Tells accounts of different readings apart; it is never shown or logged.
    pub slot: u64,
    pub label: Label,
    pub status: AccountStatus,
}

/// The state of an account, with its usage where there is one that may be shown.
#[derive(Debug, Clone, PartialEq)]
pub enum AccountStatus {
    Ok(Usage),
    /// There is no current usage, only the last good one.
    Stale(Usage),
    Error,
    SignInNeeded,
    NoCredentials,
    ApiKey,
    Unknown,
}

/// The usage as the program gave it: a window may have ended since.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    /// How old the usage was when the program answered.
    pub age: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    /// May be over 100.
    pub percent: Option<f64>,
    pub resets_at: Option<Timestamp>,
}

/// Why there is no reading. No reason holds anything that the program printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReadingFailure {
    #[error("no_answer")]
    NoAnswer,
    #[error("unreadable_answer")]
    UnreadableAnswer,
    #[error("tool_error")]
    ToolError,
    #[error("unsupported_version")]
    UnsupportedVersion,
}

/// An object of the answer. It holds e-mails and other private values, so it has no `Debug`.
#[derive(Clone, Copy)]
struct Object<'a>(&'a Map<String, Value>);

impl<'a> Object<'a> {
    /// The member called `name`; one that is null counts as missing.
    fn member(self, name: &str) -> Option<&'a Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }

    fn object(self, name: &str) -> Option<Self> {
        self.member(name)?.as_object().map(Self)
    }

    fn text(self, name: &str) -> Option<&'a str> {
        self.member(name)?.as_str()
    }

    fn whole_number(self, name: &str) -> Option<u64> {
        self.member(name)?.as_u64()
    }

    fn number(self, name: &str) -> Option<f64> {
        self.member(name)?.as_f64()
    }
}

/// Reads the standard output of `cswap list --json`.
///
/// # Errors
///
/// [`ReadingFailure`] when the output is not a list of accounts in the known version. A row that
/// cannot be read is no failure: it is counted as left out.
pub fn read(output: &[u8]) -> Result<Reading, ReadingFailure> {
    if output.trim_ascii().is_empty() {
        return Err(ReadingFailure::NoAnswer);
    }
    let answer: Map<String, Value> =
        serde_json::from_slice(output).map_err(|_| ReadingFailure::UnreadableAnswer)?;
    let answer = Object(&answer);
    let rows = answer.member("accounts");
    if rows.is_none() && answer.member("error").is_some() {
        return Err(ReadingFailure::ToolError);
    }
    if answer.whole_number("schemaVersion") != Some(SCHEMA_VERSION) {
        return Err(ReadingFailure::UnsupportedVersion);
    }
    let rows = rows
        .and_then(Value::as_array)
        .ok_or(ReadingFailure::UnreadableAnswer)?;

    let mut numbered: Vec<(u64, Object<'_>)> = rows
        .iter()
        .filter_map(|row| {
            let row = Object(row.as_object()?);
            Some((row.whole_number("number")?, row))
        })
        .collect();
    numbered.sort_by_key(|(number, _)| *number);
    let accounts: Vec<Account> = numbered
        .into_iter()
        .take(MAX_ACCOUNTS)
        .map(|(number, row)| account(number, row))
        .collect();
    let left_out = rows.len() - accounts.len();
    Ok(Reading { accounts, left_out })
}

fn account(number: u64, row: Object<'_>) -> Account {
    let private = [row.text("email"), row.text("organizationName")];
    Account {
        slot: number,
        label: Label::new(number, row.text("alias"), private),
        status: status(row),
    }
}

fn status(row: Object<'_>) -> AccountStatus {
    let current = usage(row, "usage", "usageAgeSeconds");
    match (row.text("usageStatus"), current) {
        (Some("ok"), Some(current)) => AccountStatus::Ok(current),
        (Some("relogin_required"), _) => AccountStatus::SignInNeeded,
        (Some("no_credentials"), _) => AccountStatus::NoCredentials,
        (Some("api_key"), _) => AccountStatus::ApiKey,
        (
            Some(
                "ok"
                | "token_expired"
                | "foreign_credential"
                | "keychain_unavailable"
                | "unavailable",
            ),
            _,
        ) => usage(row, "lastGoodUsage", "lastGoodAgeSeconds")
            .map_or(AccountStatus::Error, AccountStatus::Stale),
        _ => AccountStatus::Unknown,
    }
}

fn usage(row: Object<'_>, name: &str, age_name: &str) -> Option<Usage> {
    let usage = row.object(name)?;
    Some(Usage {
        five_hour: usage.object("fiveHour").map(window),
        seven_day: usage.object("sevenDay").map(window),
        age: row
            .number(age_name)
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok()),
    })
}

fn window(window: Object<'_>) -> Window {
    Window {
        percent: window.number("pct"),
        resets_at: window.text("resetsAt").and_then(|time| time.parse().ok()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const STATUSES_WITH_LAST_GOOD: [&str; 5] = [
        "ok",
        "token_expired",
        "foreign_credential",
        "keychain_unavailable",
        "unavailable",
    ];

    fn read_value(answer: &Value) -> Result<Reading, ReadingFailure> {
        read(answer.to_string().as_bytes())
    }

    fn read_rows(rows: &Value) -> Reading {
        read_value(&json!({"schemaVersion": 1, "activeAccountNumber": null, "accounts": rows}))
            .expect("a reading")
    }

    fn status_of(row: &Value) -> AccountStatus {
        let mut reading = read_rows(&json!([row]));
        reading.accounts.remove(0).status
    }

    fn labels(reading: &Reading) -> Vec<String> {
        reading
            .accounts
            .iter()
            .map(|account| account.label.to_string())
            .collect()
    }

    fn time(text: &str) -> Timestamp {
        text.parse().expect("a timestamp")
    }

    /// The five-hour window read from `window`, in a healthy row.
    fn five_hour(window: &Value) -> Option<Window> {
        let row = json!({"number": 1, "usageStatus": "ok", "usage": {"fiveHour": window}});
        match status_of(&row) {
            AccountStatus::Ok(usage) => usage.five_hour,
            other => panic!("not ok: {other:?}"),
        }
    }

    fn age(seconds: &Value) -> Option<Duration> {
        let row = json!({
            "number": 1, "usageStatus": "ok", "usage": {}, "usageAgeSeconds": seconds,
        });
        match status_of(&row) {
            AccountStatus::Ok(usage) => usage.age,
            other => panic!("not ok: {other:?}"),
        }
    }

    /// A row with a last good usage, and with a current one if `usage` is an object.
    fn row_with_last_good(usage_status: &Value, usage: &Value) -> Value {
        json!({
            "number": 1,
            "usageStatus": usage_status,
            "usage": usage,
            "usageAgeSeconds": 5.0,
            "lastGoodUsage": {
                "fiveHour": {"pct": 33.0, "resetsAt": "2029-12-30T04:00:00+00:00"},
                "sevenDay": {"pct": 44.0, "resetsAt": "2030-01-03T05:00:00+00:00"},
            },
            "lastGoodAgeSeconds": 187_200.0,
        })
    }

    fn last_good() -> Usage {
        Usage {
            five_hour: Some(Window {
                percent: Some(33.0),
                resets_at: Some(time("2029-12-30T04:00:00Z")),
            }),
            seven_day: Some(Window {
                percent: Some(44.0),
                resets_at: Some(time("2030-01-03T05:00:00Z")),
            }),
            age: Some(Duration::from_hours(52)),
        }
    }

    #[test]
    fn a_healthy_account_has_its_windows_and_their_age() {
        let reading = read_rows(&json!([{
            "number": 1,
            "email": "one@example.invalid",
            "organizationName": "",
            "active": true,
            "usageStatus": "ok",
            "usage": {
                "fiveHour": {
                    "pct": 11.0,
                    "resetsAt": "2030-01-01T05:00:00+00:00",
                    "countdown": "1h 11m",
                    "clock": "06:00",
                },
                "sevenDay": {"pct": 22, "resetsAt": "2030-01-07T05:00:00Z"},
            },
            "alias": "example-one",
            "usageFetchedAt": "2030-01-01T03:49:00Z",
            "usageAgeSeconds": 1.5,
        }]));

        assert_eq!(labels(&reading), ["example-one"]);
        assert_eq!(reading.left_out, 0);
        assert_eq!(
            reading.accounts[0].status,
            AccountStatus::Ok(Usage {
                five_hour: Some(Window {
                    percent: Some(11.0),
                    resets_at: Some(time("2030-01-01T05:00:00Z")),
                }),
                seven_day: Some(Window {
                    percent: Some(22.0),
                    resets_at: Some(time("2030-01-07T05:00:00Z")),
                }),
                age: Some(Duration::from_millis(1500)),
            })
        );
    }

    #[test]
    fn an_answer_without_accounts_is_an_empty_reading() {
        assert_eq!(
            read_rows(&json!([])),
            Reading {
                accounts: Vec::new(),
                left_out: 0,
            }
        );
    }

    #[test]
    fn accounts_come_in_the_order_of_their_slots() {
        let two = read_rows(&json!([{"number": 5}, {"number": 2}]));
        assert_eq!(labels(&two), ["Account 2", "Account 5"]);
        assert_eq!(two.left_out, 0);
    }

    #[test]
    fn only_the_first_eight_accounts_are_given() {
        let rows: Vec<Value> = (1..=12)
            .rev()
            .map(|number| json!({"number": number * 2}))
            .collect();

        let reading = read_rows(&json!(rows));

        let expected: Vec<String> = (1..=8)
            .map(|number| format!("Account {}", number * 2))
            .collect();
        assert_eq!(labels(&reading), expected);
        assert_eq!(reading.left_out, 4);
    }

    #[test]
    fn a_row_without_a_whole_number_is_left_out() {
        let reading = read_rows(&json!([
            "a row",
            null,
            [1],
            {"alias": "example-one"},
            {"number": null},
            {"number": "1"},
            {"number": 1.5},
            {"number": -1},
            {"number": 3},
        ]));

        assert_eq!(labels(&reading), ["Account 3"]);
        assert_eq!(reading.left_out, 8);
    }

    #[test]
    fn an_account_without_current_usage_is_stale_with_its_last_good_one() {
        for usage_status in STATUSES_WITH_LAST_GOOD {
            assert_eq!(
                status_of(&row_with_last_good(&json!(usage_status), &json!(null))),
                AccountStatus::Stale(last_good()),
                "{usage_status}"
            );
        }
    }

    #[test]
    fn an_account_without_any_usage_is_an_error() {
        for usage_status in STATUSES_WITH_LAST_GOOD {
            for row in [
                json!({"number": 1, "usageStatus": usage_status}),
                json!({
                    "number": 1,
                    "usageStatus": usage_status,
                    "usage": null,
                    "lastGoodUsage": null,
                    "lastGoodAgeSeconds": 60.0,
                }),
                json!({"number": 1, "usageStatus": usage_status, "lastGoodUsage": 33.0}),
            ] {
                assert_eq!(status_of(&row), AccountStatus::Error, "{row}");
            }
        }
    }

    #[test]
    fn an_account_that_cannot_have_a_current_usage_never_shows_an_old_one() {
        let usage = json!({"fiveHour": {"pct": 11.0}});
        for (usage_status, expected) in [
            ("relogin_required", AccountStatus::SignInNeeded),
            ("no_credentials", AccountStatus::NoCredentials),
            ("api_key", AccountStatus::ApiKey),
        ] {
            for row in [
                json!({"number": 1, "usageStatus": usage_status}),
                row_with_last_good(&json!(usage_status), &json!(null)),
                row_with_last_good(&json!(usage_status), &usage),
            ] {
                assert_eq!(status_of(&row), expected, "{row}");
            }
        }
    }

    #[test]
    fn a_status_that_is_not_known_shows_no_usage() {
        let usage = json!({"fiveHour": {"pct": 11.0}});
        for usage_status in [json!("a_new_status"), json!("OK"), json!(1), json!(null)] {
            assert_eq!(
                status_of(&row_with_last_good(&usage_status, &usage)),
                AccountStatus::Unknown,
                "{usage_status}"
            );
        }
        assert_eq!(status_of(&json!({"number": 1})), AccountStatus::Unknown);
    }

    #[test]
    fn a_percentage_is_kept_as_it_is_and_absent_when_it_is_no_number() {
        for (pct, expected) in [
            (json!(0), Some(0.0)),
            (json!(55.5), Some(55.5)),
            (json!(130.0), Some(130.0)),
            (json!(null), None),
            (json!("55"), None),
        ] {
            let window = five_hour(&json!({"pct": pct})).expect("a window");
            assert_eq!(window.percent, expected, "{pct}");
        }
        assert_eq!(
            five_hour(&json!({})),
            Some(Window {
                percent: None,
                resets_at: None,
            })
        );
    }

    #[test]
    fn a_reset_time_is_absent_when_it_cannot_be_read() {
        let reset = time("2030-01-01T05:00:00Z");
        for (resets_at, expected) in [
            (json!("2030-01-01T05:00:00Z"), Some(reset)),
            (json!("2030-01-01T05:00:00+00:00"), Some(reset)),
            (json!("2030-01-01T07:00:00+02:00"), Some(reset)),
            (json!("2030-01-01T05:00:00"), None),
            (json!("tomorrow"), None),
            (json!(""), None),
            (json!(1_893_474_000), None),
            (json!(null), None),
        ] {
            assert_eq!(
                five_hour(&json!({"pct": 11.0, "resetsAt": resets_at})),
                Some(Window {
                    percent: Some(11.0),
                    resets_at: expected,
                }),
                "{resets_at}"
            );
        }
    }

    #[test]
    fn a_missing_window_is_absent() {
        for window in [json!(null), json!(11.0), json!([])] {
            assert_eq!(five_hour(&window), None, "{window}");
        }
        assert_eq!(
            status_of(&json!({
                "number": 1, "usageStatus": "ok", "usage": {"sevenDay": {"pct": 55.0}},
            })),
            AccountStatus::Ok(Usage {
                five_hour: None,
                seven_day: Some(Window {
                    percent: Some(55.0),
                    resets_at: None,
                }),
                age: None,
            })
        );
    }

    #[test]
    fn an_age_that_is_negative_or_no_number_is_absent() {
        for (seconds, expected) in [
            (json!(0.0), Some(Duration::ZERO)),
            (json!(600), Some(Duration::from_secs(600))),
            (json!(-1.0), None),
            (json!("600"), None),
            (json!(1e300), None),
            (json!(null), None),
        ] {
            assert_eq!(age(&seconds), expected, "{seconds}");
        }
    }

    #[test]
    fn output_without_text_is_no_answer() {
        for output in ["", " \r\n\t"] {
            assert_eq!(read(output.as_bytes()), Err(ReadingFailure::NoAnswer));
        }
    }

    #[test]
    fn output_that_holds_no_list_of_accounts_is_unreadable() {
        for output in [
            "Traceback",
            r#"{"schemaVersion": 1, "accounts": ["#,
            "null",
            "[1, []]",
            r#"{"schemaVersion": 1}"#,
            r#"{"schemaVersion": 1, "accounts": null}"#,
            r#"{"schemaVersion": 1, "accounts": {}}"#,
        ] {
            assert_eq!(
                read(output.as_bytes()),
                Err(ReadingFailure::UnreadableAnswer),
                "{output}"
            );
        }
        assert_eq!(read(b"\xff"), Err(ReadingFailure::UnreadableAnswer));
    }

    #[test]
    fn an_error_instead_of_accounts_is_an_error_of_the_tool_in_any_version() {
        let error = json!({"type": "ConfigError", "message": "made up"});
        for answer in [
            json!({"schemaVersion": 1, "error": error}),
            json!({"schemaVersion": 2, "error": error}),
            json!({"error": error}),
        ] {
            assert_eq!(
                read_value(&answer),
                Err(ReadingFailure::ToolError),
                "{answer}"
            );
        }
    }

    #[test]
    fn accounts_are_read_beside_an_error() {
        let answer = json!({"schemaVersion": 1, "error": {}, "accounts": [{"number": 1}]});
        assert_eq!(
            labels(&read_value(&answer).expect("a reading")),
            ["Account 1"]
        );
    }

    #[test]
    fn any_other_version_is_not_supported() {
        for answer in [
            json!({"accounts": []}),
            json!({"schemaVersion": null, "accounts": []}),
            json!({"schemaVersion": 2, "accounts": []}),
            json!({"schemaVersion": "1", "accounts": []}),
        ] {
            assert_eq!(
                read_value(&answer),
                Err(ReadingFailure::UnsupportedVersion),
                "{answer}"
            );
        }
    }

    #[test]
    fn nothing_private_is_kept() {
        const MARKER: &str = "marker";
        let row = |number: u64, alias: &str, usage_status: &str| {
            json!({
                "number": number,
                "alias": alias,
                "email": "marker-mail@example.invalid",
                "organizationName": "Marker Org",
                "organizationUuid": "marker-uuid",
                "plan": "marker-plan",
                "usageStatus": usage_status,
                "usageError": "marker-usage-error",
                "usage": {
                    "fiveHour": {
                        "pct": 11.0, "resetsAt": "marker-time", "countdown": "marker-countdown",
                    },
                    "spend": {"note": "marker-spend"},
                },
                "lastGoodUsage": {"sevenDay": {"pct": 44.0, "clock": "marker-clock"}},
                "markerField": "marker-value",
            })
        };
        let reading = read_value(&json!({
            "schemaVersion": 1,
            "duplicateAccountWarnings": ["marker-warning"],
            "accounts": [
                row(1, "marker@example.invalid", "ok"),
                row(2, "<i>marker</i>", "unavailable"),
                row(3, "marker org", "relogin_required"),
                row(4, "MARKER-MAIL@example.invalid", "marker-status"),
                {"number": "marker-number"},
            ],
        }))
        .expect("a reading");

        assert_eq!(
            labels(&reading),
            ["Account 1", "Account 2", "Account 3", "Account 4"]
        );
        assert_eq!(reading.left_out, 1);
        let shown = format!("{reading:?}").to_lowercase();
        assert!(!shown.contains(MARKER), "{shown}");

        let error = json!({"type": "MarkerError", "message": "marker-message"});
        for output in [
            json!({"schemaVersion": 1, "error": error}).to_string(),
            json!({"schemaVersion": "marker", "accounts": []}).to_string(),
            json!({"schemaVersion": 1, "accounts": "marker"}).to_string(),
            "marker".to_owned(),
        ] {
            let failure = read(output.as_bytes()).expect_err("a failure");
            let shown = format!("{failure:?} {failure}").to_lowercase();
            assert!(!shown.contains(MARKER), "{shown}");
        }
    }
}
