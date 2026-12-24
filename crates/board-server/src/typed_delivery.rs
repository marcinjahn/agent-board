//! Typed delivery: hands the user's hand-backs and deploy requests to a session by having its
//! session host type them.
//!
//! What is due and what is recorded of it is decided in [`board_core::typed_delivery`]. Here is
//! what carries it out: at most one run per session, which gives the due inputs one after the
//! other, each over a connection of its own. Nothing is asked about the session's state before.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use board_core::board::{Input, Link};
use board_core::store::LoadError;
use board_core::time::epoch_seconds;
use board_core::typed_delivery::{due, message, record_failed, record_sent};
use board_session_host::client::{ClientError, Connection};
use board_session_host::protocol::{self, Message, ProtocolError, Role};
use tokio::io::AsyncWriteExt;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::controllable::{self, Refusal};
use crate::error::{Error, chain};
use crate::prompt_turns::DeliveryTurn;
use crate::routes::Id;
use crate::state::{AppState, Locked};

/// How often the boards are looked through for input that is due.
pub(crate) const SWEEP_INTERVAL: Duration = Duration::from_secs(15);

/// How long a session host has to take a message.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// How long to wait for the session host to close the connection, which it does once the message
/// is in its program's input.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

/// The runs under way.
#[derive(Debug, Default)]
pub(crate) struct TypedDeliveries {
    /// The sessions that have a run, and whether it is to look at the board once more before it
    /// ends. The lock is never held across an await.
    runs: Mutex<HashMap<String, bool>>,
    tracker: TaskTracker,
}

impl TypedDeliveries {
    /// Finishes once no run is under way. No run starts once the server is asked to stop.
    pub async fn finished(&self) {
        self.tracker.close();
        self.tracker.wait().await;
    }

    /// Whether a run is to be started for the session. One that has a run is noted instead.
    fn enter(&self, sid: &Id) -> bool {
        let mut runs = self.runs();
        if let Some(look_again) = runs.get_mut(sid.as_str()) {
            *look_again = true;
            return false;
        }
        runs.insert(sid.as_str().to_owned(), false);
        true
    }

    /// Ends the session's run, unless it is to look once more.
    fn leave(&self, sid: &Id) -> bool {
        let mut runs = self.runs();
        if let Some(look_again) = runs.get_mut(sid.as_str())
            && std::mem::take(look_again)
        {
            return false;
        }
        runs.remove(sid.as_str());
        true
    }

