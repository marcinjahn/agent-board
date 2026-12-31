//! A session event, from which the board derives what the session is doing and which pull
//! requests it lists.

use std::sync::Arc;
use std::time::Instant;

use board_core::automatic_pr;
use board_core::board::{Board, Fields};
use board_core::delivery::Applied;
use board_core::deployment_wait::confirm_answers_by_marks;
use board_core::derived_state::begins_turn;
use board_core::events::{PendingEvent, PendingEvents};
use board_core::pause;
use board_core::pull_request::PullRequest;
use board_core::session_event::{EventResult, HookEvent, SessionEvent, SessionEventReply};
use board_core::store::LoadError;
use board_core::typed_delivery;
use serde::Deserialize;
use serde_json::Value;

use crate::error::Error;
use crate::routes::Id;
use crate::state::{AppState, Locked};
use crate::typed_delivery::is_pause_message_to_type;

const EVENT: &str = "session_event";
const REPORT_WANTED: &str = "report_wanted";
/// The session's field with the state its hook set tells, which a session without one never has.
pub(crate) const DERIVED_STATE: &str = "derivedState";

/// Takes in an event of a linked session. Any other is refused in the reply and leaves no trace,
/// unless the server asks for a registration report with it.
pub(crate) async fn take(app: Arc<AppState>, sid: Id, body: &Fields) -> Result<Value, Error> {
    let event = SessionEvent::deserialize(body)
        .map_err(|error| Error::bad_request(format!("not a session event: {error}")))?;
    let of = sid.clone();
    let Applying {
        result,
        report_wanted,
        lets_pause_message_in,
    } = app
        .with_lock(move |locked| apply(locked, &of, &event))
        .await?;
    if lets_pause_message_in {
        crate::typed_delivery::start(&app, &sid);
    }
    Ok(serde_json::to_value(SessionEventReply {
        result,
        report_wanted,
    })?)
}

/// What came of an event.
struct Applying {
    result: EventResult,
    /// Whether the hook is asked for the session's registration report.
    report_wanted: bool,
    /// Whether the message of the session's pause is to be typed now. The end of a dialog lets in
    /// one that it held.
    lets_pause_message_in: bool,
}

impl From<EventResult> for Applying {
    fn from(result: EventResult) -> Self {
        Self {
            result,
            report_wanted: false,
            lets_pause_message_in: false,
        }
    }
}

fn apply(locked: &mut Locked<'_>, sid: &Id, event: &SessionEvent) -> Result<Applying, Error> {
    // A late event of a session that moved on, whose board may be kept or gone.
    if locked.moves().is_moved(sid.as_str(), Instant::now()) {
        return Ok(EventResult::Dropped.into());
    }
    let board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => return Ok(EventResult::NoLink.into()),
        Err(error) => return Err(error.into()),
    };
    let Some(link) = board.link() else {
        return Ok(EventResult::NoLink.into());
    };
    let is_of_link = link.name == event.name;
    // Before the event is taken or dropped: a start counts also when it is dropped, and most events
    // are of calls of tools.
    let report_wanted = asks_for_report(locked, sid, event, is_of_link);
    let applying = if is_of_link {
        take_in(locked, sid, board, event)?
    } else {
        EventResult::Dropped.into()
    };
    Ok(Applying {
        report_wanted,
        ..applying
    })
}

/// Whether the server asks for the session's registration report with its reply to this event: the
/// session runs, as it sends events, but is not live, so a report of it was missed.
fn asks_for_report(
    locked: &mut Locked<'_>,
    sid: &Id,
    event: &SessionEvent,
    is_of_link: bool,
) -> bool {
    if !event.is_of_own_thread() {
        return false;
    }
    match event.kind() {
        Some(HookEvent::SessionEnd) => return false,
        Some(HookEvent::SessionStart) => locked
            .activities()
            .report_wishes()
            .started(sid.as_str(), event.at),
        _ => {}
    }
    match locked.store().is_live(sid.as_str()) {
        Ok(false) => {}
        Ok(true) => return false,
        Err(error) => {
            tracing::warn!("cannot tell whether session {sid} is live: {error}");
            return false;
        }
    }
    let is_asked =
        locked
            .activities()
            .report_wishes()
            .take_turn(sid.as_str(), &event.name, Instant::now());
    if is_asked {
        let reason = if is_of_link {
            "no_lifeline"
        } else {
            "other_session_host"
        };
        locked.record(PendingEvents::from(PendingEvent::new(
            REPORT_WANTED,
            vec![("session", sid.as_str().into()), ("reason", reason.into())],
        )));
    }
    is_asked
}

