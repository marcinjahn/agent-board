//! Pausing and resuming sessions, and what the pages may offer of it.
//!
//! A session host is asked before a press is recorded, without the board lock, so that a session
//! that does not answer is left as it was. The message itself is typed by a run of
//! [`typed_delivery`], which no request waits for.

use std::collections::HashMap;
use std::sync::Arc;

use axum::http::StatusCode;
use board_core::board::{Board, Fields};
use board_core::derived_state::Condition;
use board_core::events::PendingEvent;
use board_core::pause::{self, ShownPause};
use board_core::store::StoreError;
use board_session_host::socket_dir::SocketDirectory;
use futures_util::future::join_all;
use serde_json::{Map, Value, json};

use crate::controllable::{self, Refusal};
use crate::error::Error;
use crate::handlers::events::DERIVED_STATE;
use crate::routes::Id;
use crate::starting::Answering;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Where the requests come from, as the event log tells it.
pub(super) const FROM: &str = "a page";

const CANNOT_BE_PAUSED: Error = Error::Refused {
    kind: "cannot_be_paused",
    message: "cannot be paused from the board",
};
const NOT_PAUSED: Error = Error::Refused {
    kind: "not_paused",
    message: "the session has no pause",
};
const NOT_RUNNING: Error = Error::Refused {
    kind: "not_running",
    message: "Start it in its directory with the launcher and `--resume`, then press Resume",
};

/// Pauses the session: `{"force": true|false}`.
pub(crate) async fn pause(app: Arc<AppState>, sid: Id, body: &Fields) -> Result<Value, Error> {
    let force = flag(body, "force")?;
    Press::Pause { force }.answer(app, sid).await
}

/// Resumes the session, whose pause may not have taken effect yet.
pub(crate) async fn resume(app: Arc<AppState>, sid: Id, body: &Fields) -> Result<Value, Error> {
    if !body.is_empty() {
        return Err(Error::bad_request("the request takes no body"));
    }
    Press::Resume.answer(app, sid).await
}

/// The one member `name` of `body`, which must be a boolean.
pub(super) fn flag(body: &Fields, name: &str) -> Result<bool, Error> {
    match body.get(name) {
        Some(Value::Bool(value)) if body.len() == 1 => Ok(*value),
        _ => Err(Error::bad_request(format!(
            "the request must be {{\"{name}\": true}} or {{\"{name}\": false}}"
        ))),
    }
}

/// A press of a button for one session.
#[derive(Debug, Clone, Copy)]
enum Press {
    Pause { force: bool },
    Resume,
}

impl Press {
    /// Carries out the press and records it, or its refusal, as one event.
    async fn answer(self, app: Arc<AppState>, sid: Id) -> Result<Value, Error> {
        match self.carry_out(&app, &sid).await {
            Ok(shown) => {
                typed_delivery::start(&app, sid);
                Ok(json!({ "pause": shown }))
            }
            Err(refusal) => {
                if let Some((status, message)) = refusal.reply()
                    && matches!(
                        status,
                        StatusCode::CONFLICT | StatusCode::SERVICE_UNAVAILABLE
                    )
                {
                    let event = self.event(
                        &sid,
                        "refused",
                        [
                            ("error", message.into()),
                            ("status", status.as_u16().into()),
                        ],
                    );
                    app.with_lock(move |locked| {
                        locked.record(event.into());
                        Ok(())
                    })
                    .await?;
                }
                Err(refusal)
            }
        }
    }

    async fn carry_out(self, app: &Arc<AppState>, sid: &Id) -> Result<Option<ShownPause>, Error> {
        let looked_up = sid.clone();
        app.with_lock(move |locked| {
            let board = locked.load(&looked_up)?;
            self.check(locked, &looked_up, &board)
        })
        .await?;
        ask(app, sid).await.map_err(|refusal| match refusal {
            Refusal::NotControllable => CANNOT_BE_PAUSED,
            Refusal::Ended => self.refusal_of_ended(),
            refusal @ (Refusal::Board(_) | Refusal::NotAnswering) => refusal.into(),
        })?;
        let sid = sid.clone();
        app.with_lock(move |locked| self.record(locked, &sid)).await
    }

