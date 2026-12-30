use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use board_core::board::{Board, Fields, Item};
use board_core::config::BOARD_NAME;
use board_core::deploy_queue::DeploysSummary;
use board_core::derived_state::ShownActivity;
use board_core::notices::{Notice, notices, notices_of_deploys};
use board_core::store::ListedBoard;
use board_session_host::socket_dir::SocketDirectory;
use serde_json::{Value, json};

use crate::deploy_facts::DeployFacts;
use crate::error::Error;
use crate::handlers::initiative::named_directories;
use crate::images;
use crate::push::subscriptions::SubscriptionId;
use crate::starting::Answering;
use crate::state::{AppState, Locked};

/// Every session, the boards that cannot be read or shown, and the starting sessions. The session
/// hosts of the remembered starts are asked, and the initiatives the sessions name looked at,
/// without the board lock. A page the user can see names the push subscription of its device in
/// `visibleTo`, and that device is then not sent what the reply shows.
pub(crate) async fn get(app: Arc<AppState>, input: &Fields) -> Result<Value, Error> {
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
    let reply = app
        .with_lock(move |locked| payload(locked, &answering))
        .await?;
    mark_shown(&app, input, &reply).await;
    Ok(reply)
}

/// Tells the push notifications which device shows `reply`, if `input` names one.
async fn mark_shown(app: &AppState, input: &Fields, reply: &Value) {
    let Ok(engine) = &app.push else {
        return;
    };
    let Some(device) = input
        .get("visibleTo")
        .and_then(Value::as_str)
        .and_then(|id| SubscriptionId::parse(id.to_owned()))
    else {
        return;
    };
    let shown: Vec<Notice> = reply["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(notices)
        .chain(notices_of_deploys(&reply["deploys"]))
        .collect();
    engine.mark_shown(&device, &shown).await;
}

/// Every session, and apart from them the boards that cannot be read or shown, so that one
/// broken board hides neither the others nor itself, and the starting sessions among
/// `answering`, along with the images the board takes and the command that runs the board's
/// program: the launcher's path, or the program's name when the server was not told one.
fn payload(locked: &mut Locked<'_>, answering: &Answering) -> Result<Value, Error> {
    let mut sessions = Vec::new();
    let mut unreadable = Vec::new();
    let boards = locked.all_boards()?;
    let deploys = deploys(locked, &boards);
    for (sid, board) in boards {
        let reason = match board {
            Ok(board) => match session(locked, &sid, &board) {
                Ok(mut session) => {
                    leave_out_read_reports(&mut session);
                    sessions.push(session);
                    continue;
                }
                Err(error) => error.to_string(),
            },
            Err(unreadable) => unreadable.reason,
        };
        let live = locked.store().is_live(&sid)?;
        unreadable.push(json!({"id": sid, "error": reason, "live": live}));
    }
    let starting = locked.app().starting.listed(answering, |name| {
        locked.linked_session(name).map(|session| session.is_some())
    })?;
    let command = locked
        .app()
        .launcher
        .as_deref()
        .map_or(Cow::Borrowed(BOARD_NAME), Path::to_string_lossy);
    let mut payload = json!({
        "sessions": sessions,
        "unreadable": unreadable,
        "moved": locked.moves().moved(Instant::now()),
        "starting": starting,
        "images": images::accepted(),
        "command": command,
    });
    if let Some(deploys) = deploys {
        payload["deploys"] = serde_json::to_value(deploys)?;
    }
    Ok(payload)
}

/// The deploy queue in short, `None` when there is nothing to tell.
pub(crate) fn deploys(locked: &Locked<'_>, boards: &[ListedBoard]) -> Option<DeploysSummary> {
    let readable = boards
        .iter()
        .filter_map(|(sid, board)| Some((sid.as_str(), board.as_ref().ok()?)));
    let facts = DeployFacts::of_boards(locked, readable);
    let facts = facts.all(&locked.app().config.deploy_owners);
    let queue = locked.deploy_queue();
    let answer = queue
        .answer(&facts)
        .with_readings(&locked.app().deploy_follow.readings(), locked.at());
    queue.summary_of(&answer, &facts)
}

/// Takes the bodies of the reports the user is done with off a session of the payload, which every
/// poll would carry again. Each is on the route of its item.
fn leave_out_read_reports(session: &mut Value) {
    let items = session.get_mut("items").and_then(Value::as_array_mut);
    for item in items.into_iter().flatten().filter_map(Value::as_object_mut) {
        let view = Item::new(&*item);
        if view.kind() == Some("report") && !view.is_open() {
            item.shift_remove("body");
        }
    }
}

/// A session as the payload has it, but with the body of every report. Why one cannot be shown is
/// logged, once until the reason changes.
pub(crate) fn session(locked: &mut Locked<'_>, sid: &str, board: &Board) -> Result<Value, Error> {
    let shown = locked.view(sid, board).and_then(|mut view| {
        let activity = locked.activities().shown(sid, locked.at());
        show_dialogs_and_excerpt(&mut view, activity)?;
        Ok(Value::Object(view))
    });
    match &shown {
        Ok(_) => locked.forget_unreadable(sid),
        Err(error) => locked.report_unshowable(sid, error),
    }
    shown
}

/// Gives a session of the payload its mirrored items and excerpt, each only when there is one.
/// They come from memory alone, so a field of either name stored in the board file is taken off.
fn show_dialogs_and_excerpt(
    view: &mut Fields,
    shown: Option<ShownActivity>,
) -> Result<(), serde_json::Error> {
    const MIRRORED_ITEMS: &str = "mirroredItems";
    const EXCERPT: &str = "excerpt";

    view.remove(MIRRORED_ITEMS);
    view.remove(EXCERPT);
    let Some(shown) = shown else {
        return Ok(());
    };
    if !shown.mirrored_items.is_empty() {
        let items = serde_json::to_value(shown.mirrored_items)?;
        view.insert(MIRRORED_ITEMS.to_owned(), items);
    }
    if let Some(excerpt) = shown.excerpt {
        view.insert(EXCERPT.to_owned(), serde_json::to_value(excerpt)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::sessions::dismiss_window_notice;
    use crate::routes::Id;
    use crate::starting_fixture::{Fixture, app_name};

    const WINDOW_NOTICE: &str = "This session's window waits";

    async fn board_of(fixture: &Fixture) -> Value {
        get(Arc::clone(&fixture.app), &Fields::new()).await.unwrap()
    }

    fn dismiss(fixture: &Fixture, sid: &str, body: &Value) -> Result<Value, Error> {
        let sid = Id::parse(sid).unwrap();
        dismiss_window_notice(&mut fixture.app.lock(), &sid, body.as_object().unwrap())
    }

    /// The sessions of the board that have a window notice, each with its text.
    fn window_notices(board: &Value) -> Vec<(&str, &str)> {
        board["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|session| {
                Some((
                    session["id"].as_str()?,
                    session.get("windowNotice")?.as_str()?,
                ))
            })
            .collect()
    }

    #[tokio::test]
    async fn with_no_start_remembered_nothing_is_starting() {
        let fixture = Fixture::new();

        let board = get(Arc::clone(&fixture.app), &Fields::new()).await.unwrap();

        assert_eq!(board["starting"], json!([]));
    }

    #[tokio::test]
    async fn a_starting_session_is_listed_with_its_name_location_and_directory() {
        let fixture = Fixture::new();
        fixture.remember_app();
        let host = fixture.serve_app();

        let board = get(Arc::clone(&fixture.app), &Fields::new()).await.unwrap();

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

        let board = get(Arc::clone(&fixture.app), &Fields::new()).await.unwrap();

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

        let board = get(Arc::clone(&fixture.app), &Fields::new()).await.unwrap();

        assert_eq!(board["starting"][0]["name"], json!("app"));
        host.abort();
    }

    #[tokio::test]
    async fn a_window_notice_is_on_the_starting_session_and_then_on_the_one_linked_to_it() {
        let fixture = Fixture::new();
        fixture.remember_app_with(Some(WINDOW_NOTICE));
        let host = fixture.serve_app();
        let mut other = crate::handlers::new_board();
        other.session_mut().set("windowNotice", "stored");
        fixture.app.lock().store().save("other", &other).unwrap();
        let _other_lifeline = fixture.hold_lifeline("other");

        let before = board_of(&fixture).await;
        assert_eq!(before["starting"][0]["windowNotice"], WINDOW_NOTICE);
        assert_eq!(window_notices(&before), []);

        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");

        let after = board_of(&fixture).await;
        assert_eq!(after["starting"], json!([]));
        assert_eq!(window_notices(&after), [("s", WINDOW_NOTICE)]);
        host.abort();
    }

    #[tokio::test]
    async fn a_dismissed_window_notice_is_gone_and_can_be_dismissed_again() {
        let fixture = Fixture::new();
        fixture.remember_app_with(Some(WINDOW_NOTICE));
        let host = fixture.serve_app();
        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");

        for _ in 0..2 {
            let session = dismiss(&fixture, "s", &json!({"dismissed": true})).unwrap();

            assert_eq!(session["id"], "s");
            assert_eq!(session.get("windowNotice"), None);
            assert_eq!(window_notices(&board_of(&fixture).await), []);
        }
        host.abort();
    }

    #[tokio::test]
    async fn a_window_notice_stays_unless_the_request_dismisses_it() {
        let fixture = Fixture::new();
        fixture.remember_app_with(Some(WINDOW_NOTICE));
        let host = fixture.serve_app();
        fixture.link_board_to_app("s");
        let _lifeline = fixture.hold_lifeline("s");

        for body in [
            json!({}),
            json!({"dismissed": false}),
            json!({"dismissed": "true"}),
            json!({"dismissed": true, "note": "seen"}),
        ] {
            let refused = dismiss(&fixture, "s", &body).unwrap_err();
            assert_eq!(
                refused.to_string(),
                "the request must be {\"dismissed\": true}"
            );
        }

        assert_eq!(
            window_notices(&board_of(&fixture).await),
            [("s", WINDOW_NOTICE)]
        );
        host.abort();
    }

    #[tokio::test]
    async fn a_window_notice_goes_with_the_program_to_its_next_session_and_ends_with_it() {
        let fixture = Fixture::new();
        fixture.remember_app_with(Some(WINDOW_NOTICE));
        let host = fixture.serve_app();
        fixture.link_board_to_app("first");
        let first = fixture.hold_lifeline("first");
        assert_eq!(
            window_notices(&board_of(&fixture).await),
            [("first", WINDOW_NOTICE)]
        );

        drop(first);
        fixture.link_board_to_app("cleared");
        let cleared = fixture.hold_lifeline("cleared");
        assert_eq!(
            window_notices(&board_of(&fixture).await),
            [("cleared", WINDOW_NOTICE)]
        );

        drop(cleared);
        assert_eq!(window_notices(&board_of(&fixture).await), []);
        host.abort();
    }

    #[tokio::test]
    async fn a_start_whose_session_host_is_gone_is_forgotten() {
        let fixture = Fixture::new();
        fixture.remember_app();

        let board = get(Arc::clone(&fixture.app), &Fields::new()).await.unwrap();

        assert_eq!(board["starting"], json!([]));
        assert!(!fixture.app.starting.is_remembered(&app_name()));
    }
}
