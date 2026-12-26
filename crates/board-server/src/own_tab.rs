//! Whether a session key is of the session whose tab a request names: the key's session host has
//! to be the one that the tab's board is linked to.

use std::sync::Arc;

use axum::http::StatusCode;
use board_core::store::Store;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use tokio::task::JoinError;

use crate::caller::Credential;
use crate::error::Error;
use crate::routes::Id;
use crate::session_keys::Resolution;
use crate::state::AppState;

const DEAD_KEY: &str = "this session key is of no session that runs";
const ANOTHERS_TAB: &str = "this is for the session of this tab alone";
const NOT_CHECKED: &str = "the board could not check this session's key just now";

/// Lets a request for the tab `sid` through only with the session key of that tab. Whatever cannot
/// be checked is refused.
pub(crate) async fn admit(
    app: &Arc<AppState>,
    sid: Option<&Id>,
    credential: Credential,
) -> Result<(), Error> {
    let (Some(sid), Credential::SessionKey(digest)) = (sid, credential) else {
        return Err(Error::forbidden(ANOTHERS_TAB));
    };
    let unchecked = || Error::rejected(StatusCode::SERVICE_UNAVAILABLE, NOT_CHECKED);
    let sockets = app.config.control_sockets.clone().ok_or_else(unchecked)?;
    let resolution = app
        .session_keys
        .resolve(&SocketDirectory::new(sockets), digest)
        .await;
    match resolution {
        Ok(Resolution::Host(host)) => {
            if is_tab_of(app, sid.clone(), host).await? {
                Ok(())
            } else {
                Err(Error::forbidden(ANOTHERS_TAB))
            }
        }
        Ok(Resolution::Dead) => Err(Error::forbidden(DEAD_KEY)),
        Ok(Resolution::Unanswered(_)) | Err(_) => Err(unchecked()),
    }
}

/// Whether the board of `sid` is linked to the session host `host`. It is read without the board
/// lock, as a board file is replaced whole.
pub(crate) async fn is_tab_of(
    app: &Arc<AppState>,
    sid: Id,
    host: SessionName,
) -> Result<bool, JoinError> {
    let store = Store::new(&app.config.state_dir);
    tokio::task::spawn_blocking(move || {
        store
            .load(sid.as_str())
            .ok()
            .and_then(|board| board.link())
            .is_some_and(|link| link.name == host.as_str())
    })
    .await
}
