//! The `waiting` command: the waiting summary of the board server, as words or as the one document
//! the bar widget reads. It only reads, and it never starts the server's service.

use std::process::ExitCode;
use std::time::Duration;

use board_core::uri_component;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::client::{Client, RequestError};
use crate::commands::Failure;
use crate::commands::running_server::printable;
use crate::context::Context;

/// For the whole request: the bar widget asks again and again.
const TIMEOUT: Duration = Duration::from_secs(2);
const UNREACHABLE_CODE: u8 = 3;
const OLDER_BOARD_CODE: u8 = 4;

/// What is read of the answer of `GET /api/waiting`. The document passes on the whole of it.
#[derive(Deserialize)]
struct Summary {
    total: u64,
    groups: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    sessions: Vec<Session>,
}

#[derive(Deserialize)]
struct Session {
    title: String,
    state: String,
    count: u64,
    #[serde(default)]
    silenced: bool,
}

/// The answer, both as it is read and as it came.
struct Answer {
    summary: Summary,
    fields: Map<String, Value>,
}

/// Why there is no summary.
#[derive(Debug, Clone, Copy)]
enum Missing {
    Unreachable(&'static str),
    OlderBoard,
}

const NOTHING_LISTENING: Missing = Missing::Unreachable("nothing is listening");
const NO_ANSWER_IN_TIME: Missing = Missing::Unreachable("no answer in time");
const REFUSED: Missing = Missing::Unreachable("the board refused the request");
const ANSWERED_WITH_AN_ERROR: Missing = Missing::Unreachable("the board answered with an error");
const UNREADABLE: Missing = Missing::Unreachable("the answer could not be read");
const ADDRESS_UNKNOWN: Missing = Missing::Unreachable("the board's address is not known");

impl Missing {
    fn of(error: &RequestError) -> Self {
        if error.is_unknown_route() {
            return Self::OlderBoard;
        }
        match error {
            RequestError::NoServer(_) => NOTHING_LISTENING,
            RequestError::Rejected {
                status: 401 | 403, ..
            } => REFUSED,
            RequestError::Rejected { .. } => ANSWERED_WITH_AN_ERROR,
            RequestError::NoAnswer(failure) if failure.nothing_listened() => NOTHING_LISTENING,
            RequestError::NoAnswer(failure) if failure.timed_out() => NO_ANSWER_IN_TIME,
            RequestError::NoAnswer(_) => UNREADABLE,
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::Unreachable(_) => UNREACHABLE_CODE,
            Self::OlderBoard => OLDER_BOARD_CODE,
        }
    }

    fn sentence(self) -> String {
        match self {
            Self::Unreachable(reason) => format!("The board cannot be reached: {reason}."),
            Self::OlderBoard => "The board is older than this command: restart it.".to_owned(),
        }
    }
}

/// Prints the waiting summary, as one document with `json`.
///
/// # Errors
///
/// Fails only without `json`, when the environment does not say where the board is. A board that
/// gives no summary is no error here: it is printed, and told by the exit status.
pub fn run(json: bool) -> Result<ExitCode, Failure> {
    let ctx = match Context::from_env() {
        Ok(ctx) => ctx,
        Err(_) if json => {
            println!("{}", Value::Object(document(None, Err(ADDRESS_UNKNOWN))));
            return Ok(ExitCode::from(ADDRESS_UNKNOWN.code()));
        }
        Err(error) => return Err(Failure::new(error.to_string())),
    };
    let board_url = format!("http://127.0.0.1:{}/", ctx.endpoint.port);
    let read = read(&Client::of_owner(&ctx));
    let code = read.as_ref().map_or_else(
        |missing| ExitCode::from(missing.code()),
        |_| ExitCode::SUCCESS,
    );
    if json {
        println!("{}", Value::Object(document(Some(&board_url), read)));
        return Ok(code);
    }
    match read {
        Ok(answer) => {
            for line in lines(&answer.summary) {
                println!("{line}");
            }
        }
        Err(missing) => eprintln!("{}", missing.sentence()),
    }
    Ok(code)
}

fn read(client: &Client) -> Result<Answer, Missing> {
    let body = client
        .get_without_starting("waiting", TIMEOUT)
        .map_err(|error| Missing::of(&error))?;
    let fields: Map<String, Value> = serde_json::from_str(&body).map_err(|_| UNREADABLE)?;
    let summary = serde_json::from_value(Value::Object(fields.clone())).map_err(|_| UNREADABLE)?;
    Ok(Answer { summary, fields })
}

/// The document, in which what the command says stands whatever the answer holds.
fn document(board_url: Option<&str>, read: Result<Answer, Missing>) -> Map<String, Value> {
    let state = match &read {
        Ok(_) => "ok",
        Err(Missing::Unreachable(_)) => "unreachable",
        Err(Missing::OlderBoard) => "older board",
    };
    let mut document = Map::new();
    document.insert("state".to_owned(), state.into());
    if let Some(board_url) = board_url {
        document.insert("boardUrl".to_owned(), board_url.into());
    }
    document.insert("widgetVersion".to_owned(), board_noctalia::VERSION.into());
    match read {
        Ok(answer) => {
            for (name, mut value) in answer.fields {
                if name == "groups"
                    && let Some(board_url) = board_url
                {
                    add_urls(&mut value, board_url);
                }
                document.entry(name).or_insert(value);
            }
        }
        Err(Missing::Unreachable(reason)) => {
            document.insert("reason".to_owned(), reason.into());
        }
        Err(Missing::OlderBoard) => {}
    }
    document
}

/// Gives each session of `groups` the address of its tab on the page.
fn add_urls(groups: &mut Value, board_url: &str) {
    let sessions = groups
        .as_array_mut()
        .into_iter()
        .flatten()
        .filter_map(|group| group.get_mut("sessions")?.as_array_mut())
        .flatten()
        .filter_map(Value::as_object_mut);
    for session in sessions {
        let Some(id) = session.get("id").and_then(Value::as_str) else {
            continue;
        };
        let url = format!("{board_url}#{}", uri_component::encode(id));
        session.insert("url".to_owned(), url.into());
    }
}

fn lines(summary: &Summary) -> Vec<String> {
    let first = match summary.total {
        0 => "Nothing waits for you.".to_owned(),
        total => format!("{total} waiting for you"),
    };
    let sessions = summary
        .groups
        .iter()
        .flat_map(|group| &group.sessions)
        .filter(|session| session.count > 0)
        .map(|session| {
            let silenced = if session.silenced { " (silenced)" } else { "" };
            format!(
                "  {}  {}: {}{silenced}",
                session.count,
                printable(&session.title),
                printable(&session.state),
            )
        });
    std::iter::once(first).chain(sessions).collect()
}
