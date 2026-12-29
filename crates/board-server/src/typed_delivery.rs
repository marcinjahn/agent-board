//! Typed delivery: hands the user's hand-backs and deploy requests, and the messages of a pause, to
//! a session by having its session host type them.
//!
//! What is due and what is recorded of it is decided in [`board_core::typed_delivery`] and
//! [`board_core::pause`]. Here is what carries it out: at most one run per session, which gives
//! what is due one after the other, each over a connection of its own. Only an open question is
//! looked for before, and it holds only the message of a pause.
//!
//! The look through the boards for what is due also settles the pauses of sessions that are not
//! live, as [`board_core::pause`] decides.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use board_core::board::{Board, Input};
use board_core::delivery_mark::mark;
use board_core::pause;
use board_core::store::{LoadError, StoreError};
use board_core::time::epoch_seconds;
use board_core::typed_delivery::{due, message, record_failed, record_sent};
use board_session_host::client::{ClientError, Connection, HANDSHAKE_TIMEOUT};
use board_session_host::protocol::{self, Message, ProtocolError, Role};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::controllable::{self, Refusal};
use crate::error::{Error, chain};
use crate::prompt_turns::DeliveryTurn;
use crate::routes::Id;
use crate::state::{AppState, Locked};

/// How often the boards are looked through for input that is due and pauses to settle.
pub(crate) const SWEEP_INTERVAL: Duration = Duration::from_secs(15);

/// How long a delivery waits for the session host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryTimings {
    /// For it to answer the handshake.
    pub handshake: Duration,
    /// For it to take the message.
    pub write: Duration,
    /// For it to close the connection, which it does once the message is in its program's input.
    pub close: Duration,
}

impl Default for DeliveryTimings {
    fn default() -> Self {
        Self {
            handshake: HANDSHAKE_TIMEOUT,
            write: Duration::from_secs(5),
            close: Duration::from_secs(5),
        }
    }
}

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

/// Settles the pauses and starts what was due when the server started, without waiting for the
/// first sweep.
pub(crate) async fn resume(app: Arc<AppState>) {
    look_through(&app).await;
}

/// Looks through the boards every `interval` until the server stops: settles the pause of every
/// session that is not live, and starts giving what is due.
///
/// An event settles the pause when the program ends. Only this does so for a program that died
/// without one, or while no server ran.
///
/// What a request makes due is given at once. Only this finds input that became due in another way:
/// input a session held before it registered with a session host that takes deliveries, and input
/// or a pause's message whose run stopped because its board could not be read or written.
pub(crate) async fn sweep(app: Arc<AppState>, interval: Duration, shutdown: CancellationToken) {
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(interval) => {}
        }
        look_through(&app).await;
    }
}

/// Settles the pauses, and starts a run for every session that has input due.
async fn look_through(app: &Arc<AppState>) {
    match app.with_lock(settle_and_find_due).await {
        Ok(sessions) => {
            for sid in sessions {
                start(app, sid);
            }
        }
        Err(error) => tracing::error!("looking for input to type failed:\n{}", chain(&error)),
    }
}

