//! The `deployment` command: declaring a session a deploy hub, and writing and listing the rows
//! of its deployments.

use std::process::ExitCode;
use std::str::FromStr;

use board_core::deployments::{RowState, RunState, UnknownState};
use board_core::id::is_valid_id;
use clap::Subcommand;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::client::Client;
use crate::commands::current_session::{self, SessionOption};
use crate::commands::{Failure, server_failure};
use crate::context::Context;

/// What `agent-board deployment` is asked to do. The states are read as texts, so that a wrong
/// one is refused with the server's sentence and not with `clap`'s.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Verb {
    /// Declare the session a deploy hub, which takes deploy requests
    Hub {
        #[command(flatten)]
        session: SessionOption,
        /// Take the declaration back
        #[arg(long)]
        none: bool,
    },
    /// Add the row of a pull request or workflow run and print its id
    Add {
        #[command(flatten)]
        session: SessionOption,
        /// The address of the pull request or of the workflow run
        url: String,
        /// The title; else <repo>#<number> or <repo> run <run id>
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        title: Option<String>,
    },
    /// Set the state of a row
    State {
        #[command(flatten)]
        session: SessionOption,
        /// The row's id, as add printed it
        #[arg(value_parser = id)]
        id: String,
        /// One of the states that 'agent-board deployment --help' lists
        state: String,
        /// The note; "" removes it, without --note it stays
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        note: Option<String>,
    },
    /// Add a workflow run to a row, or update the one with this address
    Run {
        #[command(flatten)]
        session: SessionOption,
        /// The row's id, as add printed it
        #[arg(value_parser = id)]
        id: String,
        /// The address of the workflow run
        #[arg(value_name = "RUN_URL")]
        url: String,
        /// One of the run states that 'agent-board deployment --help' lists
        state: String,
        /// What the run is called; kept when not given
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        label: Option<String>,
        /// Where in the run it is; removed when not given
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        stage: Option<String>,
    },
    /// Set the note of a row
    Note {
        #[command(flatten)]
        session: SessionOption,
        /// The row's id, as add printed it
        #[arg(value_parser = id)]
        id: String,
        /// The note; "" removes it
        #[arg(allow_hyphen_values = true)]
        text: String,
    },
    /// List the unfinished rows: id, state, ended runs of all runs, title, note
    List {
        #[command(flatten)]
        session: SessionOption,
        /// List the finished rows too
        #[arg(long)]
        all: bool,
    },
}

impl Verb {
    /// The option that names the session, which every verb has.
    #[must_use]
    pub fn session(&self) -> &SessionOption {
        match self {
            Self::Hub { session, .. }
            | Self::Add { session, .. }
            | Self::State { session, .. }
            | Self::Run { session, .. }
            | Self::Note { session, .. }
            | Self::List { session, .. } => session,
        }
    }
}

/// A row as the server lists it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    id: String,
    state: String,
    finished: bool,
    ended_runs: usize,
    runs: usize,
    title: String,
    note: String,
}

#[derive(Deserialize)]
struct Rows {
    rows: Vec<Row>,
}

#[derive(Deserialize)]
struct Added {
    id: String,
}

/// Runs one verb for session `sid`. Only `add` and `list` print anything.
///
/// # Errors
///
/// Fails for a word that is no state, before anything is asked of the server, and with the
/// server's error when it rejects the request.
pub fn run(ctx: &Context, sid: &str, verb: Verb) -> Result<ExitCode, Failure> {
    match verb {
        Verb::Hub { none, .. } => {
            write(ctx, sid, "hub", &json!({"declared": !none}))?;
        }
        Verb::Add { url, title, .. } => {
            let reply = write(ctx, sid, "", &json!({"url": url, "title": title}))?;
            println!("{}", read::<Added>(&reply)?.id);
        }
        Verb::State {
            id, state, note, ..
        } => {
            let state = word::<RowState>(&state)?;
            let body = json!({"state": state.as_str(), "note": note});
            write(ctx, sid, &format!("{id}/state"), &body)?;
        }
        Verb::Run {
            id,
            url,
            state,
            label,
            stage,
            ..
        } => {
            let state = word::<RunState>(&state)?;
            let body = json!({"url": url, "state": state.as_str(), "label": label, "stage": stage});
            write(ctx, sid, &format!("{id}/run"), &body)?;
        }
        Verb::Note { id, text, .. } => {
            write(ctx, sid, &format!("{id}/note"), &json!({"note": text}))?;
        }
        Verb::List { all, .. } => list(ctx, sid, all)?,
    }
    Ok(ExitCode::SUCCESS)
}

fn id(value: &str) -> Result<String, &'static str> {
    if is_valid_id(value) {
        Ok(value.to_owned())
    } else {
        Err("an id is letters, digits, _, - and dots, and does not start with a dot")
    }
}

fn word<S: FromStr<Err = UnknownState>>(word: &str) -> Result<S, Failure> {
    word.parse()
        .map_err(|error: UnknownState| Failure::new(error.to_string()))
}

/// Posts `body` to the session's deployments, to `path` below them, keeps the session alive and
/// returns the server's answer.
fn write(ctx: &Context, sid: &str, path: &str, body: &Value) -> Result<String, Failure> {
    let mut route = format!("sessions/{sid}/deployments");
    if !path.is_empty() {
        route.push('/');
        route.push_str(path);
    }
    let reply = Client::of_session(ctx)
        .request("POST", &route, Some(&body.to_string()))
        .map_err(|error| server_failure(&error))?;
    current_session::keep_alive(ctx, sid);
    Ok(reply)
}

fn list(ctx: &Context, sid: &str, all: bool) -> Result<(), Failure> {
    let reply = Client::of_session(ctx)
        .request("GET", &format!("sessions/{sid}/deployments"), None)
        .map_err(|error| server_failure(&error))?;
    for row in read::<Rows>(&reply)?.rows {
        if all || !row.finished {
            println!("{}", line(&row));
        }
    }
    Ok(())
}

fn read<'a, T: Deserialize<'a>>(reply: &'a str) -> Result<T, Failure> {
    serde_json::from_str(reply)
        .map_err(|_| Failure::new("the board server gave an answer this command cannot read"))
}

/// The row as one line of tab-separated fields. A control character in a field, which could be
/// taken for the end of the field or of the line, becomes a space.
fn line(row: &Row) -> String {
    let runs = format!("{}/{}", row.ended_runs, row.runs);
    [&row.id, &row.state, &runs, &row.title, &row.note]
        .map(|field| field.replace(char::is_control, " "))
        .join("\t")
}