/// Takes in an event that comes from the session host the session is linked to.
fn take_in(
    locked: &mut Locked<'_>,
    sid: &Id,
    mut board: Board,
    event: &SessionEvent,
) -> Result<Applying, Error> {
    if event.kind() == Some(HookEvent::SessionEnd) && event.agent_id.is_none() {
        locked
            .activities()
            .report_wishes()
            .ended(sid.as_str(), event.at);
        locked.fail_unsent_messages(sid.as_str());
    }
    if board.initiative_dir().is_some() {
        locked.task_activities().record(sid.as_str(), event);
    }
    // Every call of a tool sends such events: too many for the event log, and the state, the board
    // and its file have nothing of them.
    if event.tells_only_of_task_activity() {
        return Ok(EventResult::Taken.into());
    }

    let stored = board.session().get(DERIVED_STATE).cloned();
    let derived = locked
        .activities()
        .apply(sid.as_str(), event, stored.as_ref())
        .map(serde_json::to_value)
        .transpose()?;
    // Compared with the file, not with the state before the event, so that a state whose save
    // failed is saved with the next event.
    let state_changed = derived != stored;
    if state_changed {
        let new_turn = begins_turn(stored.as_ref(), derived.as_ref());
        let mut session = board.session_mut();
        if new_turn {
            session.clear_finished();
        }
        match derived {
            Some(derived) => session.set(DERIVED_STATE, derived),
            None => {
                session.remove(DERIVED_STATE);
            }
        }
    }
    let listed = match &event.pull_request {
        Some(pull_request) => list(locked, &mut board, pull_request)?,
        None => false,
    };
    // Recorded without a save, as the board has nothing of a message.
    let arrived = locked.app().messages.confirm(sid.as_str(), &event.marks);
    locked.record(arrived);
    let confirmed = confirm(locked, sid, &mut board, &event.marks)?;
    let answered = confirm_answers_by_marks(&mut board, &event.marks);
    let paused = locked
        .activities()
        .read(sid.as_str(), stored.as_ref(), |activity| {
            pause::apply_event(&mut board, sid.as_str(), event, activity)
        });
    if state_changed
        || listed
        || confirmed.as_ref().is_some_and(|applied| applied.changed)
        || answered.changed
        || paused.changed
    {
        locked.save(sid.as_str(), &board)?;
    }
    if listed {
        locked.app().pull_refresh_wanted.notify_one();
    }
    locked.record(PendingEvents::from(log_entry(sid, event)));
    if let Some(confirmed) = confirmed {
        locked.record(confirmed.events);
    }
    locked.record(answered.events);
    locked.record(paused.events);
    if !event.marks.is_empty() && locked.deploy_queue().is_hub(sid.as_str()) {
        locked.update_deployments(|queue, lines, _| {
            let mut confirmed = queue.confirm_by_marks(&event.marks);
            let of_readings = lines.confirm_by_marks(&event.marks);
            confirmed.changed |= of_readings.changed;
            confirmed.events.extend(of_readings.events);
            confirmed
        });
    }
    Ok(Applying {
        result: EventResult::Taken,
        report_wanted: false,
        lets_pause_message_in: is_pause_message_to_type(locked, sid.as_str(), &board)?,
    })
}

/// Makes the automatic PR item of a pull request the board does not list, and says whether it
/// did. The session's own `updatedAt` stays: the session wrote nothing.
fn list(locked: &Locked<'_>, board: &mut Board, pull_request: &PullRequest) -> Result<bool, Error> {
    let stamp = locked.stamp();
    let Some(item_id) = automatic_pr::list(board, pull_request, &stamp) else {
        return Ok(false);
    };
    let seq = locked.store().touch(board)?;
    if let Some(mut item) = board.item_mut(&item_id) {
        item.set_updated_at(&stamp);
        item.set_seq(seq);
    }
    Ok(true)
}

/// Confirms the typed inputs whose mark the submitted prompt held, and closes their items.
/// `None` for an event without marks.
fn confirm(
    locked: &Locked<'_>,
    sid: &Id,
    board: &mut Board,
    marks: &[String],
) -> Result<Option<Applied>, Error> {
    if marks.is_empty() {
        return Ok(None);
    }
    let seq = locked.store().touch(board)?;
    let confirmed =
        typed_delivery::confirm_by_marks(board, sid.as_str(), marks, &locked.stamp(), seq)?;
    Ok(Some(confirmed))
}

/// The entry of a taken event, without the texts it carries, which no log may hold.
fn log_entry(sid: &Id, event: &SessionEvent) -> PendingEvent {
    let mut fields = vec![
        ("session", sid.as_str().into()),
        // The log keeps the name of the entry itself under `event`.
        ("hook_event", event.event.as_str().into()),
    ];
    if let Some(tool) = &event.tool {
        fields.push(("tool", tool.as_str().into()));
    }
    PendingEvent::new(EVENT, fields)
}