    /// Refuses the press unless the session can take it.
    fn check(self, locked: &Locked<'_>, sid: &Id, board: &Board) -> Result<(), Error> {
        if matches!(self, Self::Resume) && !pause::exists(board) {
            return Err(NOT_PAUSED);
        }
        if !locked.store().is_live(sid.as_str())? {
            return Err(self.refusal_of_ended());
        }
        if !can_be_paused(locked, sid.as_str(), board) {
            return Err(CANNOT_BE_PAUSED);
        }
        Ok(())
    }

    const fn refusal_of_ended(self) -> Error {
        match self {
            Self::Pause { .. } => CANNOT_BE_PAUSED,
            Self::Resume => NOT_RUNNING,
        }
    }

    /// Records the press on the board, once more checked, and answers the pause it leaves.
    fn record(self, locked: &mut Locked<'_>, sid: &Id) -> Result<Option<ShownPause>, Error> {
        let mut board = locked.load(sid)?;
        self.check(locked, sid, &board)?;
        let changed = match self {
            Self::Pause { force } => pause::press(&mut board, sid.as_str(), force, locked.at()),
            Self::Resume => pause::resume(&mut board, sid.as_str(), locked.at()),
        }
        .changed;
        if changed {
            locked.save(sid.as_str(), &board)?;
        }
        let shown = locked.shown_pause(sid.as_str(), &board, true);
        let outcome = match &shown {
            None => "pause_ended",
            Some(shown) if shown.facts.held => "held",
            Some(_) if changed => "asked",
            Some(_) => "unchanged",
        };
        locked.record(self.event(sid, outcome, []).into());
        Ok(shown)
    }

    fn event(
        self,
        sid: &Id,
        outcome: &'static str,
        more: impl IntoIterator<Item = (&'static str, Value)>,
    ) -> PendingEvent {
        let (name, force) = match self {
            Self::Pause { force } => ("pause_requested", Some(force)),
            Self::Resume => ("resume_requested", None),
        };
        let mut fields = vec![("session", sid.as_str().into())];
        fields.extend(force.map(|force| ("force", force.into())));
        fields.extend([("from", FROM.into()), ("outcome", outcome.into())]);
        fields.extend(more);
        PendingEvent::new(name, fields)
    }
}

/// Whether a live session can be typed to and is not being ended.
fn can_be_paused(locked: &Locked<'_>, sid: &str, board: &Board) -> bool {
    board.link().is_some_and(|link| link.takes_deliveries)
        && !locked.app().endings().is_under_way(sid)
}

/// Asks the session host of the session whether it is there.
async fn ask(app: &Arc<AppState>, sid: &Id) -> Result<(), Refusal> {
    controllable::resolve(app, sid).await?.info().await?;
    Ok(())
}

/// Where a live session stands towards a pause of all sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    AlreadyPaused,
    CannotBePaused,
    Idle,
    AtWork,
}

impl Standing {
    fn of(locked: &Locked<'_>, sid: &str, board: &Board) -> Self {
        if pause::exists(board) {
            return Self::AlreadyPaused;
        }
        if !can_be_paused(locked, sid, board) {
            return Self::CannotBePaused;
        }
        let session = board.session();
        let stored = session.get(DERIVED_STATE);
        let at_work = locked.activities().read(sid, stored, |activity| {
            activity.derived_state().is_some_and(|derived| {
                matches!(
                    derived.condition,
                    Condition::Working(_) | Condition::Blocked(_)
                )
            })
        });
        if at_work { Self::AtWork } else { Self::Idle }
    }
}

/// What a pause of all sessions did, by session.
#[derive(Debug, Default)]
struct PausedAll {
    asked: Vec<Id>,
    held: Vec<Id>,
    not_reached: Vec<Id>,
    already_paused: usize,
    cannot_be_paused: usize,
    idle: usize,
    starting: usize,
}

impl PausedAll {
    fn event(&self, force: bool) -> PendingEvent {
        let sids = |sessions: &[Id]| sessions.iter().map(Id::as_str).collect::<Vec<_>>().into();
        PendingEvent::new(
            "pause_all_requested",
            [
                ("force", force.into()),
                ("from", FROM.into()),
                ("outcome", "accepted".into()),
                ("asked", sids(&self.asked)),
                ("held", sids(&self.held)),
                ("notReached", sids(&self.not_reached)),
            ],
        )
    }

