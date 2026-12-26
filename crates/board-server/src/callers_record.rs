//! Who called which route with which credential since the server started, and which of those
//! requests the table of kinds would refuse once it is enforced. It is kept in memory only, and it
//! gates nothing.
//!
//! A row is made of a route's pattern and of values from fixed sets, so nothing a sender writes
//! can add a row or be kept in one.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::http::header::{ORIGIN, USER_AGENT};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method};
use board_core::store::Store;
use board_core::time::format_seconds;
use board_session_host::secret::SecretDigest;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use jiff::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::assets;
use crate::caller::{Caller, Credential};
use crate::caller_kinds::{CallerKind, Fixed, Row, Terminal};
use crate::routes::{Id, Route, starting_terminal, terminal_session};
use crate::session_keys::Resolution;
use crate::state::AppState;
use crate::terminal::sent_ticket;

/// Stands for everything the board does not serve, whatever its method and path.
const NO_ROUTE: &str = "no route";

/// The credential a request came with, as the record tells them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
enum Shown {
    #[serde(rename = "session key")]
    SessionKey,
    #[serde(rename = "dead session key")]
    DeadSessionKey,
    #[serde(rename = "device token")]
    DeviceToken,
    #[serde(rename = "wrong device token")]
    WrongDeviceToken,
    #[serde(rename = "terminal ticket")]
    TerminalTicket,
    #[serde(rename = "wrong terminal ticket")]
    WrongTerminalTicket,
    #[serde(rename = "owner's channel")]
    OwnersChannel,
    #[serde(rename = "unrecognised credential")]
    Unrecognised,
    #[serde(rename = "nothing")]
    Nothing,
}

/// The kind of program that sent a request, as far as its headers tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
enum Program {
    #[serde(rename = "command line")]
    CommandLine,
    #[serde(rename = "page")]
    Page,
    #[serde(rename = "userscript")]
    Userscript,
    #[serde(rename = "other")]
    Other,
}

impl Program {
    /// A browser says with its fetch metadata where a request comes from. A userscript's request
    /// is made by its manager, so it neither comes from the board's own page nor is a navigation.
    fn of(headers: &HeaderMap) -> Self {
        let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        // What the command line's HTTP client calls itself.
        if text(USER_AGENT.as_str()).is_some_and(|agent| agent.starts_with("ureq/")) {
            return Self::CommandLine;
        }
        // The userscript runs on GitHub, and a manager may send its own origin or that one.
        if text(ORIGIN.as_str()).is_some_and(|origin| {
            origin == "https://github.com"
                || origin
                    .split_once("://")
                    .is_some_and(|(scheme, _)| scheme.ends_with("-extension"))
        }) {
            return Self::Userscript;
        }
        match text("sec-fetch-site") {
            Some("same-origin") => Self::Page,
            Some(_) if text("sec-fetch-mode") == Some("navigate") => Self::Page,
            Some(_) => Self::Userscript,
            None => Self::Other,
        }
    }
}

/// Whether the table would refuse a request once it is enforced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
enum Refused {
    #[serde(rename = "yes")]
    Yes,
    /// A session may write its own tab only.
    #[serde(rename = "yes, another's tab")]
    AnothersTab,
    #[serde(rename = "no")]
    No,
}

/// What a request is for.
struct Target {
    pattern: &'static str,
    /// `None` for what the board does not serve.
    row: Option<Row>,
    /// The session whose tab a session reaches by this request.
    tab: Option<Id>,
    is_the_record: bool,
}

impl Target {
    /// What `method` and `path` ask for, looked up in the order in which the pipeline serves.
    fn of(method: &Method, path: &str) -> Self {
        let served = |pattern, row| Self {
            pattern,
            row: Some(row),
            tab: None,
            is_the_record: false,
        };
        let terminal = if terminal_session(method, path).is_some() {
            Some(Terminal::OfSession)
        } else {
            starting_terminal(method, path).map(|_| Terminal::OfStartingSession)
        };
        if let Some(terminal) = terminal {
            return served(terminal.pattern(), terminal.row());
        }
        if method == Method::GET {
            let fixed = Fixed::at(path);
            if fixed != Fixed::PageFile || assets::has_file(path) {
                return served(fixed.pattern(), fixed.row());
            }
        }
        Route::parse(method, path).map_or(
            Self {
                pattern: NO_ROUTE,
                row: None,
                tab: None,
                is_the_record: false,
            },
            |route| Self {
                pattern: route.pattern(),
                row: Some(route.row()),
                tab: route.tab().cloned(),
                is_the_record: route == Route::Callers,
            },
        )
    }

