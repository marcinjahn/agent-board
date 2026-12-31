//! The `deployment` command: declaring a session a deploy hub, writing and listing the entries of
//! the deploy queue as the accepted hub, and finding what the queue says of pull requests.

use std::process::ExitCode;
use std::str::FromStr;
use std::time::Duration;

use board_core::deployments::{RowState, RunState, UnknownState};
use board_core::id::is_valid_id;
use clap::Subcommand;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::client::{Client, RequestError};
use crate::commands::current_session::{self, SessionOption};
use crate::commands::{Failure, OLDER_SERVER, server_failure};
use crate::context::Context;

/// What `find` exits with when the server does not let this caller read.
const REFUSED: u8 = 3;
/// What `find` exits with when no server answers, so there is no hub to ask.
const NO_SERVER: u8 = 4;

const FIND_TIMEOUT: Duration = Duration::from_secs(3);

/// What `agent-board deployment` is asked to do. The states are read as texts, so that a wrong
/// one is refused with the server's sentence and not with `clap`'s.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Verb {
    /// Declare the session a deploy hub, which works once the user accepts it
    Hub {
        #[command(flatten)]
        session: SessionOption,
        /// You read deploy notes, so requests with one may come
        #[arg(long, conflicts_with = "none")]
        notes: bool,
        /// GitHub news of the entries may be typed to you
        #[arg(long, conflicts_with = "none")]
        lines: bool,
        /// Take the declaration back
        #[arg(long)]
        none: bool,
    },
    /// Add a pull request or workflow run to the queue and print its id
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
        #[arg(
            long,
            value_name = "ITEM",
            value_parser = id,
            help = "With needs_you: your board's item that asks the user"
        )]
        question: Option<String>,
    },
    /// Hold a deployment until the user lets you go on
    Hold {
        #[command(flatten)]
        session: SessionOption,
        /// The row's id, as add printed it
        #[arg(value_parser = id)]
        id: String,
        /// What you hold before, in a few words
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        before: String,
    },
    /// Print a deployment with the user's note and the signals given
    Show {
        #[command(flatten)]
        session: SessionOption,
        /// The row's id, as add printed it
        #[arg(value_parser = id)]
        id: String,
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
    /// Have the board tell the session when a pull request is merged or deployed
    Wait {
        #[command(flatten)]
        session: SessionOption,
        /// The address of the pull request
        url: String,
        /// merged or deployed
        #[arg(required_unless_present = "none", conflicts_with = "none")]
        point: Option<String>,
        /// Take back what the session waits for of this pull request
        #[arg(long)]
        none: bool,
    },
    /// Print as JSON what the deploy queue says of each pull request
    Find {
        #[command(flatten)]
        session: SessionOption,
        /// The addresses of the pull requests
        #[arg(required = true, value_name = "URL")]
        urls: Vec<String>,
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
            | Self::Hold { session, .. }
            | Self::Show { session, .. }
            | Self::Run { session, .. }
            | Self::Note { session, .. }
            | Self::List { session, .. }
            | Self::Wait { session, .. }
            | Self::Find { session, .. } => session,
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
#[serde(rename_all = "camelCase")]
struct Added {
    id: String,
    state: String,
    /// Whether the deployment was under way already, so that nothing was added or taken over.
    under_way: bool,
}

/// What of the answer to a declaration the command looks at.
#[derive(Deserialize)]
struct Declaration {
    lines: Option<bool>,
}

#[derive(Deserialize)]
struct Shown {
    text: String,
}

#[derive(Deserialize)]
struct Waiting {
    /// Whether the session still waits for something of the pull request.
    waiting: bool,
    /// Whether the board can type the answer into the session.
    typed: bool,
}

/// Said on standard error, for a session that then has to watch the pull request itself.
const NOT_TYPED: &str =
    "deployment wait: the board cannot type into this session, so watch the pull request yourself";

/// Runs one verb for session `sid`. Only `add`, `show`, `list` and `find` print anything on
/// standard output.
///
/// # Errors
///
/// Fails for a word that is no state, before anything is asked of the server, and with the
/// server's error when it rejects the request. `find` has an exit status of its own for a
/// refusal and for a server that does not answer.
pub fn run(ctx: &Context, sid: &str, verb: Verb) -> Result<ExitCode, Failure> {
    match verb {
        Verb::Hub {
            notes, lines, none, ..
        } => declare_hub(ctx, sid, !none, notes, lines)?,
        Verb::Add { url, title, .. } => add(ctx, sid, &json!({"url": url, "title": title}))?,
        Verb::State {
            id,
            state,
            note,
            question,
            ..
        } => {
            let state = word::<RowState>(&state)?;
            let body = json!({"state": state.as_str(), "note": note, "question": question});
            write(ctx, sid, &format!("{id}/state"), &body)?;
        }
        Verb::Hold { id, before, .. } => {
            write(ctx, sid, &format!("{id}/hold"), &json!({"before": before}))?;
        }
        Verb::Show { id, .. } => {
            let reply = get(ctx, &format!("sessions/{sid}/deployments/{id}"))?;
            print!("{}", read::<Shown>(&reply)?.text);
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
        Verb::Wait { url, point, .. } => {
            // `clap` leaves the point out only with `--none`.
            let body = match point {
                Some(point) => json!({"url": url, "for": point}),
                None => json!({"url": url, "none": true}),
            };
            wait(ctx, sid, &body)?;
        }
        Verb::Find { urls, .. } => find(ctx, sid, &urls)?,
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
    post(ctx, sid, &route, body)
}

fn wait(ctx: &Context, sid: &str, body: &Value) -> Result<(), Failure> {
    let reply = post(ctx, sid, &format!("sessions/{sid}/deployment-waits"), body)?;
    let answer = read::<Waiting>(&reply)?;
    if answer.waiting && !answer.typed {
        eprintln!("{NOT_TYPED}");
    }
    Ok(())
}

/// Posts `body` to `route`, keeps the session alive and returns the server's answer.
fn post(ctx: &Context, sid: &str, route: &str, body: &Value) -> Result<String, Failure> {
    let reply = Client::of_session(ctx)
        .request("POST", route, Some(&body.to_string()))
        .map_err(|error| server_failure(&error))?;
    current_session::keep_alive(ctx, sid);
    Ok(reply)
}

/// Fails when lines were asked for and the answer does not say that they were taken, as that of a
/// server older than the command, which passes over what it does not know.
fn declare_hub(
    ctx: &Context,
    sid: &str,
    declared: bool,
    notes: bool,
    lines: bool,
) -> Result<(), Failure> {
    let body = json!({"declared": declared, "notes": notes, "lines": lines});
    let reply = write(ctx, sid, "hub", &body)?;
    if lines && read::<Declaration>(&reply)?.lines != Some(true) {
        return Err(Failure::new(OLDER_SERVER));
    }
    Ok(())
}

/// Prints the id on standard output alone, which scripts read; that the deployment is under way
/// already is said on standard error.
fn add(ctx: &Context, sid: &str, body: &Value) -> Result<(), Failure> {
    let reply = write(ctx, sid, "", body)?;
    let added = read::<Added>(&reply)?;
    println!("{}", added.id);
    if added.under_way {
        eprintln!(
            "deployment add: {} is under way already, in the state {}; nothing was changed",
            added.id, added.state
        );
    }
    Ok(())
}

fn get(ctx: &Context, route: &str) -> Result<String, Failure> {
    Client::of_session(ctx)
        .request("GET", route, None)
        .map_err(|error| server_failure(&error))
}

fn list(ctx: &Context, sid: &str, all: bool) -> Result<(), Failure> {
    let reply = get(ctx, &format!("sessions/{sid}/deployments"))?;
    for row in read::<Rows>(&reply)?.rows {
        if all || !row.finished {
            println!("{}", line(&row));
        }
    }
    Ok(())
}

/// Prints the server's answer. It starts no server: one that was not running knows of no hub.
fn find(ctx: &Context, sid: &str, urls: &[String]) -> Result<(), Failure> {
    let pulls: String = form_urlencoded::byte_serialize(urls.join(" ").as_bytes()).collect();
    let reply = Client::of_session(ctx)
        .get_without_starting(
            &format!("sessions/{sid}/pull-deployments?pulls={pulls}"),
            FIND_TIMEOUT,
        )
        .map_err(|error| find_failure(&error))?;
    println!("{reply}");
    Ok(())
}

fn find_failure(error: &RequestError) -> Failure {
    match error {
        RequestError::Rejected {
            status: 401 | 403,
            message,
        } => Failure::with_code(message.clone(), REFUSED),
        RequestError::NoServer(_) | RequestError::NoAnswer(_) => {
            Failure::with_code(error.to_string(), NO_SERVER)
        }
        RequestError::Rejected { .. } => server_failure(error),
    }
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
