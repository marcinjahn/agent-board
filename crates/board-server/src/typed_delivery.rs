//! Typed delivery: hands the user's hand-backs and messages, the messages of a pause, the answers to
//! what a session waits for and, to the accepted deploy hub, the lines of the deploy queue to a
//! session by having its session host type them.
//!
//! What is due and what is recorded of it is decided in [`board_core::typed_delivery`],
//! [`board_core::pause`], [`crate::session_messages`], [`board_core::deployment_wait`] and
//! [`board_core::deploy_queue`]. Here is what
//! carries it out: at most one run per session, which gives what is due one after the other, each
//! over a connection of its own. Only an open dialog is looked for before, and it holds only the
//! message of a pause or a resume.
//!
//! The look through the boards for what is due also settles the pauses of sessions that are not
//! live, as [`board_core::pause`] decides, and lets the deploy queue know of hubs that ended.

use std::sync::Arc;
use std::time::Duration;

use board_core::board::{Board, Input};
use board_core::delivery::Applied;
use board_core::delivery_mark::mark;
use board_core::deploy_queue::{DueLine, ShownKind};
use board_core::deployment_wait::{
    DueAnswer, due_answers, record_answer_failed, record_answer_sent,
};
use board_core::pause;
use board_core::store::{LoadError, StoreError};
use board_core::time::epoch_seconds;
use board_core::typed_delivery::{due, message, record_failed, record_sent};
use board_session_host::client::{ClientError, Connection, HANDSHAKE_TIMEOUT};
use board_session_host::protocol::{self, Message, ProtocolError, Role};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::controllable::{self, Refusal};
use crate::deploy_facts::{due_lines, learn_of_hub_key, settle_ended_hubs};
use crate::error::{Error, chain};
use crate::prompt_turns::DeliveryTurn;
use crate::routes::Id;
use crate::session_messages::MessageId;
use crate::session_runs::Place;
use crate::state::{AppState, Locked};

/// How often the boards are looked through for input that is due and pauses to settle.
pub(crate) const SWEEP_INTERVAL: Duration = Duration::from_secs(15);

/// Why a message failed whose sending broke off. It may have been typed all the same.
const TYPING_FAILED: &str = "typing it into the session failed";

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

/// Gives the session what is due to it by typed delivery, in the background. It may be called
/// whenever something may have become due: a run that finds nothing just ends.
pub(crate) fn start(app: &Arc<AppState>, sid: &Id) {
    if app.shutdown.is_cancelled() {
        return;
    }
    let run = Run {
        app: Arc::clone(app),
        sid: sid.clone(),
    };
    app.typed_deliveries
        .start(sid, |place| run.deliver_all(place));
}

