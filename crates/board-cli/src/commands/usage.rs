//! The `usage` command: the last reading of the usage of the Claude subscriptions that the board
//! server holds. It asks the server only, so it reads no usage itself.

use std::process::ExitCode;

use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::client::Client;
use crate::commands::Failure;
use crate::commands::running_server::{self, counted, local_time, printable, span};
use crate::context::Context;

const OFF: &str = "reading the usage is off: set AGENT_BOARD_USAGE=1 for the board server to \
                   switch it on";
const NO_READING_YET: &str = "the board has not read the usage yet";
const NO_ACCOUNTS: &str = "there is no account to show the usage of";

/// The answer of `GET /api/usage`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    enabled: bool,
    state: Option<String>,
    reason: Option<String>,
    interval_minutes: Option<u64>,
    read_seconds_ago: Option<u64>,
    /// How far back a rise makes an account active. An older server, which tells nothing of use,
    /// leaves it out.
    active_within_minutes: Option<u64>,
    accounts: Option<Vec<Account>>,
    accounts_left_out: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    label: String,
    status: String,
    /// Why the account has no usage to show at all.
    reason: Option<String>,
    age_seconds: Option<u64>,
    /// Absent when it is not known.
    active: Option<bool>,
    rose_seconds_ago: Option<u64>,
    five_hour: Option<Window>,
    seven_day: Option<Window>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    #[serde(default)]
    ended: bool,
    percent: Option<f64>,
    resets_at: Option<String>,
}

/// Prints what the board holds of the usage.
///
/// # Errors
///
/// Fails when the server does not run, is older than the command or gives an answer that cannot
/// be read.
pub fn run() -> Result<ExitCode, Failure> {
    let ctx = Context::from_env().map_err(|error| Failure::new(error.to_string()))?;
    let answer: Answer = running_server::get(&Client::of_owner(&ctx), "usage")?;
    let lines = report(&answer, &TimeZone::system()).ok_or_else(running_server::unreadable)?;
    for line in lines {
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}

/// The lines to print, or `None` for an answer that lacks what its state needs.
fn report(answer: &Answer, zone: &TimeZone) -> Option<Vec<String>> {
    if !answer.enabled {
        return Some(vec![OFF.to_owned()]);
    }
    let reason = answer.reason.as_deref().map(reason_in_words);
    let left_out = answer.accounts_left_out.and_then(left_out_line);
    match answer.state.as_deref()? {
        "no_reading_yet" => Some(vec![NO_READING_YET.to_owned()]),
        "not_available" => Some(vec![format!("the usage is not available: {}", reason?)]),
        "no_accounts" => Some(
            [NO_ACCOUNTS.to_owned()]
                .into_iter()
                .chain(left_out)
                .collect(),
        ),
        state => {
            let note = match state {
                "ok" => None,
                _ => Some(reason.map_or_else(
                    || printable(state),
                    |reason| format!("{}: {reason}", printable(state)),
                )),
            };
            let (Some(age), Some(interval), Some(accounts)) = (
                answer.read_seconds_ago,
                answer.interval_minutes,
                &answer.accounts,
            ) else {
                // A newer server may have a state without a reading, which is named as it is.
                return note.filter(|_| state != "stale").map(|note| vec![note]);
            };
            let mut first = format!(
                "the board read the usage {} ago; it reads every {}",
                span(age),
                counted(interval, "minute")
            );
            if let Some(note) = note {
                first = format!("{first}; {note}");
            }
            Some(
                [first]
                    .into_iter()
                    .chain(
                        accounts.iter().map(|account| {
                            account_line(account, answer.active_within_minutes, zone)
                        }),
                    )
                    .chain(left_out)
                    .collect(),
            )
        }
    }
}

fn account_line(account: &Account, active_within_minutes: Option<u64>, zone: &TimeZone) -> String {
    let label = printable(&account.label);
    if let Some(reason) = &account.reason {
        return format!("{label}  {}", printable(reason));
    }
    let status = match account.status.as_str() {
        "ok" => None,
        "stale" => Some("not current".to_owned()),
        "error" => Some("no usage given".to_owned()),
        "unknown" => Some("status not known".to_owned()),
        other => Some(printable(other)),
    };
    let in_use = active_within_minutes
        .filter(|_| account.status == "ok")
        .map(|minutes| use_in_words(account, minutes));
    [
        Some(label),
        Some(format!(
            "5 hours: {}",
            window(account.five_hour.as_ref(), zone)
        )),
        Some(format!(
            "week: {}",
            window(account.seven_day.as_ref(), zone)
        )),
        account.age_seconds.map(|age| format!("{} old", span(age))),
        status,
        in_use,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("  ")
}

fn use_in_words(account: &Account, active_within_minutes: u64) -> String {
    let rose = account.rose_seconds_ago.map(span);
    match account.active {
        Some(true) => rose.map_or_else(
            || "active".to_owned(),
            |ago| format!("active: use last rose {ago} ago"),
        ),
        Some(false) => {
            let no_rise = format!(
                "no rise in the last {}",
                counted(active_within_minutes, "minute")
            );
            match rose {
                Some(ago) => format!("{no_rise}, last rose {ago} ago"),
                None => no_rise,
            }
        }
        None => "whether it is in use is not known yet".to_owned(),
    }
}

fn window(window: Option<&Window>, zone: &TimeZone) -> String {
    let Some(window) = window else {
        return "not known".to_owned();
    };
    if window.ended {
        return "ended, nothing newer known".to_owned();
    }
    let percent = window
        .percent
        .map_or_else(|| "not known".to_owned(), |percent| format!("{percent}%"));
    match &window.resets_at {
        Some(resets_at) => format!("{percent}, resets {}", local_time(resets_at, zone)),
        None => percent,
    }
}

fn reason_in_words(reason: &str) -> String {
    match reason {
        "tool_not_found" => "cswap was not found",
        "run_not_started" => "the run of cswap could not be started",
        "too_much_output" => "cswap printed too much",
        "took_too_long" => "cswap took too long",
        "no_answer" => "cswap gave no answer",
        "unreadable_answer" => "cswap gave an answer the board cannot read",
        "tool_error" => "cswap reported an error",
        "unsupported_version" => "the board does not know this version of cswap",
        "run_under_way" => "a run of cswap is still under way",
        "no_recent_run" => "no run of cswap since then; the computer may have slept",
        other => return printable(other),
    }
    .to_owned()
}

fn left_out_line(left_out: u64) -> Option<String> {
    (left_out > 0).then(|| format!("not shown: {}", counted(left_out, "more account")))
}