    fn runs(&self) -> MutexGuard<'_, HashMap<String, bool>> {
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Gives the session what is due to it by typed delivery, in the background. It may be called
/// whenever something may have become due: a run that finds nothing just ends.
pub(crate) fn start(app: &Arc<AppState>, sid: Id) {
    if app.shutdown.is_cancelled() || !app.typed_deliveries.enter(&sid) {
        return;
    }
    let run = Run {
        app: Arc::clone(app),
        sid,
        left: false,
    };
    app.typed_deliveries.tracker.spawn(run.deliver_all());
}

/// Starts what was due when the server started, and completes the links that an earlier server
/// wrote, which do not say whether their session takes deliveries.
pub(crate) async fn resume(app: Arc<AppState>, shutdown: CancellationToken) {
    let found = app.with_lock(|locked| {
        let mut waiting = Vec::new();
        let mut unasked = Vec::new();
        for (sid, board) in locked.all_boards()? {
            // One that cannot be read is logged as it is listed.
            let (Ok(board), Some(sid)) = (board, Id::parse(&sid)) else {
                continue;
            };
            let Some(link) = board.link() else { continue };
            if link.takes_deliveries {
                if !board.session().is_archived() {
                    waiting.push(sid);
                }
            } else if locked.store().is_live(sid.as_str())? {
                unasked.push((sid, link));
            }
        }
        Ok((waiting, unasked))
    });
    let (waiting, unasked) = match found.await {
        Ok(found) => found,
        Err(error) => {
            tracing::error!(
                "cannot look for input to type at the start:\n{}",
                chain(&error)
            );
            return;
        }
    };
    for sid in waiting {
        start(&app, sid);
    }
    // All at once, so that a session host that is slow to answer delays no other.
    let mut asking: JoinSet<()> = unasked
        .into_iter()
        .map(|(sid, link)| complete_link(Arc::clone(&app), sid, link))
        .collect();
    tokio::select! {
        () = shutdown.cancelled() => {}
        () = async { while asking.join_next().await.is_some() {} } => {}
    }
}

/// Stores in the session's link that it takes deliveries if its session host says so, and starts
/// giving it what is due. A session host that does not answer leaves the link as it is.
async fn complete_link(app: Arc<AppState>, sid: Id, link: Link) {
    let info = match controllable::resolve(&app, &sid).await {
        Ok(session) => session.info().await,
        Err(refusal) => Err(refusal),
    };
    if !info.is_ok_and(|info| info.takes_deliveries && info.program_pid == link.program_pid) {
        return;
    }
    let completed = {
        let sid = sid.clone();
        app.with_lock(move |locked| {
            let mut board = locked.load(&sid)?;
            // The session may have registered anew since, with a link that is up to date.
            if board.link().as_ref() == Some(&link) {
                board.set_link(&Link {
                    takes_deliveries: true,
                    ..link
                });
                locked.store().touch(&mut board)?;
                locked.save(sid.as_str(), &board)?;
            }
            Ok(!board.session().is_archived())
        })
        .await
    };
    match completed {
        Ok(true) => start(&app, sid),
        Ok(false) => {}
        Err(error) => tracing::error!(
            "cannot store that session {sid} takes deliveries:\n{}",
            chain(&error)
        ),
    }
}

/// Looks through the boards every `interval` until the server stops, and starts giving what is due.
///
/// What a request makes due is given at once. Only this finds input that became due in another way:
/// input a session held before it registered with a session host that takes deliveries, and input
/// whose run stopped because its board could not be read or written.
pub(crate) async fn sweep(app: Arc<AppState>, interval: Duration, shutdown: CancellationToken) {
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(interval) => {}
        }
        match app.with_lock(sessions_with_input_due).await {
            Ok(sessions) => {
                for sid in sessions {
                    start(&app, sid);
                }
            }
            Err(error) => {
                tracing::error!("looking for input to type failed:\n{}", chain(&error));
            }
        }
    }
}

/// The sessions that have input due, apart from archived ones. A board that cannot be checked is
/// logged and passed over.
fn sessions_with_input_due(locked: &mut Locked<'_>) -> Result<Vec<Id>, Error> {
    let mut sessions = Vec::new();
    for (sid, board) in locked.all_boards()? {
        // One that cannot be read is logged as it is listed.
        let Ok(board) = board else { continue };
        if board.session().is_archived() {
            continue;
        }
        match due(&board) {
            Ok(inputs) => {
                locked.forget_uncheckable(&sid);
                if !inputs.is_empty() {
                    sessions.extend(Id::parse(&sid));
                }
            }
            Err(error) => locked.report_uncheckable(&sid, &error),
        }
    }
    Ok(sessions)
}

/// The delivery of everything due to one session. Dropping it gives up its place.
struct Run {
    app: Arc<AppState>,
    sid: Id,
    /// Whether the run has given up its place, which another may have taken since.
    left: bool,
}

impl Drop for Run {
    fn drop(&mut self) {
        if !self.left {
            self.app.typed_deliveries.runs().remove(self.sid.as_str());
        }
    }
}

impl Run {
    async fn deliver_all(mut self) {
        while !self.left {
            match self.deliver_next().await {
                Ok(true) => {}
                Ok(false) => self.left = self.app.typed_deliveries.leave(&self.sid),
                Err(error) => {
                    tracing::error!(
                        "the typed delivery to session {} stopped:\n{}",
                        self.sid,
                        chain(&error)
                    );
                    return;
                }
            }
        }
    }

    /// Gives the session the first input due, or records that it cannot be given. `false` when
    /// there is none, or the server stops.
    async fn deliver_next(&self) -> Result<bool, Error> {
        let Some(input) = self.with_board(next_due).await? else {
            return Ok(false);
        };
        let connected = tokio::select! {
            biased;
            () = self.app.shutdown.cancelled() => return Ok(false),
            connected = self.connect() => connected,
        };
        let (turn, mut connection) = match connected {
            Ok(connected) => connected,
            Err(Refusal::Board(error)) => return Err(error),
            Err(refusal) => {
                tracing::warn!("cannot type into session {}: {refusal}", self.sid);
                self.with_board(move |locked, sid| record_undeliverable(locked, sid, &input))
                    .await?;
                return Ok(true);
            }
        };
        // The user may have replaced or taken back the input meanwhile, so what is first now is
        // sent.
        let Some((input, text)) = self.with_board(take_next).await? else {
            return Ok(false);
        };
        if let Err(error) = send(&mut connection, text).await {
            tracing::warn!("typing into session {} failed: {error}", self.sid);
            self.with_board(move |locked, sid| record_failure(locked, sid, &input))
                .await?;
        }
        drop(turn);
        Ok(true)
    }

