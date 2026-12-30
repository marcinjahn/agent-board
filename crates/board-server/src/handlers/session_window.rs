//! Opening a terminal window on the computer for a session that runs, whether it was started with a
//! window or without one.

use std::net::IpAddr;
use std::sync::Arc;

use axum::http::StatusCode;
use board_core::board::Fields;
use board_session_host::socket_dir::SessionName;
use serde_json::{Value, json};

use crate::controllable::{self, ControllableSession, Refusal};
use crate::error::Error;
use crate::handlers::start::{EventFields, record};
use crate::pipeline::remote_text;
use crate::routes::Id;
use crate::start::{self, WindowOutcome};
use crate::state::AppState;

const OPENED: &str = "session_window_opened";

const NOT_LAUNCHED: &str =
    "this session was not started with the launcher, so no window can be opened for it";

/// Opens a window that attaches to the session, unless one the board opened is still open, and
/// answers what it did once the window is there. Whatever fails, the session runs on as it did.
pub(crate) async fn open(
    app: Arc<AppState>,
    sid: Id,
    body: &Fields,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    if !body.is_empty() {
        return Err(Error::bad_request("the request takes no body"));
    }
    // Before the lock of starts, so that a refusal does not wait for a start that is under way.
    resolve(&app, &sid).await?;
    // In a task of its own, as a client that leaves drops this future.
    let outcome = tokio::spawn(open_and_record(app, sid, remote)).await??;
    Ok(json!({"window": outcome}))
}

/// Opens the window under the lock of starts, as both move the focus, and records one that was
/// opened.
async fn open_and_record(
    app: Arc<AppState>,
    sid: Id,
    remote: Option<IpAddr>,
) -> Result<WindowOutcome, Error> {
    let _start = app.starts.lock().await;
    // Looked up again, as the session may have ended while the lock was waited for.
    let session = resolve(&app, &sid).await?;
    session.info().await?;
    let name = session.name().clone();
    let (worker, attached) = (Arc::clone(&app), name.clone());
    let outcome = tokio::task::spawn_blocking(move || start::open_window(&worker, &attached))
        .await?
        .map_err(|failure| {
            tracing::warn!("cannot open a window for session {sid}: {failure}");
            Error::rejected(StatusCode::SERVICE_UNAVAILABLE, failure.to_string())
        })?;
    if outcome.opened_one() {
        record(&app, OPENED, event_fields(&sid, &name, remote)).await;
    }
    Ok(outcome)
}

async fn resolve(app: &Arc<AppState>, sid: &Id) -> Result<ControllableSession, Error> {
    controllable::resolve(app, sid)
        .await
        .map_err(|refusal| match refusal {
            // Without a control-socket directory nothing is known of how the session was started.
            Refusal::NotControllable if app.config.control_sockets.is_some() => {
                Error::conflict(NOT_LAUNCHED)
            }
            refusal => refusal.into(),
        })
}

/// The fields in the order the event log writes them.
fn event_fields(sid: &Id, name: &SessionName, remote: Option<IpAddr>) -> EventFields {
    let mut fields: EventFields = vec![
        ("session", sid.as_str().into()),
        ("name", name.as_str().into()),
    ];
    fields.extend(remote.map(|remote| ("remote", remote_text(remote).into())));
    fields
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use super::*;
    use crate::handlers::new_board;
    use crate::start::StartTimings;
    use crate::starting_fixture::{Fixture, app_name};

    fn id() -> Id {
        Id::parse("s").unwrap()
    }

    async fn refusal(fixture: &Fixture, body: Value) -> (StatusCode, String) {
        let Value::Object(body) = body else {
            panic!("a request is an object")
        };
        open(Arc::clone(&fixture.app), id(), &body, None)
            .await
            .unwrap_err()
            .reply()
            .unwrap()
    }

    #[tokio::test]
    async fn a_request_with_any_member_is_refused() {
        let fixture = Fixture::new();

        assert_eq!(
            refusal(&fixture, json!({"window": true})).await,
            (
                StatusCode::BAD_REQUEST,
                "the request takes no body".to_owned()
            )
        );
    }

    #[tokio::test]
    async fn an_unknown_session_is_not_found() {
        let (status, _) = refusal(&Fixture::new(), json!({})).await;

        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_session_without_a_link_was_not_started_with_the_launcher() {
        let fixture = Fixture::new();
        let board = new_board();
        fixture.app.lock().store().save("s", &board).unwrap();
        let _lifeline = fixture.hold_lifeline("s");

        assert_eq!(
            refusal(&fixture, json!({})).await,
            (StatusCode::CONFLICT, NOT_LAUNCHED.to_owned())
        );
    }

    #[tokio::test]
    async fn a_server_without_control_sockets_does_not_blame_the_launcher() {
        let fixture = Fixture::configured(StartTimings::default(), |config| {
            config.control_sockets = None;
        });
        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");

        assert_eq!(
            refusal(&fixture, json!({})).await,
            (
                StatusCode::CONFLICT,
                "this session is not controllable".to_owned()
            )
        );
    }

    #[tokio::test]
    async fn an_ended_session_gets_no_window() {
        let ended = (StatusCode::CONFLICT, "this session has ended".to_owned());
        let fixture = Fixture::new();
        fixture.link_board_to_app("s");

        assert_eq!(refusal(&fixture, json!({})).await, ended);

        // Its session host is gone, though its lifeline is still held.
        let _lifeline = fixture.hold_lifeline("s");
        assert_eq!(refusal(&fixture, json!({})).await, ended);
    }

    #[tokio::test]
    async fn what_a_window_needs_is_checked_for_a_session_that_runs() {
        let fixture = Fixture::new();
        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");
        let host = fixture.serve_app();

        assert_eq!(
            refusal(&fixture, json!({})).await,
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "the board server does not know where its launcher is".to_owned()
            )
        );
        host.abort();
    }

    #[test]
    fn the_event_names_the_session_its_session_host_and_the_caller() {
        let remote = Some(IpAddr::V6(Ipv6Addr::LOCALHOST));

        assert_eq!(
            event_fields(&id(), &app_name(), remote),
            [
                ("session", json!("s")),
                ("name", json!("app")),
                ("remote", json!("::1")),
            ]
        );
        assert_eq!(event_fields(&id(), &app_name(), None).len(), 2);
    }
}