    fn reply(&self, locked: &Locked<'_>) -> Value {
        let named = |sessions: &[Id]| -> Vec<Value> {
            sessions
                .iter()
                .map(|sid| json!({"sid": sid.as_str(), "title": locked.displayed_title(sid.as_str())}))
                .collect()
        };
        let mut not_reached = named(&self.not_reached);
        for session in &mut not_reached {
            session["reason"] = Refusal::NotAnswering.to_string().into();
        }
        json!({
            "asked": named(&self.asked),
            "held": named(&self.held),
            "notReached": not_reached,
            "leftAlone": {
                "idle": self.idle,
                "alreadyPaused": self.already_paused,
                "cannotBePaused": self.cannot_be_paused,
                "starting": self.starting,
            },
        })
    }
}

/// Pauses every session at work: `{"force": true|false}`.
pub(crate) async fn pause_all(app: Arc<AppState>, body: &Fields) -> Result<Value, Error> {
    let force = flag(body, "force")?;
    let answering = match app.config.control_sockets.clone() {
        Some(path) => app.starting.ask(&SocketDirectory::new(path)).await,
        None => Answering::default(),
    };
    // Idle sessions are asked too: one of them may be at work once all have answered.
    let candidates = app.with_lock(candidates).await?;
    let answers: HashMap<Id, bool> = join_all(candidates.into_iter().map(|sid| {
        let app = &app;
        async move {
            let answers = ask(app, &sid).await.is_ok();
            (sid, answers)
        }
    }))
    .await
    .into_iter()
    .collect();
    let (to_type, reply) = app
        .with_lock(move |locked| {
            let paused = press_all(locked, force, &answers, &answering)?;
            let reply = paused.reply(locked);
            Ok((paused.asked, reply))
        })
        .await?;
    for sid in to_type {
        typed_delivery::start(&app, sid);
    }
    Ok(reply)
}

/// The live sessions that a pause of all may be for.
fn candidates(locked: &mut Locked<'_>) -> Result<Vec<Id>, Error> {
    let mut candidates = Vec::new();
    for (sid, board) in live_boards(locked)? {
        if matches!(
            Standing::of(locked, sid.as_str(), &board),
            Standing::AtWork | Standing::Idle
        ) {
            candidates.push(sid);
        }
    }
    Ok(candidates)
}

fn live_boards(locked: &mut Locked<'_>) -> Result<Vec<(Id, Board)>, StoreError> {
    let mut live = Vec::new();
    for (sid, board) in locked.all_boards()? {
        let (Some(id), Ok(board)) = (Id::parse(&sid), board) else {
            continue;
        };
        if locked.store().is_live(&sid)? {
            live.push((id, board));
        }
    }
    Ok(live)
}

/// Records the press for every session at work whose session host answered.
fn press_all(
    locked: &mut Locked<'_>,
    force: bool,
    answers: &HashMap<Id, bool>,
    answering: &Answering,
) -> Result<PausedAll, Error> {
    let mut all = PausedAll::default();
    for (sid, mut board) in live_boards(locked)? {
        match Standing::of(locked, sid.as_str(), &board) {
            Standing::AlreadyPaused => all.already_paused += 1,
            Standing::CannotBePaused => all.cannot_be_paused += 1,
            Standing::Idle => all.idle += 1,
            Standing::AtWork if answers.get(&sid) != Some(&true) => all.not_reached.push(sid),
            Standing::AtWork => {
                let pressed = pause::press(&mut board, sid.as_str(), force, locked.at());
                if pressed.changed {
                    locked.save(sid.as_str(), &board)?;
                }
                if locked.has_open_question(sid.as_str(), &board) {
                    all.held.push(sid);
                } else {
                    all.asked.push(sid);
                }
            }
        }
    }
    all.starting = locked
        .app()
        .starting
        .listed(answering, |name| {
            locked.linked_session(name).map(|session| session.is_some())
        })?
        .len();
    locked.record(all.event(force).into());
    Ok(all)
}

/// Which sessions a page may offer to pause, and why it may not for the others.
pub(crate) fn session_controls(locked: &mut Locked<'_>) -> Result<Value, Error> {
    let mut sessions = Map::new();
    for (sid, board) in locked.all_boards()? {
        let Ok(board) = board else { continue };
        let why = if locked.store().is_live(&sid)? {
            match board.link() {
                None => Some("not_launched"),
                Some(link) if !link.takes_deliveries => Some("takes_no_messages"),
                Some(_) => None,
            }
        } else {
            Some("not_live")
        };
        let controls = match why {
            None => json!({"pausable": true}),
            Some(why) => json!({"pausable": false, "why": why}),
        };
        sessions.insert(sid, controls);
    }
    Ok(json!({ "sessions": sessions }))
}