    /// Connects to the session host once it is a delivery's turn at the prompt. The order of two
    /// connections that are open at once is not certain, so the turn comes first.
    async fn connect(&self) -> Result<(DeliveryTurn, Connection), Refusal> {
        let session = controllable::resolve(&self.app, &self.sid).await?;
        let turn = self.app.prompt_turns.deliver(session.name()).await;
        let connection = session.connect(Role::Server).await?;
        Ok((turn, connection))
    }

    async fn with_board<R: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Locked<'_>, &Id) -> Result<R, Error> + Send + 'static,
    ) -> Result<R, Error> {
        let sid = self.sid.clone();
        self.app.with_lock(move |locked| work(locked, &sid)).await
    }
}

/// The first input to type now, none once the server stops.
fn next_due(locked: &mut Locked<'_>, sid: &Id) -> Result<Option<Input>, Error> {
    if locked.app().shutdown.is_cancelled() {
        return Ok(None);
    }
    let board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    Ok(due(&board)?.into_iter().next())
}

/// The first input to type now with its message, recorded as sent.
fn take_next(locked: &mut Locked<'_>, sid: &Id) -> Result<Option<(Input, String)>, Error> {
    let Some(input) = next_due(locked, sid)? else {
        return Ok(None);
    };
    let mut board = locked.load(sid)?;
    let Some(text) = message(&board, sid.as_str(), &input)? else {
        return Ok(None);
    };
    let sent = record_sent(&mut board, sid.as_str(), &input, epoch_seconds(locked.at()))?;
    if !sent.changed {
        return Ok(None);
    }
    locked.save(sid.as_str(), &board)?;
    locked.record(sent.events);
    Ok(Some((input, text)))
}

/// Records that `input`, which was not sent, cannot be, unless it is not due any more.
fn record_undeliverable(locked: &mut Locked<'_>, sid: &Id, input: &Input) -> Result<(), Error> {
    let mut board = locked.load(sid)?;
    let now = epoch_seconds(locked.at());
    let tried = record_sent(&mut board, sid.as_str(), input, now)?;
    if tried.changed {
        let failed = record_failed(&mut board, sid.as_str(), input);
        locked.save(sid.as_str(), &board)?;
        locked.record(tried.events);
        locked.record(failed.events);
    }
    Ok(())
}

/// Records that sending `input` failed.
fn record_failure(locked: &mut Locked<'_>, sid: &Id, input: &Input) -> Result<(), Error> {
    let mut board = locked.load(sid)?;
    let failed = record_failed(&mut board, sid.as_str(), input);
    if failed.changed {
        locked.save(sid.as_str(), &board)?;
        locked.record(failed.events);
    }
    Ok(())
}

/// Sends the message and waits until the session host closes the connection, so that nothing
/// sent afterwards overtakes it. A session host that keeps the connection open is not waited for
/// longer than [`CLOSE_TIMEOUT`], and that is no failure.
async fn send(connection: &mut Connection, text: String) -> Result<(), ClientError> {
    let stream = &mut connection.stream;
    tokio::time::timeout(WRITE_TIMEOUT, async {
        protocol::write_message(stream, &Message::Deliver { text }).await?;
        stream.shutdown().await.map_err(ProtocolError::from)
    })
    .await
    .map_err(|_| ClientError::Timeout)??;
    let mut unread = tokio::io::sink();
    match tokio::time::timeout(CLOSE_TIMEOUT, tokio::io::copy(stream, &mut unread)).await {
        // A connection is reset, not closed, when the message was left unread.
        Ok(Err(error)) => Err(ProtocolError::from(error).into()),
        Ok(Ok(_)) | Err(_) => Ok(()),
    }
}
