//! Listing and removing what the board keeps for sessions that are gone, for callers on this
//! machine only.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use board_core::board::Fields;
use board_core::config::Config;
use serde::Deserialize;
use serde_json::Value;

use crate::caller::Caller;
use crate::cleanup::{
    self, CleanupRequest, Criteria, Directories, Extent, Listing, RemovalReport, Selection,
    SessionHosts,
};
use crate::error::Error;
use crate::state::{AppState, Locked};

/// Lists what can go, or removes those of it that the request names. The session hosts are asked
/// before the board lock is taken; everything else, the selection included, is done under it.
pub(crate) async fn post(
    app: Arc<AppState>,
    input: Fields,
    caller: Caller,
) -> Result<Value, Error> {
    if !caller.is_this_machine() {
        return Err(Error::forbidden("cleanup is answered only on this machine"));
    }
    let request = read(input)?;
    let (opening, state_dir) = (Arc::clone(&app), request.state_dir.clone());
    let directories =
        tokio::task::spawn_blocking(move || own_directories(&opening.config, &state_dir)).await??;
    let asked = cleanup::ask_session_hosts(&directories).await;
    app.with_lock(move |locked| clean_up(locked, &directories, asked, request))
        .await
}

fn read(input: Fields) -> Result<CleanupRequest, Error> {
    let request = CleanupRequest::deserialize(Value::Object(input))
        .map_err(|error| Error::bad_request(format!("not a cleanup request: {error}")))?;
    if !request.state_dir.is_absolute() {
        return Err(Error::bad_request("stateDir must be an absolute path"));
    }
    Ok(request)
}

/// The directories of this server, for a caller that means the same state directory. What the
/// caller named is only compared, so that nothing is ever read or removed because of it.
fn own_directories(config: &Config, meant: &Path) -> Result<Directories, Error> {
    let directories = Directories::open(&config.state_dir, config.control_sockets.as_deref())?;
    if fs::canonicalize(meant).is_ok_and(|meant| meant == directories.state()) {
        Ok(directories)
    } else {
        Err(Error::conflict(format!(
            "the board server has another state directory: {}",
            directories.state().display()
        )))
    }
}

fn clean_up(
    locked: &Locked<'_>,
    directories: &Directories,
    asked: SessionHosts,
    request: CleanupRequest,
) -> Result<Value, Error> {
    let present = cleanup::gather(directories, asked, locked.app().starting.names());
    let criteria = Criteria {
        older_than: Duration::from_secs(request.older_than_seconds),
        now: SystemTime::now(),
        extent: Extent::Everything,
    };
    let selection = cleanup::select(directories, &criteria, &present)?;
    let reply = match request.remove {
        None => serde_json::to_value(Listing::from(&selection))?,
        Some(ids) => serde_json::to_value(remove(
            locked,
            directories,
            &selection,
            &ids.into_iter().collect(),
        ))?,
    };
    Ok(reply)
}

fn remove(
    locked: &Locked<'_>,
    directories: &Directories,
    selection: &Selection,
    ids: &BTreeSet<String>,
) -> RemovalReport {
    let outcome = cleanup::remove(
        directories,
        selection,
        ids,
        |name| locked.app().starting.is_remembered(name),
        |sid| {
            locked.session_deleted(sid);
            tracing::info!("cleaned up session {sid}");
        },
    );
    for failed in &outcome.failed {
        tracing::warn!("cannot clean up {}: {}", failed.id, failed.error);
    }
    RemovalReport::from(&outcome)
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::net::{Ipv4Addr, SocketAddr};

    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use axum::http::header::HOST;
    use serde_json::json;

    use super::*;
    use crate::cleanup::test_support::assert_is_temporary;
    use crate::starting_fixture::Fixture;

    #[tokio::test]
    async fn a_session_linked_to_a_remembered_start_stays() {
        let fixture = Fixture::new();
        let state = fixture.app.config.state_dir.clone();
        assert_is_temporary(&state);
        assert_is_temporary(fixture.sockets.path());
        fixture.link_board_to_app("s");
        let board = state.join("boards/s.json");
        File::options()
            .write(true)
            .open(&board)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_hours(24))
            .unwrap();
        let port = fixture.app.config.port;
        let (parts, ()) = Request::builder()
            .header(HOST, format!("127.0.0.1:{port}"))
            .extension(ConnectInfo(SocketAddr::from((Ipv4Addr::LOCALHOST, 47434))))
            .body(())
            .unwrap()
            .into_parts();
        let caller = Caller::of(&parts, port);
        let ask = |remove: bool| {
            let mut request = json!({"stateDir": state, "olderThanSeconds": 0});
            if remove {
                request["remove"] = json!(["session/s"]);
            }
            post(
                Arc::clone(&fixture.app),
                request.as_object().unwrap().clone(),
                caller.clone(),
            )
        };
        assert_eq!(ask(false).await.unwrap()["entries"][0]["id"], "session/s");

        fixture.remember_app();

        assert_eq!(ask(false).await.unwrap()["entries"], json!([]));
        assert_eq!(ask(true).await.unwrap()["removed"], json!([]));
        assert!(board.exists());
    }
}