/// Makes a change nobody asked for and, if it changed anything of the deployments, gives the hub at
/// once what became due by it.
pub(crate) async fn start_for_hub_after(
    app: &Arc<AppState>,
    change: impl FnOnce(&mut Locked<'_>) -> bool + Send + 'static,
) -> Result<(), Error> {
    let hub = app
        .with_lock(move |locked| {
            let is_changed = change(locked);
            let hub = locked.deploy_queue().hub().filter(|_| is_changed);
            Ok(hub.and_then(|hub| Id::parse(&hub.sid)))
        })
        .await?;
    if let Some(hub) = hub {
        start(app, &hub);
    }
    Ok(())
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
    if let Err(error) = learn_of_hub_key(app).await {
        tracing::warn!(
            "cannot tell whether the deploy hub has a session key:\n{}",
            chain(&error)
        );
    }
    match app.with_lock(settle_and_find_due).await {
        Ok(sessions) => {
            for sid in &sessions {
                start(app, sid);
            }
        }
        Err(error) => tracing::error!("looking for input to type failed:\n{}", chain(&error)),
    }
}

/// Settles the pauses of the sessions that are not live, and answers which sessions have something
/// to be typed. An archived one has only the message of its pause, what the user wrote in its
/// message box and the answers it asked for. A board that cannot be checked is logged and passed
/// over.
fn settle_and_find_due(locked: &mut Locked<'_>) -> Result<Vec<Id>, Error> {
    settle_ended_hubs(locked);
    let hub = locked.deploy_queue().hub().map(|hub| hub.sid.clone());
    let mut sessions: Vec<Id> = hub
        .filter(|sid| !due_lines(locked, sid).is_empty())
        .and_then(|sid| Id::parse(&sid))
        .into_iter()
        .collect();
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
        match has_message_to_type(locked, &sid) {
            Ok(false) => {}
            Ok(true) => {
                sessions.extend(Id::parse(&sid));
                continue;
            }
            Err(error) => tracing::error!(
                "cannot settle the messages of session {sid}:\n{}",
                chain(&error)
            ),
        }
        match answers_to_type(locked, &sid, &board) {
            Ok(answers) if answers.is_empty() => {}
            Ok(_) => {
                sessions.extend(Id::parse(&sid));
                continue;
            }
            Err(error) => tracing::error!(
                "cannot tell what session {sid} waited for:\n{}",
                chain(&error)
            ),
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

/// Whether a message of the message box waits to be typed into the session. Those of a session that
/// is not live fail, as at the end of its program.
fn has_message_to_type(locked: &Locked<'_>, sid: &str) -> Result<bool, StoreError> {
    if locked.app().messages.next_unsent(sid).is_none() {
        return Ok(false);
    }
    let is_live = locked.store().is_live(sid)?;
    if !is_live {
        locked.fail_unsent_messages(sid);
    }
    Ok(is_live)
}

/// The answers to type into the session now, none while it is paused or not running.
fn answers_to_type(
    locked: &Locked<'_>,
    sid: &str,
    board: &Board,
) -> Result<Vec<DueAnswer>, StoreError> {
    let answers = due_answers(board);
    if answers.is_empty() || locked.is_paused(sid, board) || !locked.store().is_live(sid)? {
        return Ok(Vec::new());
    }
    Ok(answers)
}

/// The delivery of everything due to one session.
struct Run {
    app: Arc<AppState>,
    sid: Id,
}

impl Run {
    async fn deliver_all(self, mut place: Place) {
        loop {
            match self.deliver_next().await {
                Ok(true) => {}
                Ok(false) => {
                    if place.leave() {
                        return;
                    }
                }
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
                let reason = refusal.to_string();
                self.with_board(move |locked, sid| {
                    record_undeliverable(locked, sid, &wanted, reason)
                })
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
    /// What the user wrote in the message box.
    Message(MessageId),
    /// The answer to something the session waited for.
    Answer(DueAnswer),
    /// A line of the deploy queue.
    Line(DueLine),
}

/// What was recorded as sent.
enum Sent {
    PauseMessage { mark: String },
    Input(Input),
    Message(MessageId),
    Answer { answer: DueAnswer, reference: i64 },
    Line { line: DueLine, reference: i64 },
}

/// Whether the pause or resume message of the session is to be typed now: it is due, nothing
/// holds it, and there is a running program to type it into.
pub(crate) fn is_pause_message_to_type(
    locked: &Locked<'_>,
    sid: &str,
    board: &Board,
) -> Result<bool, StoreError> {
    Ok(pause::is_message_due(board)
        && board.link().is_some_and(|link| link.takes_deliveries)
        && !locked.is_pause_message_held(sid, board)
        && locked.store().is_live(sid)?)
}

/// The first thing to type now, none once the server stops. The message of a pause goes ahead of
/// the user's inputs and messages, unless it is held. These go in the order the user gave them, and
/// ahead of the answers to what the session waits for and the lines of the deploy queue.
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
    let Some(waiting) = locked.app().messages.next_unsent(sid.as_str()) else {
        if let Some(input) = due(&board)?.into_iter().next() {
            return Ok(Some(Due::Input(input)));
        }
        if let Some(answer) = answers_to_type(locked, sid.as_str(), &board)?
            .into_iter()
            .next()
        {
            return Ok(Some(Due::Answer(answer)));
        }
        let line = due_lines(locked, sid.as_str()).into_iter().next();
        return Ok(line.map(Due::Line));
    };
    let input_before = due(&board)
        // The look through the boards reports that. No message is to wait for the board's repair.
        .unwrap_or_default()
        .into_iter()
        .next()
        .filter(|input| {
            input
                .reference
                .is_some_and(|given| given <= waiting.accepted_after)
        });
    Ok(Some(
        input_before.map_or(Due::Message(waiting.id), Due::Input),
    ))
}

/// The first thing to type now with its message, recorded as sent.
fn take_next(locked: &mut Locked<'_>, sid: &Id) -> Result<Option<(Sent, String)>, Error> {
    match next_due(locked, sid)? {
        Some(Due::PauseMessage) => take_pause_message(locked, sid),
        Some(Due::Input(input)) => take_input(locked, sid, input),
        Some(Due::Message(id)) => Ok(take_message(locked, sid, id)),
        Some(Due::Answer(answer)) => take_answer(locked, sid, answer),
        Some(Due::Line(line)) => take_line(locked, sid, line),
        None => Ok(None),
    }
}

fn take_answer(
    locked: &mut Locked<'_>,
    sid: &Id,
    answer: DueAnswer,
) -> Result<Option<(Sent, String)>, Error> {
    let mut board = locked.load(sid)?;
    let reference = locked.store().touch(&mut board)?;
    let sent = record_answer_sent(&mut board, sid.as_str(), &answer, reference, locked.at());
    if !sent.changed {
        return Ok(None);
    }
    locked.save(sid.as_str(), &board)?;
    locked.record(sent.events);
    let text = answer.message(sid.as_str(), reference);
    Ok(Some((Sent::Answer { answer, reference }, text)))
}

fn take_message(locked: &Locked<'_>, sid: &Id, id: MessageId) -> Option<(Sent, String)> {
    let (text, sent) = locked.app().messages.take(sid.as_str(), &id, locked.at())?;
    locked.record(sent);
    Some((Sent::Message(id), text))
}

fn take_pause_message(locked: &mut Locked<'_>, sid: &Id) -> Result<Option<(Sent, String)>, Error> {
    let mut board = locked.load(sid)?;
    let Some(mark) = pause_message_mark(locked, sid, &mut board)? else {
        return Ok(None);
    };
    let held = locked.is_pause_message_held(sid.as_str(), &board);
    let sent = pause::take_message(&mut board, sid.as_str(), &mark, held, locked.at());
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

fn take_line(
    locked: &mut Locked<'_>,
    sid: &Id,
    line: DueLine,
) -> Result<Option<(Sent, String)>, Error> {
    let Some(reference) = record_line_sent(locked, sid, &line)? else {
        return Ok(None);
    };
    let text = line.message(sid.as_str(), reference);
    Ok(Some((Sent::Line { line, reference }, text)))
}

/// Records the line as sent under the number answered, `None` when it is not due any more.
///
/// A new number is one of the session's board, which is written before the queue. A crash between
/// the two leaves a number nobody uses and the line due, and one after them a line that counts as
/// sent and is not typed again by itself.
fn record_line_sent(
    locked: &mut Locked<'_>,
    sid: &Id,
    line: &DueLine,
) -> Result<Option<i64>, Error> {
    if !due_lines(locked, sid.as_str()).contains(line) {
        return Ok(None);
    }
    let reference = if let Some(reference) = line.reference {
        reference
    } else {
        let mut board = locked.load(sid)?;
        let reference = locked.store().touch(&mut board)?;
        locked.save(sid.as_str(), &board)?;
        reference
    };
    let at = locked.at();
    let is_sent = locked.change_deployments(|queue, lines, readings| {
        let sent = match line.kind {
            ShownKind::Press(_) => queue.record_sent(line, reference, at),
            ShownKind::Reading(_) => lines.record_sent(queue, readings, line, reference, at),
        };
        Ok(Applied {
            value: sent.changed,
            changed: sent.changed,
            events: sent.events,
        })
    })?;
    Ok(is_sent.then_some(reference))
}

/// Records that `wanted`, which was not sent, cannot be for `reason`, unless it is not due any more.
fn record_undeliverable(
    locked: &mut Locked<'_>,
    sid: &Id,
    wanted: &Due,
    reason: String,
) -> Result<(), Error> {
    let mut board = locked.load(sid)?;
    let events = match wanted {
        Due::Message(id) => {
            let failed = locked.app().messages.fail(sid.as_str(), id, reason);
            locked.record(failed);
            return Ok(());
        }
        Due::Line(line) => {
            if let Some(reference) = record_line_sent(locked, sid, line)? {
                record_line_failed(locked, sid, line, reference)?;
            }
            return Ok(());
        }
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
        Due::Answer(answer) => {
            let reference = locked.store().touch(&mut board)?;
            let at = locked.at();
            let sent = record_answer_sent(&mut board, sid.as_str(), answer, reference, at);
            if !sent.changed {
                return Ok(());
            }
            let failed = record_answer_failed(&mut board, sid.as_str(), answer, reference);
            vec![sent.events, failed.events]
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
        Sent::Line { line, reference } => {
            return record_line_failed(locked, sid, line, *reference);
        }
        Sent::PauseMessage { mark } => pause::typing_failed(&mut board, sid.as_str(), mark),
        Sent::Input(input) => record_failed(&mut board, sid.as_str(), input),
        Sent::Answer { answer, reference } => {
            record_answer_failed(&mut board, sid.as_str(), answer, *reference)
        }
        Sent::Message(id) => {
            let reason = TYPING_FAILED.to_owned();
            let failed = locked.app().messages.fail(sid.as_str(), id, reason);
            locked.record(failed);
            return Ok(());
        }
    };
    if failed.changed {
        locked.save(sid.as_str(), &board)?;
        locked.record(failed.events);
    }
    Ok(())
}

fn record_line_failed(
    locked: &mut Locked<'_>,
    sid: &Id,
    line: &DueLine,
    reference: i64,
) -> Result<(), Error> {
    locked.change_deployments(|queue, lines, _| {
        Ok(match line.kind {
            ShownKind::Press(_) => queue.record_failed(line, sid.as_str(), reference),
            ShownKind::Reading(_) => lines.record_failed(line, sid.as_str(), reference),
        })
    })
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
