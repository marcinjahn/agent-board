//! The handshake of a page's terminal WebSocket: who may open it, for which session, and the
//! hand-over to the relay.

use std::borrow::Cow;
use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::header::ORIGIN;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use board_session_host::client::{self, ClientError, Connection};
use board_session_host::protocol::Role;
use board_session_host::socket_dir::SessionName;
use tokio_util::sync::CancellationToken;

use super::relay::{Target, relay};
use crate::caller::{Caller, Credential};
use crate::caller_kinds::Terminal;
use crate::controllable::{self, Refusal};
use crate::error::Error;
use crate::pipeline::{check_device_token, check_host, unknown_path};
use crate::routes::Id;
use crate::starting::{self, Standing, StartingSession};
use crate::state::AppState;

/// The largest message the page may send.
const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
/// The query parameter that holds a terminal ticket. A browser lets a page choose no header of a
/// WebSocket.
const TICKET_PARAMETER: &str = "ticket";

/// Answers `GET /api/sessions/<sid>/terminal`: the upgrade to a WebSocket that relays the
/// session's terminal, or the reply that refuses it. The checks run in this order: the `Host`
/// guard, a device token, the `Origin` header, the kind of caller, a terminal ticket, the WebSocket
/// upgrade, the session, the session host. A token and a ticket are checked only if they were sent.
pub(crate) async fn open(
    app: &Arc<AppState>,
    parts: &mut Parts,
    sid: &Id,
) -> Result<Response, Error> {
    let accepted = accept_upgrade(app, parts, Terminal::OfSession).await?;
    let session = controllable::resolve(app, sid).await?;
    let host = session.connect(Role::Server).await?;
    let target = Target {
        session: Some(session.sid().to_string()),
        name: session.name().clone(),
        directory: session.directory().clone(),
        identity: None,
    };
    Ok(hand_over(app, parts, accepted, target, host))
}

/// Answers `GET /api/start/<name>/terminal` as [`open`] answers for a session, with the checks in
/// the same order, for a starting session. Any other name is answered as an unknown path, except
/// that of a session that has registered, which is answered with its `sid`.
pub(crate) async fn open_by_name(
    app: &Arc<AppState>,
    parts: &mut Parts,
    name: &SessionName,
) -> Result<Response, Error> {
    let accepted = accept_upgrade(app, parts, Terminal::OfStartingSession).await?;
    let StartingSession {
        name,
        identity,
        directory,
    } = match starting::resolve(app, name).await? {
        Standing::Starting(session) => session,
        Standing::Registered { sid } => return Err(Error::Registered { sid }),
        Standing::Unknown => return Err(unknown_path(parts)),
    };
    let host = match client::connect(&directory, &name, Role::Server).await {
        Ok(host) => host,
        Err(ClientError::NoSuchSession(_)) => return Err(unknown_path(parts)),
        Err(error) => {
            tracing::warn!("cannot reach the session host of starting session {name}: {error}");
            return Err(Refusal::NotAnswering.into());
        }
    };
    let target = Target {
        session: None,
        name,
        directory,
        identity: Some(identity),
    };
    Ok(hand_over(app, parts, accepted, target, host))
}

/// An upgrade that passed the checks which come before the session is looked at.
struct Accepted {
    upgrade: WebSocketUpgrade,
    /// Cancelled when the terminal has to close.
    closing: CancellationToken,
}

async fn accept_upgrade(
    app: &AppState,
    parts: &mut Parts,
    terminal: Terminal,
) -> Result<Accepted, Error> {
    check_host(&parts.headers, app)?;
    let credential = Credential::of(&parts.headers);
    check_device_token(credential, app)?;
    check_origin(parts, app)?;
    let caller = Caller::of(parts, app.config.port);
    terminal.row().admit(&caller, credential)?;
    let closing = match sent_ticket(parts.uri.query()) {
        Some(ticket) => {
            let shown = match &credential {
                Credential::DeviceToken(token) => Some(token),
                _ => None,
            };
            app.paired_devices
                .spend_ticket(&ticket, parts.uri.path(), shown)?
        }
        None => app.shutdown.clone(),
    };
    let upgrade = WebSocketUpgrade::from_request_parts(parts, &())
        .await
        .map_err(|_| Error::bad_request("expected a WebSocket upgrade"))?;
    Ok(Accepted { upgrade, closing })
}

/// The ticket in the query, or `None` when it has none. An empty one is a ticket too, so that it is
/// refused, and of several the first one counts.
pub(crate) fn sent_ticket(query: Option<&str>) -> Option<Cow<'_, str>> {
    form_urlencoded::parse(query?.as_bytes())
        .find(|(name, _)| name == TICKET_PARAMETER)
        .map(|(_, ticket)| ticket)
}

/// Completes the upgrade and relays the page to `host`, the connection to the session host of
/// `target`.
fn hand_over(
    app: &Arc<AppState>,
    parts: &Parts,
    accepted: Accepted,
    target: Target,
    host: Connection,
) -> Response {
    let remote = Caller::of(parts, app.config.port).address();
    // Counted already now, not once the upgrade is done, so that a shutdown in between still
    // waits for the relay.
    let tracked = app.page_relays.token();
    let app = Arc::clone(app);
    let Accepted { upgrade, closing } = accepted;
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            relay(app, socket, target, host, remote, closing).await;
            drop(tracked);
        })
}

/// A page on another site must not drive the terminal, and a browser sends the `Origin` of the
/// page that opens a WebSocket whatever the host it connects to.
fn check_origin(parts: &Parts, app: &AppState) -> Result<(), Error> {
    let origin = parts.headers.get(ORIGIN).map(HeaderValue::as_bytes);
    if origin.is_some_and(|origin| app.config.listen.accepts_origin(origin, app.config.port)) {
        Ok(())
    } else {
        Err(Error::rejected(
            StatusCode::FORBIDDEN,
            "this page may not open the terminal",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_ticket_is_read_from_the_query() {
        for (query, ticket) in [
            (None, None),
            (Some(""), None),
            (Some("tickets=abt_a"), None),
            (Some("ticket=abt_a"), Some("abt_a")),
            (Some("x=1&ticket=abt%5Fa"), Some("abt_a")),
            (Some("ticket="), Some("")),
            (Some("ticket"), Some("")),
            (Some("ticket=abt_a&ticket=abt_b"), Some("abt_a")),
        ] {
            assert_eq!(sent_ticket(query).as_deref(), ticket, "{query:?}");
        }
    }
}
