//! The handshake of a page's terminal WebSocket: who may open it, for which session, and the
//! hand-over to the relay.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::header::ORIGIN;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use board_session_host::protocol::Role;

use super::relay::{Target, relay};
use crate::controllable::{self, ControllableSession};
use crate::error::Error;
use crate::pipeline::check_host;
use crate::routes::Id;
use crate::state::AppState;

/// The largest message the page may send.
const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// Answers `GET /api/sessions/<sid>/terminal`: the upgrade to a WebSocket that relays the
/// session's terminal, or the reply that refuses it. The checks run in this order: the `Host`
/// guard, the `Origin` header, the WebSocket upgrade, the session, the session host.
pub(crate) async fn open(
    app: &Arc<AppState>,
    parts: &mut Parts,
    sid: &Id,
) -> Result<Response, Error> {
    check_host(&parts.headers, &app.config)?;
    check_origin(parts, app)?;
    let upgrade = WebSocketUpgrade::from_request_parts(parts, &())
        .await
        .map_err(|_| Error::bad_request("expected a WebSocket upgrade"))?;
    let session = controllable::resolve(app, sid).await?;
    let host = session.connect(Role::Server).await?;
    let remote = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(address)| address.ip());
    // Counted already now, not once the upgrade is done, so that a shutdown in between still
    // waits for the relay.
    let tracked = app.page_relays.token();
    let app = Arc::clone(app);
    Ok(upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            relay(app, socket, target(&session), host, remote).await;
            drop(tracked);
        }))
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

fn target(session: &ControllableSession) -> Target {
    Target {
        session: session.sid().to_string(),
        name: session.name().clone(),
        directory: session.directory().clone(),
    }
}