    /// Whether the table would refuse a request that shows `shown` and is of `kind`. Whose tab it
    /// reaches is not looked at here.
    fn refuses(&self, shown: Shown, kind: Option<CallerKind>) -> bool {
        match shown {
            // Whatever the request is for, as these are refused already.
            Shown::WrongDeviceToken | Shown::WrongTerminalTicket => true,
            Shown::DeadSessionKey => self.row.is_some_and(|row| !row.is_open()),
            _ => self.row.is_some_and(|row| !row.admits_kind(kind)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    route: &'static str,
    shown: Shown,
    program: Program,
    refused: Refused,
}

#[derive(Debug)]
struct Tally {
    /// The kinds the route is for.
    kinds: &'static [CallerKind],
    count: u64,
    last: Timestamp,
}

/// The counts since the server started.
#[derive(Debug)]
pub(crate) struct CallersRecord {
    since: Timestamp,
    rows: Mutex<BTreeMap<Key, Tally>>,
    /// Held while session hosts are asked, so that a flood of unknown keys asks them for one at a
    /// time.
    asking: tokio::sync::Mutex<()>,
}

impl Default for CallersRecord {
    fn default() -> Self {
        Self {
            since: Timestamp::now(),
            rows: Mutex::default(),
            asking: tokio::sync::Mutex::default(),
        }
    }
}

impl CallersRecord {
    /// The record as `GET /api/callers` answers it.
    pub fn report(&self) -> Value {
        let rows: Vec<Value> = self
            .rows()
            .iter()
            .map(|(key, tally)| {
                json!({
                    "route": key.route,
                    "for": tally.kinds,
                    "credential": key.shown,
                    "program": key.program,
                    "refused": key.refused,
                    "count": tally.count,
                    "last": format_seconds(tally.last),
                })
            })
            .collect();
        json!({"since": format_seconds(self.since), "rows": rows})
    }

    fn add(
        &self,
        target: &Target,
        shown: Shown,
        program: Program,
        refused: Refused,
        at: Timestamp,
    ) {
        // Reading the record is not one of the calls it is about, or it could never be empty.
        if target.is_the_record && refused == Refused::No {
            return;
        }
        let key = Key {
            route: target.pattern,
            shown,
            program,
            refused,
        };
        let mut rows = self.rows();
        let tally = rows.entry(key).or_insert_with(|| Tally {
            kinds: target.row.map(Row::kinds).unwrap_or_default(),
            count: 0,
            last: at,
        });
        tally.count += 1;
        tally.last = tally.last.max(at);
    }

    fn rows(&self) -> MutexGuard<'_, BTreeMap<Key, Tally>> {
        self.rows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Counts a request that passed the `Host` guard, before it is served. It cannot fail the request
/// or hold it up: what has to wait for a session host is counted apart from the request. Must be
/// called on a Tokio runtime.
pub(crate) fn count(app: &Arc<AppState>, parts: &Parts) {
    let at = Timestamp::now();
    let target = Target::of(&parts.method, parts.uri.path());
    let program = Program::of(&parts.headers);
    let credential = Credential::of(&parts.headers);
    if let (Credential::SessionKey(digest), Some(sockets)) =
        (credential, &app.config.control_sockets)
    {
        let directory = SocketDirectory::new(sockets.clone());
        let app = Arc::clone(app);
        tokio::spawn(async move {
            count_session_key(&app, &directory, digest, target, program, at).await;
        });
        return;
    }

    let caller = Caller::of(parts, app.config.port);
    let mut shown = match credential {
        // Without a control socket directory no key can be told dead.
        Credential::SessionKey(_) => Shown::SessionKey,
        Credential::DeviceToken(token) if app.paired_devices.is_paired(&token) => {
            Shown::DeviceToken
        }
        Credential::DeviceToken(_) => Shown::WrongDeviceToken,
        Credential::NotRecognised | Credential::None if caller.is_on_owners_channel() => {
            Shown::OwnersChannel
        }
        Credential::NotRecognised => Shown::Unrecognised,
        Credential::None => Shown::Nothing,
    };
    let mut kind = CallerKind::shown_by(&caller, credential);
    // A header goes before a ticket, unless the ticket is all the request has or goes with its
    // device token.
    if target.row.is_some_and(Row::takes_ticket)
        && !matches!(shown, Shown::SessionKey | Shown::WrongDeviceToken)
        && let Some(ticket) = sent_ticket(parts.uri.query())
    {
        let token = match &credential {
            Credential::DeviceToken(token) => Some(token),
            _ => None,
        };
        if app
            .paired_devices
            .ticket_stands(&ticket, parts.uri.path(), token)
        {
            shown = Shown::TerminalTicket;
            kind = Some(CallerKind::Device);
        } else {
            shown = Shown::WrongTerminalTicket;
        }
    }
    let refused = if target.refuses(shown, kind) {
        Refused::Yes
    } else {
        Refused::No
    };
    app.callers.add(&target, shown, program, refused, at);
}

/// Counts a request with a session key, once it is known whose key that is. A key that cannot be
/// told just now counts as that of a live session on its own tab.
async fn count_session_key(
    app: &Arc<AppState>,
    directory: &SocketDirectory,
    digest: SecretDigest,
    target: Target,
    program: Program,
    at: Timestamp,
) {
    let resolution = {
        let _asking = app.callers.asking.lock().await;
        app.session_keys.resolve(directory, digest).await
    };
    let (shown, host) = match resolution {
        Ok(Resolution::Dead) => (Shown::DeadSessionKey, None),
        Ok(Resolution::Host(host)) => (Shown::SessionKey, Some(host)),
        Ok(Resolution::Unanswered(_)) | Err(_) => (Shown::SessionKey, None),
    };
    let mut refused = if target.refuses(shown, Some(CallerKind::Session)) {
        Refused::Yes
    } else {
        Refused::No
    };
    if refused == Refused::No
        && let (Some(host), Some(sid)) = (host, target.tab.clone())
        && !is_tab_of(app, sid, host).await
    {
        refused = Refused::AnothersTab;
    }
    app.callers.add(&target, shown, program, refused, at);
}

/// Whether the board of `sid` is linked to the session host `host`. It is read without the board
/// lock, as a board file is replaced whole.
async fn is_tab_of(app: &Arc<AppState>, sid: Id, host: SessionName) -> bool {
    let store = Store::new(&app.config.state_dir);
    tokio::task::spawn_blocking(move || {
        store
            .load(sid.as_str())
            .ok()
            .and_then(|board| board.link())
            .is_some_and(|link| link.name == host.as_str())
    })
    .await
    // A read that did not finish says nothing against the session.
    .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderName, HeaderValue};

    use super::*;

    fn program(headers: &[(&'static str, &'static str)]) -> Program {
        let headers = headers
            .iter()
            .map(|&(name, value)| (
                    name.parse::<HeaderName>().unwrap(),
                    HeaderValue::from_static(value),
                ))
            .collect();
        Program::of(&headers)
    }

    #[test]
    fn the_kind_of_program_is_told_by_its_headers() {
        for (headers, expected) in [
            (&[("user-agent", "ureq/3.0.0")][..], Program::CommandLine),
            (&[("sec-fetch-site", "same-origin")], Program::Page),
            (
                &[("sec-fetch-site", "none"), ("sec-fetch-mode", "navigate")],
                Program::Page,
            ),
            (
                &[("sec-fetch-site", "none"), ("sec-fetch-mode", "cors")],
                Program::Userscript,
            ),
            (
                &[("sec-fetch-site", "cross-site"), ("sec-fetch-mode", "cors")],
                Program::Userscript,
            ),
            (&[("origin", "https://github.com")], Program::Userscript),
            (
                &[("origin", "moz-extension://made-up")],
                Program::Userscript,
            ),
            (&[("user-agent", "curl/8.0.0")], Program::Other),
            (&[], Program::Other),
        ] {
            assert_eq!(program(headers), expected, "{headers:?}");
        }
    }
}
