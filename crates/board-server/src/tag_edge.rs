//! Tells the session hosts the session tags, which they draw as the tag edge.
//!
//! A session host keeps the tag only as long as it runs, so it is told again whenever its session
//! is linked, and every one is told when the server starts. One that cannot be reached, or is too
//! old to know the message, is no failure: nothing is logged, and it is told at the next such
//! moment.

use std::sync::Arc;

use board_core::board::Board;
use board_core::session_tag::SessionTag;
use board_session_host::client;
use board_session_host::protocol::{self, Message, Role};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use tokio::io::AsyncWriteExt;

use crate::error::Error;
use crate::routes::Id;
use crate::session_runs::Place;
use crate::state::{AppState, Locked};

/// Brings the session host of the session up to date with the tag its board holds, in the
/// background. A session without a link has none to tell.
pub(crate) fn start(app: &Arc<AppState>, sid: Id) {
    if app.shutdown.is_cancelled() {
        return;
    }
    app.tag_senders.start(&sid.clone(), |place| {
        bring_up_to_date(Arc::clone(app), sid, place)
    });
}

/// Tells the session hosts of the live sessions that have a tag, once, as those may have started
/// or been given the tag while no server ran.
pub(crate) async fn resume(app: Arc<AppState>) {
    let Ok(sessions) = app.with_lock(live_and_tagged).await else {
        return;
    };
    for sid in sessions {
        start(&app, sid);
    }
}

fn live_and_tagged(locked: &mut Locked<'_>) -> Result<Vec<Id>, Error> {
    let boards = locked.store().boards()?;
    Ok(boards
        .into_iter()
        .filter(|(sid, board)| {
            board.link().is_some()
                && tag_of(board).is_some()
                && locked.store().is_live(sid).unwrap_or(false)
        })
        .filter_map(|(sid, _)| Id::parse(&sid))
        .collect())
}

async fn bring_up_to_date(app: Arc<AppState>, sid: Id, mut place: Place) {
    loop {
        // A session host that was not told is told at the next moment.
        let _ = tell(&app, &sid).await;
        if place.leave() {
            return;
        }
    }
}

/// Tells the session host the tag the board holds now. `None` when there is none to tell or it was
/// not told.
async fn tell(app: &Arc<AppState>, sid: &Id) -> Option<()> {
    let directory = SocketDirectory::new(app.config.control_sockets.clone()?);
    let timings = app.session_host_timings.delivery;
    let asked = sid.clone();
    let (name, tag) = app
        .with_lock(move |locked| Ok(wanted(locked, &asked)))
        .await
        .ok()??;
    let connected = tokio::select! {
        biased;
        () = app.shutdown.cancelled() => return None,
        connected = client::connect_within(&directory, &name, Role::Server, timings.handshake) => {
            connected
        }
    };
    let stream = &mut connected.ok()?.stream;
    tokio::time::timeout(timings.write, async {
        protocol::write_message(stream, &Message::SessionTag { tag })
            .await
            .ok()?;
        stream.shutdown().await.ok()
    })
    .await
    .ok()??;
    // The order of two connections that are open at once is not certain, so the session host is
    // left to close this one before the next tag is sent.
    let mut unread = tokio::io::sink();
    tokio::time::timeout(timings.close, tokio::io::copy(stream, &mut unread))
        .await
        .ok()?
        .ok()?;
    Some(())
}

/// The session host of the session and the tag it is to show. `None` for a session without a link.
fn wanted(locked: &Locked<'_>, sid: &Id) -> Option<(SessionName, Option<SessionTag>)> {
    // Not `Locked::load`, which logs a board that cannot be read.
    let board = locked.store().load(sid.as_str()).ok()?;
    let name = board.link()?.name.parse().ok()?;
    let tag = tag_of(&board).filter(|_| locked.app().config.tag_edge);
    Some((name, tag))
}

fn tag_of(board: &Board) -> Option<SessionTag> {
    SessionTag::of(board.session().into_fields())
}
