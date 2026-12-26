//! The `callers` command: who called which route of the board server with which credential since it
//! started, read over the owner's channel. It never starts the board server.

use std::process::ExitCode;

use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::client::Client;
use crate::commands::Failure;
use crate::commands::running_server::{TIMEOUT, local_time, owners_failure, printable, read};
use crate::context::Context;

/// What the server says of a request that the table would not refuse.
const NOT_REFUSED: &str = "no";

const HEADINGS: [&str; 7] = [
    "would be refused",
    "route",
    "for",
    "credential",
    "program",
    "count",
    "last",
];

/// The answer of `GET /api/callers`.
#[derive(Deserialize)]
struct Answer {
    since: String,
    rows: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    route: String,
    /// The kinds of caller the route is for; none where it is for anyone.
    #[serde(rename = "for")]
    kinds: Vec<String>,
    credential: String,
    program: String,
    refused: String,
    count: u64,
    last: String,
}

/// Prints the record of callers.
///
/// # Errors
///
/// Fails when the server does not run, does not take the command over the owner's channel or gives
/// an answer that cannot be read.
pub fn run() -> Result<ExitCode, Failure> {
    let ctx = Context::from_env().map_err(|error| Failure::new(error.to_string()))?;
    let client = Client::of_owner(&ctx);
    let reply = client
        .get_without_starting("callers", TIMEOUT)
        .map_err(|error| owners_failure(&client, &error))?;
    for line in report(read(&reply)?, &TimeZone::system()) {
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}

/// The lines to print: when the record began, then its rows as a table, those that would be
/// refused first.
fn report(answer: Answer, zone: &TimeZone) -> Vec<String> {
    let since = local_time(&answer.since, zone);
    let mut rows = answer.rows;
    if rows.is_empty() {
        return vec![format!("nothing recorded since {since}")];
    }
    // The sort is stable, so each part keeps the order of the server.
    rows.sort_by_key(|row| row.refused == NOT_REFUSED);
    let mut table = vec![HEADINGS.map(str::to_owned)];
    table.extend(rows.iter().map(|row| cells(row, zone)));
    [format!("recorded since {since}")]
        .into_iter()
        .chain(aligned(&table))
        .collect()
}

fn cells(row: &Row, zone: &TimeZone) -> [String; 7] {
    let kinds = if row.kinds.is_empty() {
        "-".to_owned()
    } else {
        printable(&row.kinds.join(", "))
    };
    [
        printable(&row.refused),
        printable(&row.route),
        kinds,
        printable(&row.credential),
        printable(&row.program),
        row.count.to_string(),
        local_time(&row.last, zone),
    ]
}

/// The lines of `table`, each column as wide as its widest cell.
fn aligned(table: &[[String; 7]]) -> Vec<String> {
    let mut widths = [0; 7];
    for cells in table {
        for (width, cell) in widths.iter_mut().zip(cells) {
            *width = (*width).max(cell.chars().count());
        }
    }
    table
        .iter()
        .map(|cells| {
            let line: Vec<String> = cells
                .iter()
                .zip(widths)
                .map(|(cell, width)| format!("{cell:width$}"))
                .collect();
            line.join("  ").trim_end().to_owned()
        })
        .collect()
}

#[cfg(test)]
mod callers_record {
    use serde_json::json;

    use super::*;

    fn printed(answer: serde_json::Value) -> String {
        let answer: Answer = serde_json::from_value(answer).unwrap();
        report(answer, &TimeZone::fixed(jiff::tz::offset(2))).join("\n")
    }

    #[test]
    fn the_print_has_the_requests_that_would_be_refused_first() {
        let row = |route: &str, kinds: &[&str], credential: &str, program: &str, refused: &str| {
            json!({
                "route": route,
                "for": kinds,
                "credential": credential,
                "program": program,
                "refused": refused,
                "count": 3,
                "last": "2026-07-15T10:20:30Z",
            })
        };
        let answer = json!({
            "since": "2026-07-14T08:00:00Z",
            "rows": [
                row("GET /", &[], "nothing", "page", "no"),
                row("GET /api/board", &["device"], "nothing", "page", "yes"),
                row(
                    "POST /api/sessions/<sid>/events",
                    &["session"],
                    "session key",
                    "command line",
                    "no",
                ),
                row(
                    "POST /api/sessions/<sid>/items/<item>/done",
                    &["session"],
                    "session key",
                    "command line",
                    "yes, another's tab",
                ),
            ],
        });

        insta::assert_snapshot!(printed(answer), @r"
        recorded since 2026-07-14 10:00
        would be refused    route                                       for      credential   program       count  last
        yes                 GET /api/board                              device   nothing      page          3      2026-07-15 12:20
        yes, another's tab  POST /api/sessions/<sid>/items/<item>/done  session  session key  command line  3      2026-07-15 12:20
        no                  GET /                                       -        nothing      page          3      2026-07-15 12:20
        no                  POST /api/sessions/<sid>/events             session  session key  command line  3      2026-07-15 12:20
        ");
    }

    #[test]
    fn an_empty_record_is_said_to_be_empty() {
        let answer = json!({"since": "2026-07-14T08:00:00Z", "rows": []});

        assert_eq!(printed(answer), "nothing recorded since 2026-07-14 10:00");
    }
}
