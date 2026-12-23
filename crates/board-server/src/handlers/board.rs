use std::sync::Arc;
use std::time::Instant;

use board_session_host::socket_dir::SocketDirectory;
use serde_json::{Value, json};

use crate::error::Error;
use crate::handlers::initiative::named_directories;
use crate::images;
use crate::starting::Answering;
use crate::state::{AppState, Locked};

/// Every session, the boards that cannot be read or shown, and the starting sessions. The session
/// hosts of the remembered starts are asked, and the initiatives the sessions name looked at,
/// without the board lock.
pub(crate) async fn get(app: Arc<AppState>) -> Result<Value, Error> {
    let answering = match app.config.control_sockets.clone() {
        Some(path) => app.starting.ask(&SocketDirectory::new(path)).await,
        None => Answering::default(),
    };
    let looks = app
        .with_lock(|locked| {
            let named = named_directories(locked)?;
            Ok(locked.app().initiatives.refresh(&named, Instant::now()))
        })
        .await?;
    looks.finished().await;
    app.with_lock(move |locked| payload(locked, &answering))
        .await
}

/// Every session, and apart from them the boards that cannot be read or shown, so that one
/// broken board hides neither the others nor itself, and the starting sessions among
/// `answering`, along with the images the board takes.
fn payload(locked: &mut Locked<'_>, answering: &Answering) -> Result<Value, Error> {
    let mut sessions = Vec::new();
    let mut unreadable = Vec::new();
    for (sid, board) in locked.all_boards()? {
        let reason = match board {
            Ok(board) => match locked.view(&sid, &board) {
                Ok(view) => {
                    locked.forget_unreadable(&sid);
                    sessions.push(Value::Object(view));
                    continue;
                }
                Err(error) => {
                    locked.report_unshowable(&sid, &error);
                    error.to_string()
                }
            },
            Err(unreadable) => unreadable.reason,
        };
        let live = locked.store().is_live(&sid)?;
        unreadable.push(json!({"id": sid, "error": reason, "live": live}));
    }
    let starting = locked.app().starting.listed(answering, |name| {
        locked.linked_session(name).map(|session| session.is_some())
    })?;
    Ok(json!({
        "sessions": sessions,
        "unreadable": unreadable,
        "moved": locked.moves().moved(Instant::now()),
        "starting": starting,
        "images": images::accepted(),
        // Tells the page that it may offer to close a decision: a server without this would take
        // the request for an empty answer.
        "closesDecisions": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::starting_fixture::{Fixture, app_name};

    #[tokio::test]
    async fn with_no_start_remembered_nothing_is_starting() {
        let fixture = Fixture::new();

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(board["starting"], json!([]));
    }

    #[tokio::test]
    async fn a_starting_session_is_listed_with_its_name_location_and_directory() {
        let fixture = Fixture::new();
        fixture.remember_app();
        let host = fixture.serve_app();

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(
            board["starting"],
            json!([{"name": "app", "location": "cage", "directory": "/work/app"}])
        );
        assert_eq!(board["sessions"], json!([]));
        host.abort();
    }

    #[tokio::test]
    async fn a_start_a_live_session_is_linked_to_is_not_starting_and_stays_remembered() {
        let fixture = Fixture::new();
        fixture.remember_app();
        let host = fixture.serve_app();
        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(board["starting"], json!([]));
        assert_eq!(board["sessions"][0]["id"], json!("s"));
        assert!(fixture.app.starting.is_remembered(&app_name()));
        host.abort();
    }

    #[tokio::test]
    async fn a_session_linked_without_a_lifeline_leaves_the_start_starting() {
        let fixture = Fixture::new();
        fixture.remember_app();
        let host = fixture.serve_app();
        fixture.link_board_to_app("s");

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(board["starting"][0]["name"], json!("app"));
        host.abort();
    }

    #[tokio::test]
    async fn a_start_whose_session_host_is_gone_is_forgotten() {
        let fixture = Fixture::new();
        fixture.remember_app();

        let board = get(Arc::clone(&fixture.app)).await.unwrap();

        assert_eq!(board["starting"], json!([]));
        assert!(!fixture.app.starting.is_remembered(&app_name()));
    }
}