/// Settles the pauses of the sessions that are not live, and answers which sessions have something
/// to be typed. An archived one has only the message of its pause. A board that cannot be checked
/// is logged and passed over.
fn settle_and_find_due(locked: &mut Locked<'_>) -> Result<Vec<Id>, Error> {
    let mut sessions = Vec::new();
    for (sid, board) in locked.all_boards()? {
        // One that cannot be read is logged as it is listed.
        let Ok(mut board) = board else { continue };
        let to_type = settle_pause(locked, &sid, &mut board)
            .and_then(|()| is_pause_message_to_type(locked, &sid, &board))
            .unwrap_or_else(|error| {
                tracing::error!(
                    "cannot settle the pause of session {sid}:\n{}",
                    chain(&error)
                );
                false
            });
        if to_type {
            sessions.extend(Id::parse(&sid));
            continue;
        }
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

/// Does to the pause of a session that is not live what the end of its program does. A session that
/// has just registered through its resumed start is left alone: its program runs, though it does
/// not hold its lifeline yet, and its resume message waits for that.
fn settle_pause(locked: &Locked<'_>, sid: &str, board: &mut Board) -> Result<(), StoreError> {
    if !pause::exists(board)
        || locked.store().is_live(sid)?
        || locked.app().resumed_starts().has_registered(sid)
    {
        return Ok(());
    }
    let settled = pause::program_ended(board, sid, locked.at());
    if settled.changed {
        locked.save(sid, board)?;
        locked.record(settled.events);
    }
    Ok(())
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

    /// Gives the session the first thing due, or records that it cannot be given. `false` when
    /// there is none, or the server stops.
    async fn deliver_next(&self) -> Result<bool, Error> {
        let Some(wanted) = self.with_board(next_due).await? else {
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
                self.with_board(move |locked, sid| record_undeliverable(locked, sid, &wanted))
                    .await?;
                return Ok(true);
            }
        };
        // The user may have replaced or taken back the input meanwhile, and a question may have
        // opened, so what is first now is sent.
        let Some((sent, text)) = self.with_board(take_next).await? else {
            return Ok(false);
        };
        if let Err(error) = send(&mut connection, text, self.timings()).await {
            tracing::warn!("typing into session {} failed: {error}", self.sid);
            self.with_board(move |locked, sid| record_failure(locked, sid, &sent))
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
        let connection = session
            .connect_within(Role::Server, self.timings().handshake)
            .await?;
        Ok((turn, connection))
    }

    fn timings(&self) -> DeliveryTimings {
        self.app.session_host_timings.delivery
    }

    async fn with_board<R: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Locked<'_>, &Id) -> Result<R, Error> + Send + 'static,
    ) -> Result<R, Error> {
        let sid = self.sid.clone();
        self.app.with_lock(move |locked| work(locked, &sid)).await
    }
}

/// What is due to a session.
enum Due {
    /// The pause message or the resume message, whichever the pause waits for.
    PauseMessage,
    Input(Input),
}

/// What was recorded as sent.
enum Sent {
    PauseMessage { mark: String },
    Input(Input),
}

/// Whether the pause or resume message of the session is to be typed now: it is due, no question
/// holds it, and there is a running program to type it into.
pub(crate) fn is_pause_message_to_type(
    locked: &Locked<'_>,
    sid: &str,
    board: &Board,
) -> Result<bool, StoreError> {
    Ok(pause::is_message_due(board)
        && board.link().is_some_and(|link| link.takes_deliveries)
        && !locked.has_open_question(sid, board)
        && locked.store().is_live(sid)?)
}

/// The first thing to type now, none once the server stops. The message of a pause goes ahead of
/// the user's inputs, unless a question holds it.
fn next_due(locked: &mut Locked<'_>, sid: &Id) -> Result<Option<Due>, Error> {
    if locked.app().shutdown.is_cancelled() {
        return Ok(None);
    }
    let board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if is_pause_message_to_type(locked, sid.as_str(), &board)? {
        return Ok(Some(Due::PauseMessage));
    }
    Ok(due(&board)?.into_iter().next().map(Due::Input))
}

/// The first thing to type now with its message, recorded as sent.
fn take_next(locked: &mut Locked<'_>, sid: &Id) -> Result<Option<(Sent, String)>, Error> {
    match next_due(locked, sid)? {
        Some(Due::PauseMessage) => take_pause_message(locked, sid),
        Some(Due::Input(input)) => take_input(locked, sid, input),
        None => Ok(None),
    }
}

fn take_pause_message(locked: &mut Locked<'_>, sid: &Id) -> Result<Option<(Sent, String)>, Error> {
    let mut board = locked.load(sid)?;
    let Some(mark) = pause_message_mark(locked, sid, &mut board)? else {
        return Ok(None);
    };
    let question_open = locked.has_open_question(sid.as_str(), &board);
    let sent = pause::take_message(&mut board, sid.as_str(), &mark, question_open, locked.at());
    if !sent.changed {
        return Ok(None);
    }
    locked.save(sid.as_str(), &board)?;
    locked.record(sent.events);
    Ok(sent.value.map(|text| (Sent::PauseMessage { mark }, text)))
}

/// A mark for the message of the pause, for `board`, which is still to be saved. `None` when the
/// message is not to be typed any more.
fn pause_message_mark(
    locked: &Locked<'_>,
    sid: &Id,
    board: &mut Board,
) -> Result<Option<String>, Error> {
    if !is_pause_message_to_type(locked, sid.as_str(), board)? {
        return Ok(None);
    }
    // A number the board never had before, so that no two messages share a mark.
    Ok(Some(mark(sid.as_str(), locked.store().touch(board)?)))
}

fn take_input(
    locked: &mut Locked<'_>,
    sid: &Id,
    input: Input,
) -> Result<Option<(Sent, String)>, Error> {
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
    Ok(Some((Sent::Input(input), text)))
}

/// Records that `wanted`, which was not sent, cannot be, unless it is not due any more.
fn record_undeliverable(locked: &mut Locked<'_>, sid: &Id, wanted: &Due) -> Result<(), Error> {
    let mut board = locked.load(sid)?;
    let events = match wanted {
        Due::PauseMessage => {
            let Some(mark) = pause_message_mark(locked, sid, &mut board)? else {
                return Ok(());
            };
            let failed = pause::undeliverable(&mut board, sid.as_str(), &mark, locked.at());
            if !failed.changed {
                return Ok(());
            }
            vec![failed.events]
        }
        Due::Input(input) => {
            let now = epoch_seconds(locked.at());
            let sent = record_sent(&mut board, sid.as_str(), input, now)?;
            if !sent.changed {
                return Ok(());
            }
            let failed = record_failed(&mut board, sid.as_str(), input);
            vec![sent.events, failed.events]
        }
    };
    locked.save(sid.as_str(), &board)?;
    for told in events {
        locked.record(told);
    }
    Ok(())
}

/// Records that sending `sent` failed.
fn record_failure(locked: &mut Locked<'_>, sid: &Id, sent: &Sent) -> Result<(), Error> {
    let mut board = locked.load(sid)?;
    let failed = match sent {
        Sent::PauseMessage { mark } => pause::typing_failed(&mut board, sid.as_str(), mark),
        Sent::Input(input) => record_failed(&mut board, sid.as_str(), input),
    };
    if failed.changed {
        locked.save(sid.as_str(), &board)?;
        locked.record(failed.events);
    }
    Ok(())
}

/// Sends the message and waits until the session host closes the connection, so that nothing
/// sent afterwards overtakes it. A session host that keeps the connection open is not waited for
/// longer than `timings` say, and that is no failure.
async fn send(
    connection: &mut Connection,
    text: String,
    timings: DeliveryTimings,
) -> Result<(), ClientError> {
    let stream = &mut connection.stream;
    tokio::time::timeout(timings.write, async {
        protocol::write_message(stream, &Message::Deliver { text }).await?;
        stream.shutdown().await.map_err(ProtocolError::from)
    })
    .await
    .map_err(|_| ClientError::Timeout)??;
    let mut unread = tokio::io::sink();
    match tokio::time::timeout(timings.close, tokio::io::copy(stream, &mut unread)).await {
        // A connection is reset, not closed, when the message was left unread.
        Ok(Err(error)) => Err(ProtocolError::from(error).into()),
        Ok(Ok(_)) | Err(_) => Ok(()),
    }
}
